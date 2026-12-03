//! The ears: audio (the microphone through cpal, or a WAV file) cut into turns by the energy gate
//! and transcribed by whisper, whose VAD drops what is not speech. The hardware half: the pure
//! parts are `audio` and `gate`, tested on their own.

use crate::audio::{SAMPLE_RATE, samples_in, to_mono_16k};
use crate::gate::Gate;
use crate::listen::Heard;
use chrono::{Local, NaiveDateTime};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use iter_core::error::IterError;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

/// The loudness (RMS) above which a 10 ms window counts as speech. A quiet room on a MacBook's
/// microphone is about 0.001-0.005, speech at arm's length 0.02 and up.
pub const THRESHOLD: f32 = 0.01;

fn failed(what: impl std::fmt::Display) -> IterError {
    IterError::CommandFailed(what.to_string())
}

/// A whisper model (small.en for the turns, tiny.en for the drafts) with the Silero VAD, loaded
/// once.
pub struct Whisper {
    state: WhisperState,
    vad: String,
}

impl Whisper {
    pub fn load(model: &Path, vad: &Path) -> crate::Result<Self> {
        whisper_rs::install_logging_hooks();
        let path = model
            .to_str()
            .ok_or_else(|| failed("a model path that is not UTF-8"))?;
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .map_err(|e| failed(format!("could not load {path}: {e}")))?;
        let state = ctx
            .create_state()
            .map_err(|e| failed(format!("whisper: {e}")))?;
        Ok(Whisper {
            state,
            vad: vad.display().to_string(),
        })
    }

    /// The words in `samples` (mono 16 kHz); empty when the VAD found no speech.
    pub fn transcribe(&mut self, samples: &[f32]) -> crate::Result<String> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("en"));
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_no_context(true);
        params.set_suppress_blank(true);
        params.set_vad_model_path(Some(&self.vad));
        params.enable_vad(true);
        self.state
            .full(params, samples)
            .map_err(|e| failed(format!("whisper: {e}")))?;
        let mut text = String::new();
        for segment in self.state.as_iter() {
            if let Ok(words) = segment.to_str_lossy() {
                text.push_str(&words);
            }
        }
        Ok(cleaned(&text))
    }
}

/// whisper's text without what it writes for no words (`[BLANK_AUDIO]`, `(silence)`).
fn cleaned(text: &str) -> String {
    let text = text.trim();
    let bracketed = |t: &str| {
        (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')'))
    };
    if bracketed(text) {
        String::new()
    } else {
        text.to_string()
    }
}

/// What a source of audio gives the ears.
pub enum Chunk {
    Samples(Vec<f32>),
    Tick,
    End,
}

/// A pause shorter than this between two turns of the gate joins them into one: the text of a
/// turn is handed to the loop only when this much audio has passed since its last loud window
/// with no new turn open. Measured in audio (samples), not on the wall clock.
pub const JOIN_WITHIN: Duration = Duration::from_millis(1500);

/// What turns audio into words: whisper, or a stand-in in the tests.
pub type Transcribe = Box<dyn FnMut(&[f32]) -> crate::Result<String>>;

/// While iter talks, how often (in audio) the open turn's words are given (task 402).
pub const WORDS_EVERY: Duration = Duration::from_secs(1);

/// While iter talks, how much of the open turn's end is transcribed for its words.
const WORDS_OF: Duration = Duration::from_secs(3);

/// While the user speaks (iter silent), how often (in audio) the open stretch is drafted (task
/// 357).
pub const DRAFT_EVERY: Duration = Duration::from_secs(1);

/// How much of the open stretch's end a draft transcribes: whisper's window.
const DRAFT_OF: Duration = Duration::from_secs(30);

/// The words in `audio`; a failure is a warning and no words. With `ITER_LISTEN_TIMING` set, what
/// was transcribed (`what`: words, draft or turn) at the audio time `seen` (samples), how long
/// whisper took and the words it heard are printed (task 442: to tell why a stop said over iter
/// is heard late).
fn transcribed(transcribe: &mut Transcribe, audio: &[f32], what: &str, seen: usize) -> String {
    let started = Instant::now();
    let text = match transcribe(audio) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("warning: {e}");
            String::new()
        }
    };
    if std::env::var_os("ITER_LISTEN_TIMING").is_some() {
        eprintln!(
            "(whisper {what} at {:.1} s: {:.1} s of audio in {:.2} s: {text:?})",
            seen as f32 / SAMPLE_RATE as f32,
            audio.len() as f32 / SAMPLE_RATE as f32,
            started.elapsed().as_secs_f32()
        );
    }
    text
}

/// A transcribed turn waiting for [`JOIN_WITHIN`] to pass.
struct Held {
    at: NaiveDateTime,
    text: String,
    /// Where its speech ended, in samples since the start.
    end: usize,
}

/// The iterator of [`Heard`] the loop takes.
pub struct Ears<S: FnMut() -> Chunk> {
    source: S,
    gate: Gate,
    transcribe: Transcribe,
    clock: Box<dyn FnMut() -> NaiveDateTime>,
    held: Option<Held>,
    /// Items found but not handed out yet (a push can give a Speech and a Turn).
    ready: VecDeque<Heard>,
    /// The audio time (samples) of the last item handed out.
    last_item: usize,
    ended: bool,
    /// Set by the loop while iter talks (and for `ECHO_TAIL` after): the open turn's words are
    /// then given every [`WORDS_EVERY`].
    talking: Arc<AtomicBool>,
    /// While a turn is open, the audio time (samples) its next words are due: [`WORDS_EVERY`]
    /// after it opened, then after the last words given. Due stays due while iter is silent, so
    /// a flag raised late in a long turn gives its words at once.
    words_due: Option<usize>,
    /// The draft transcriber (task 357), if drafts are wanted: see [`Ears::with_drafts`].
    draft: Option<Transcribe>,
    /// While a stretch is open, the audio time (samples) its next draft is due.
    draft_due: Option<usize>,
    /// Task 442: the audio time (samples) up to which the mic heard iter talk (the end of the last
    /// chunk fed while `talking` was set). Audio before it is never a turn's nor a draft's.
    talked_until: usize,
}

/// The ears hand out an item (a Quiet when nothing else) at least this often in audio time, so
/// the loop stops the agent or moves to the next sentence without waiting on them.
const ITEM_EVERY: usize = SAMPLE_RATE as usize / 10;

impl<S: FnMut() -> Chunk> Ears<S> {
    /// Ears over `source`, cutting turns at `threshold`, transcribing each with `transcribe`
    /// and stamping them with `clock`; while `talking` is set, the open turn's words are also
    /// given every [`WORDS_EVERY`] of audio (task 402).
    pub fn new(
        source: S,
        threshold: f32,
        transcribe: impl FnMut(&[f32]) -> crate::Result<String> + 'static,
        clock: impl FnMut() -> NaiveDateTime + 'static,
        talking: Arc<AtomicBool>,
    ) -> Self {
        Ears {
            source,
            gate: Gate::new(threshold),
            transcribe: Box::new(transcribe),
            clock: Box::new(clock),
            held: None,
            ready: VecDeque::new(),
            last_item: 0,
            ended: false,
            talking,
            words_due: None,
            draft: None,
            draft_due: None,
            talked_until: 0,
        }
    }

    /// The part of `turn` (starting at the audio time `start`) heard after iter last talked.
    fn clean<'t>(&self, turn: &'t [f32], start: usize) -> &'t [f32] {
        let cut = self.talked_until.saturating_sub(start).min(turn.len());
        &turn[cut..]
    }

    /// The same ears, also giving drafts of what the user says (task 357): while a stretch is
    /// open and iter is not talking, every [`DRAFT_EVERY`] of audio, the held text then `draft`'s
    /// words for the open stretch; and when a stretch closes, the held text (the main model's) at
    /// once.
    pub fn with_drafts(
        mut self,
        draft: impl FnMut(&[f32]) -> crate::Result<String> + 'static,
    ) -> Self {
        self.draft = Some(Box::new(draft));
        self
    }

    /// Drafts are wanted now: a draft transcriber, and iter not talking (its echo is no draft).
    fn drafting(&self) -> bool {
        self.draft.is_some() && !self.talking.load(Ordering::SeqCst)
    }

    /// The held text followed by `open` (either may be empty).
    fn draft_of(&mut self, open: &str) -> Heard {
        let held = self.held.as_ref().map_or("", |h| h.text.as_str());
        let text = match (held.is_empty(), open.is_empty()) {
            (_, true) => held.to_string(),
            (true, false) => open.to_string(),
            (false, false) => format!("{held} {open}"),
        };
        Heard::Draft {
            at: (self.clock)(),
            text,
        }
    }

    /// While a stretch is open, its draft every [`DRAFT_EVERY`] of audio since it opened (not
    /// while iter talks: the next one is then due again [`DRAFT_EVERY`] later).
    fn rough(&mut self) -> Option<Heard> {
        if !self.gate.is_open() {
            self.draft_due = None;
            return None;
        }
        let seen = self.gate.seen();
        let due = *self.draft_due.get_or_insert(seen + samples_in(DRAFT_EVERY));
        if seen < due {
            return None;
        }
        self.draft_due = Some(seen + samples_in(DRAFT_EVERY));
        if !self.drafting() {
            return None;
        }
        // only what was heard after iter talked (task 442): its echo is no draft
        let open = self.clean(self.gate.open_audio(usize::MAX)?, self.gate.turn_start());
        let audio = &open[open.len().saturating_sub(samples_in(DRAFT_OF))..];
        if audio.is_empty() {
            return None;
        }
        let draft = self.draft.as_mut()?;
        let open = transcribed(draft, audio, "draft", seen);
        Some(self.draft_of(&open))
    }

    /// While a turn is open and iter talks, the open turn's last [`WORDS_OF`] transcribed every
    /// [`WORDS_EVERY`] of audio since it opened, so the loop can tell iter's echo from the user.
    /// Not talking: nothing transcribed.
    fn words(&mut self) -> Option<Heard> {
        if !self.gate.is_open() {
            self.words_due = None;
            return None;
        }
        let seen = self.gate.seen();
        let due = *self.words_due.get_or_insert(seen + samples_in(WORDS_EVERY));
        if seen < due || !self.talking.load(Ordering::SeqCst) {
            return None;
        }
        self.words_due = Some(seen + samples_in(WORDS_EVERY));
        let audio = self.gate.open_audio(samples_in(WORDS_OF))?;
        let text = transcribed(&mut self.transcribe, audio, "words", seen);
        Some(Heard::Words {
            at: (self.clock)(),
            text,
        })
    }

    /// Transcribes a turn of the gate at once and holds it, joined to the one already held (which
    /// keeps its time). Only the part heard after iter talked is transcribed (task 442): a turn
    /// that straddles the end of the talk from the first sample after it; one with no speech
    /// after it (all iter's echo) gives no words.
    fn hold(&mut self, turn: Vec<f32>) {
        let start = self.gate.turn_start();
        let clean = self.clean(&turn, start);
        let text = if clean.len() == turn.len() || self.gate.is_speech(clean) {
            transcribed(&mut self.transcribe, clean, "turn", self.gate.seen())
        } else {
            String::new()
        };
        let end = self.gate.speech_end();
        match &mut self.held {
            Some(held) => {
                if !text.is_empty() {
                    if !held.text.is_empty() {
                        held.text.push(' ');
                    }
                    held.text.push_str(&text);
                }
                held.end = end;
            }
            None => {
                let at = (self.clock)();
                self.held = Some(Held { at, text, end });
            }
        }
    }

    /// The held turn, once [`JOIN_WITHIN`] of audio passed since its speech ended and no turn is
    /// open.
    fn ripe(&mut self) -> Option<Heard> {
        let held = self.held.as_ref()?;
        if self.gate.is_open() || self.gate.seen() < held.end + samples_in(JOIN_WITHIN) {
            return None;
        }
        self.release()
    }

    fn release(&mut self) -> Option<Heard> {
        self.held.take().map(|h| Heard::Turn {
            at: h.at,
            text: h.text,
        })
    }
}

impl<S: FnMut() -> Chunk> Iterator for Ears<S> {
    type Item = Heard;

    fn next(&mut self) -> Option<Heard> {
        while !self.ended && self.ready.is_empty() {
            match (self.source)() {
                Chunk::Samples(samples) => {
                    let talking = self.talking.load(Ordering::SeqCst);
                    let turn = self.gate.push(&samples);
                    if talking {
                        self.talked_until = self.gate.seen();
                    }
                    let closed = match turn {
                        Some(turn) => {
                            self.hold(turn);
                            true
                        }
                        None => false,
                    };
                    if self.gate.began() {
                        let at = (self.clock)();
                        self.ready.push_back(Heard::Speech { at });
                    }
                    // a pause: the held text (the main model's) replaces the rough words at once
                    if closed && self.drafting() {
                        let draft = self.draft_of("");
                        self.ready.push_back(draft);
                    }
                    let words = self.words();
                    self.ready.extend(words);
                    let rough = self.rough();
                    self.ready.extend(rough);
                    let ripe = self.ripe();
                    self.ready.extend(ripe);
                    if self.ready.is_empty() && self.gate.seen() >= self.last_item + ITEM_EVERY {
                        let at = (self.clock)();
                        self.ready.push_back(Heard::Quiet { at });
                    }
                }
                Chunk::Tick => {
                    let heard = self.ripe().unwrap_or(Heard::Quiet { at: (self.clock)() });
                    self.ready.push_back(heard);
                }
                Chunk::End => {
                    self.ended = true;
                    if let Some(turn) = self.gate.flush() {
                        self.hold(turn);
                    }
                    let last = self.release();
                    self.ready.extend(last);
                }
            }
        }
        let heard = self.ready.pop_front()?;
        self.last_item = self.gate.seen();
        Some(heard)
    }
}

/// The turns of a WAV file, timed as if it began now; the end of the file ends the input. When
/// `paced` (an agent runs), it is fed no faster than it would be spoken, so the agent has the
/// time to answer and be interrupted as by a microphone; else as fast as it can be read.
pub fn from_wav(
    file: &Path,
    mut whisper: Whisper,
    mut draft: Whisper,
    paced: bool,
    talking: Arc<AtomicBool>,
) -> crate::Result<impl Iterator<Item = Heard>> {
    let samples = crate::audio::read_wav(&std::fs::read(file)?)
        .map_err(|e| failed(format!("{}: {e}", file.display())))?;
    let start = Local::now().naive_local();
    let fed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut chunks = samples
        .chunks(SAMPLE_RATE as usize / 10)
        .map(<[f32]>::to_vec)
        .collect::<Vec<_>>()
        .into_iter();
    let counter = fed.clone();
    let began = Instant::now();
    let source = move || match chunks.next() {
        Some(chunk) => {
            let fed = counter.fetch_add(chunk.len(), Ordering::SeqCst);
            if paced {
                let due = Duration::from_secs_f64(fed as f64 / f64::from(SAMPLE_RATE));
                std::thread::sleep(due.saturating_sub(began.elapsed()));
            }
            Chunk::Samples(chunk)
        }
        None => Chunk::End,
    };
    let clock = move || {
        let seconds = fed.load(Ordering::SeqCst) as f64 / f64::from(SAMPLE_RATE);
        start + chrono::Duration::milliseconds((seconds * 1000.0) as i64)
    };
    Ok(Ears::new(
        source,
        THRESHOLD,
        move |turn: &[f32]| whisper.transcribe(turn),
        clock,
        talking,
    )
    .with_drafts(move |open: &[f32]| draft.transcribe(open)))
}

/// The microphone, live until `stop` is raised (Ctrl-C), heard all the time, also while the
/// agent speaks: on loudspeakers it hears iter too, and `talking` (set by the loop while iter
/// talks) makes the ears give the open turn's words so the loop can tell that echo from the user
/// (task 402). The returned stream must be kept alive while the iterator is used.
pub fn from_microphone(
    mut whisper: Whisper,
    mut draft: Whisper,
    stop: Arc<AtomicBool>,
    talking: Arc<AtomicBool>,
) -> crate::Result<(cpal::Stream, impl Iterator<Item = Heard>)> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| failed("no microphone: no default input device"))?;
    let config = device
        .default_input_config()
        .map_err(|e| failed(format!("the microphone: {e}")))?;
    let (channels, rate) = (config.channels(), config.sample_rate());
    let (tx, rx) = channel::<Vec<f32>>();
    let on_error = |e: cpal::Error| eprintln!("warning: the microphone: {e}");
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.into(),
            move |data: &[f32], _: &_| {
                let _ = tx.send(data.to_vec());
            },
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.into(),
            move |data: &[i16], _: &_| {
                let _ = tx.send(data.iter().map(|s| f32::from(*s) / 32768.0).collect());
            },
            on_error,
            None,
        ),
        other => {
            return Err(failed(format!(
                "the microphone gives {other} samples: only f32 and i16"
            )));
        }
    }
    .map_err(|e| failed(format!("the microphone: {e}")))?;
    stream
        .play()
        .map_err(|e| failed(format!("the microphone: {e}")))?;
    let source = microphone_source(rx, channels, rate, stop);
    let ears = Ears::new(
        source,
        THRESHOLD,
        move |turn: &[f32]| whisper.transcribe(turn),
        || Local::now().naive_local(),
        talking,
    )
    .with_drafts(move |open: &[f32]| draft.transcribe(open));
    Ok((stream, ears))
}

/// Chunks from the stream's channel, a tick each tenth of a second (should the stream stall),
/// the end at `stop`; a stream that gives
/// only zeros for its first seconds is a microphone the terminal may not use, and is said so.
fn microphone_source(
    rx: Receiver<Vec<f32>>,
    channels: u16,
    rate: u32,
    stop: Arc<AtomicBool>,
) -> impl FnMut() -> Chunk {
    let mut last_tick = Instant::now();
    let started = Instant::now();
    let mut heard_anything = false;
    let mut warned = false;
    move || {
        if stop.load(Ordering::SeqCst) {
            return Chunk::End;
        }
        if last_tick.elapsed() >= Duration::from_millis(100) {
            last_tick = Instant::now();
            if !heard_anything && !warned && started.elapsed() >= Duration::from_secs(3) {
                warned = true;
                eprintln!(
                    "the microphone gives only silence: allow your terminal app (the one tmux \
                     runs in) in System Settings > Privacy & Security > Microphone, then start \
                     `iter listen` again"
                );
            }
            return Chunk::Tick;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(data) => {
                heard_anything |= data.iter().any(|s| *s != 0.0);
                Chunk::Samples(to_mono_16k(&data, channels, rate))
            }
            Err(RecvTimeoutError::Timeout) => Chunk::Samples(Vec::new()),
            Err(RecvTimeoutError::Disconnected) => Chunk::End,
        }
    }
}
