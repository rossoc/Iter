//! The energy gate: mono 16 kHz cut into turns. A turn starts at the first window louder than the
//! threshold and ends after [`END_AFTER`] of quieter windows. whisper's own VAD then drops what
//! is not speech; this only decides where a turn ends.

use crate::audio::{SAMPLE_RATE, samples_in};
use std::time::Duration;

/// The silence that ends a turn.
pub const END_AFTER: Duration = Duration::from_millis(800);

/// The window the loudness is measured over: 10 ms.
const WINDOW: usize = (SAMPLE_RATE / 100) as usize;

/// Kept from before the first loud window, so a soft first consonant is not cut.
const PRE_ROLL: usize = 3 * (SAMPLE_RATE / 10) as usize;

/// A turn with less loud audio than this (a click, a cough) is dropped.
const MIN_SPEECH: usize = 15 * WINDOW;

/// The root mean square of `samples`; 0 for none.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

pub struct Gate {
    threshold: f32,
    /// Samples not yet a whole window.
    pending: Vec<f32>,
    /// The last [`PRE_ROLL`] samples while no turn is open.
    before: Vec<f32>,
    /// The open turn, if any.
    turn: Option<Vec<f32>>,
    loud: usize,
    quiet: usize,
    /// The samples measured so far (whole windows).
    seen: usize,
    /// Where the last loud window ended, in samples since the start.
    speech_end: usize,
    /// The open (or just closed) turn's loud audio reached [`MIN_SPEECH`] and nobody was told yet.
    began: bool,
    /// Where the open (or last closed) turn starts, its pre-roll included, in samples since the
    /// start.
    start: usize,
}

impl Gate {
    pub fn new(threshold: f32) -> Self {
        Gate {
            threshold,
            pending: Vec::new(),
            before: Vec::new(),
            turn: None,
            loud: 0,
            quiet: 0,
            seen: 0,
            speech_end: 0,
            began: false,
            start: 0,
        }
    }

    /// The samples measured so far: the audio time of the gate.
    pub fn seen(&self) -> usize {
        self.seen
    }

    /// Where the speech last ended (the end of the last loud window), in samples since the start.
    pub fn speech_end(&self) -> usize {
        self.speech_end
    }

    /// Where the open turn (or, none open, the last one closed) starts, its pre-roll included, in
    /// samples since the start.
    pub fn turn_start(&self) -> usize {
        self.start
    }

    /// Whether `samples` (a part of a turn) hold as much loud audio as a turn must ([`MIN_SPEECH`]).
    pub fn is_speech(&self, samples: &[f32]) -> bool {
        let loud = samples
            .chunks(WINDOW)
            .filter(|window| rms(window) > self.threshold)
            .count();
        loud * WINDOW >= MIN_SPEECH
    }

    /// Whether a turn is open (speech began and has not been followed by [`END_AFTER`] of quiet).
    pub fn is_open(&self) -> bool {
        self.turn.is_some()
    }

    /// The open turn's last `max` samples at most (with its pre-roll); `None` when no turn is open.
    pub fn open_audio(&self, max: usize) -> Option<&[f32]> {
        self.turn
            .as_deref()
            .map(|turn| &turn[turn.len().saturating_sub(max)..])
    }

    /// True once per turn, at the first call after its loud audio reached [`MIN_SPEECH`] (what
    /// makes it worth transcribing, so a click never says it). The report waits for the caller: a
    /// turn begun and ended inside one push still says it.
    pub fn began(&mut self) -> bool {
        std::mem::take(&mut self.began)
    }

    /// Feeds `samples`; a turn when this ended one.
    pub fn push(&mut self, samples: &[f32]) -> Option<Vec<f32>> {
        self.pending.extend_from_slice(samples);
        let whole = self.pending.len() / WINDOW * WINDOW;
        let windows: Vec<f32> = self.pending.drain(..whole).collect();
        let mut done = None;
        for window in windows.chunks(WINDOW) {
            if let Some(turn) = self.window(window) {
                // a turn per push at most matters only to a caller with huge pushes: keep the first
                done.get_or_insert(turn);
            }
        }
        done
    }

    fn window(&mut self, window: &[f32]) -> Option<Vec<f32>> {
        let loud = rms(window) > self.threshold;
        self.seen += window.len();
        if loud {
            self.speech_end = self.seen;
        }
        match &mut self.turn {
            None if loud => {
                let mut turn = std::mem::take(&mut self.before);
                turn.extend_from_slice(window);
                self.start = self.seen - turn.len();
                self.turn = Some(turn);
                self.loud = WINDOW;
                self.quiet = 0;
                None
            }
            None => {
                self.before.extend_from_slice(window);
                let extra = self.before.len().saturating_sub(PRE_ROLL);
                self.before.drain(..extra);
                None
            }
            Some(turn) => {
                turn.extend_from_slice(window);
                if loud {
                    self.loud += WINDOW;
                    self.quiet = 0;
                    if self.loud == MIN_SPEECH {
                        self.began = true;
                    }
                    return None;
                }
                self.quiet += WINDOW;
                if self.quiet >= samples_in(END_AFTER) {
                    return self.close();
                }
                None
            }
        }
    }

    /// The turn in progress, if any (at the end of the input).
    pub fn flush(&mut self) -> Option<Vec<f32>> {
        if let Some(turn) = &mut self.turn {
            turn.append(&mut self.pending);
        }
        self.close()
    }

    fn close(&mut self) -> Option<Vec<f32>> {
        let turn = self.turn.take()?;
        let loud = std::mem::take(&mut self.loud);
        self.quiet = 0;
        (loud >= MIN_SPEECH).then_some(turn)
    }
}
