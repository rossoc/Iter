//! The ears: audio (the microphone through cpal, or a WAV file) cut into turns by the energy gate
//! and transcribed by whisper, whose VAD drops what is not speech. The hardware half: the pure
//! parts are `audio` and `gate`, tested on their own.

use crate::audio::{SAMPLE_RATE, to_mono_16k};
use crate::gate::{Gate, Meter};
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

/// whisper small.en with the Silero VAD, loaded once.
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
}

/// The ears hand out an item (a Quiet when nothing else) at least this often in audio time, so
/// the loop stops the agent or moves to the next sentence without waiting on them.
const ITEM_EVERY: usize = SAMPLE_RATE as usize / 10;

impl<S: FnMut() -> Chunk> Ears<S> {
    /// Ears over `source`, cutting turns at `threshold`, transcribing each with `transcribe`
    /// and stamping them with `clock`.
    pub fn new(
        source: S,
        threshold: f32,
        transcribe: impl FnMut(&[f32]) -> crate::Result<String> + 'static,
        clock: impl FnMut() -> NaiveDateTime + 'static,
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
        }
    }

    /// Transcribes a turn of the gate at once and holds it, joined to the one already held (which
    /// keeps its time).
    fn hold(&mut self, turn: Vec<f32>) {
        let started = Instant::now();
        let text = match (self.transcribe)(&turn) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("warning: {e}");
                String::new()
            }
        };
        if std::env::var_os("ITER_LISTEN_TIMING").is_some() {
            eprintln!(
                "(whisper: {:.1} s of audio in {:.2} s)",
                turn.len() as f32 / SAMPLE_RATE as f32,
                started.elapsed().as_secs_f32()
            );
        }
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
        let window = JOIN_WITHIN.as_millis() as usize * SAMPLE_RATE as usize / 1000;
        let held = self.held.as_ref()?;
        if self.gate.is_open() || self.gate.seen() < held.end + window {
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
                    if let Some(turn) = self.gate.push(&samples) {
                        self.hold(turn);
                    }
                    if self.gate.began() {
                        let at = (self.clock)();
                        self.ready.push_back(Heard::Speech { at });
                    }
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
    paced: bool,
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
    ))
}

/// The microphone, live until `stop` is raised (Ctrl-C), heard all the time, also while the
/// agent speaks (headphones are assumed). Its level goes to `<transcripts>/listen.level` a few
/// times a second, for the web's meter (task 358, R28). The returned stream must be kept alive
/// while the iterator is used.
pub fn from_microphone(
    mut whisper: Whisper,
    stop: Arc<AtomicBool>,
    transcripts: &Path,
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
    let source = microphone_source(rx, channels, rate, stop, transcripts.to_path_buf());
    let ears = Ears::new(
        source,
        THRESHOLD,
        move |turn: &[f32]| whisper.transcribe(turn),
        || Local::now().naive_local(),
    );
    Ok((stream, ears))
}

/// Chunks from the stream's channel, a tick each tenth of a second (should the stream stall),
/// the end at `stop`; a stream that gives
/// only zeros for its first seconds is a microphone the terminal may not use, and is said so.
pub(crate) fn microphone_source(
    rx: Receiver<Vec<f32>>,
    channels: u16,
    rate: u32,
    stop: Arc<AtomicBool>,
    transcripts: std::path::PathBuf,
) -> impl FnMut() -> Chunk {
    let mut meter = Meter::default();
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
                let samples = to_mono_16k(&data, channels, rate);
                // a failed write only leaves the web's meter behind; paused, no meter shows, so
                // nothing is written (R33, task 358)
                if let Some(level) = meter.hear(&samples)
                    && !iter_core::voice::listen_state::is_paused(&transcripts)
                {
                    let _ = iter_core::voice::listen_state::write_level(&transcripts, level);
                }
                Chunk::Samples(samples)
            }
            Err(RecvTimeoutError::Timeout) => Chunk::Samples(Vec::new()),
            Err(RecvTimeoutError::Disconnected) => Chunk::End,
        }
    }
}
