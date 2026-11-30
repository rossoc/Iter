//! The energy gate: mono 16 kHz cut into turns. A turn starts at the first window louder than the
//! threshold and ends after [`END_AFTER`] of quieter windows. whisper's own VAD then drops what
//! is not speech; this only decides where a turn ends.

use crate::audio::SAMPLE_RATE;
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

/// How often [`Meter`] gives a level to write: a few times a second (the web asks every 150 ms).
pub const LEVEL_EVERY: Duration = Duration::from_millis(100);

/// The microphone's level for the web's meter (task 358, R28): the loudness of what was heard,
/// on a decibel scale from [`Meter::FLOOR`] (0) to [`Meter::CEILING`] (1), smoothed so it rises
/// at once and falls back gently.
#[derive(Debug, Default)]
pub struct Meter {
    level: f32,
    /// Samples heard since the last level given.
    since: usize,
}

impl Meter {
    /// The loudness that is 0: a quiet room (about 0.001 RMS).
    pub const FLOOR: f32 = -60.0;
    /// The loudness that is 1: speech close to the microphone (about 0.3 RMS).
    pub const CEILING: f32 = -10.0;

    /// The level `samples` (mono 16 kHz) bring it to, 0 to 1; `Some` once [`LEVEL_EVERY`] of
    /// audio was heard since the last one given, so a writer writes it a few times a second.
    pub fn hear(&mut self, samples: &[f32]) -> Option<f32> {
        if samples.is_empty() {
            return None;
        }
        let r = rms(samples);
        let db = if r > 0.0 {
            20.0 * r.log10()
        } else {
            Self::FLOOR
        };
        let target = ((db - Self::FLOOR) / (Self::CEILING - Self::FLOOR)).clamp(0.0, 1.0);
        let k = if target > self.level { 0.6 } else { 0.25 };
        self.level += (target - self.level) * k;
        self.since += samples.len();
        let every = (LEVEL_EVERY.as_millis() as usize) * SAMPLE_RATE as usize / 1000;
        if self.since < every {
            return None;
        }
        self.since = 0;
        Some(self.level)
    }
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

    /// Whether a turn is open (speech began and has not been followed by [`END_AFTER`] of quiet).
    pub fn is_open(&self) -> bool {
        self.turn.is_some()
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
                let end = (END_AFTER.as_millis() as usize) * (SAMPLE_RATE as usize) / 1000;
                if self.quiet >= end {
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
