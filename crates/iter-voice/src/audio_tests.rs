//! V1 of task 344, the pure half of the ears: what the device gives (44.1/48 kHz, often stereo)
//! becomes mono 16 kHz for whisper, and an energy gate cuts it into turns at about 0.8 s of
//! silence. No microphone: the samples are made here.

use crate::audio::{SAMPLE_RATE, to_mono_16k};
use crate::gate::{END_AFTER, Gate, rms};
use std::time::Duration;

/// `seconds` of a 440 Hz tone at `amplitude`, mono 16 kHz.
fn tone(seconds: f32, amplitude: f32) -> Vec<f32> {
    let n = (seconds * SAMPLE_RATE as f32) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            amplitude * (2.0 * std::f32::consts::PI * 440.0 * t).sin()
        })
        .collect()
}

/// `seconds` of near-silence (a faint hiss, as a real room gives, well under the threshold).
fn hush(seconds: f32) -> Vec<f32> {
    let n = (seconds * SAMPLE_RATE as f32) as usize;
    (0..n)
        .map(|i| if i % 2 == 0 { 0.001 } else { -0.001 })
        .collect()
}

/// The threshold the tests use: the tone is ~0.21 RMS, the hiss 0.001.
const THRESHOLD: f32 = 0.02;

/// Feeds `samples` to a fresh gate in chunks of `chunk`, then flushes; the turns it gave.
fn turns(samples: &[f32], chunk: usize) -> Vec<Vec<f32>> {
    let mut gate = Gate::new(THRESHOLD);
    let mut out = Vec::new();
    for piece in samples.chunks(chunk) {
        out.extend(gate.push(piece));
    }
    out.extend(gate.flush());
    out
}

fn seconds(turn: &[f32]) -> f32 {
    turn.len() as f32 / SAMPLE_RATE as f32
}

#[test]
fn whisper_wants_16_khz() {
    assert_eq!(SAMPLE_RATE, 16_000);
}

#[test]
fn the_rms_of_silence_is_zero_and_of_a_constant_its_size() {
    assert_eq!(rms(&[0.0; 100]), 0.0);
    assert!((rms(&[0.5; 100]) - 0.5).abs() < 1e-6);
    assert!((rms(&[-0.5, 0.5, -0.5, 0.5]) - 0.5).abs() < 1e-6);
    assert_eq!(rms(&[]), 0.0, "an empty window is silence, not NaN");
}

/// Stereo is averaged into one channel: opposite channels cancel, equal ones stay.
#[test]
fn stereo_is_averaged_to_mono() {
    let interleaved = [1.0, -1.0, 0.5, 0.5, 0.2, 0.4];
    let mono = to_mono_16k(&interleaved, 2, SAMPLE_RATE);
    assert_eq!(mono.len(), 3, "{mono:?}");
    assert!(mono[0].abs() < 1e-6, "{mono:?}");
    assert!((mono[1] - 0.5).abs() < 1e-6, "{mono:?}");
    assert!((mono[2] - 0.3).abs() < 1e-6, "{mono:?}");
}

/// Mono 16 kHz goes through as it is.
#[test]
fn mono_16_khz_is_left_alone() {
    let samples = tone(0.1, 0.3);
    assert_eq!(to_mono_16k(&samples, 1, SAMPLE_RATE), samples);
}

/// One second at the device's rate is one second at 16 kHz (within a sample), for the rates a
/// Mac microphone gives.
#[test]
fn the_device_rate_is_resampled_to_16_khz() {
    for rate in [48_000u32, 44_100, 22_050, 8_000] {
        let one_second = vec![0.25f32; rate as usize];
        let out = to_mono_16k(&one_second, 1, rate);
        assert!(
            (out.len() as i64 - 16_000).abs() <= 1,
            "{rate} Hz gave {} samples",
            out.len()
        );
        // a constant stays the constant: linear interpolation adds nothing
        assert!(out.iter().all(|s| (s - 0.25).abs() < 1e-6), "{rate} Hz");
    }
    // stereo 48 kHz, the common case: half the samples per channel, a third of the rate
    let stereo = vec![0.1f32; 2 * 48_000];
    assert!((to_mono_16k(&stereo, 2, 48_000).len() as i64 - 16_000).abs() <= 1);
}

/// Linear resampling keeps a rising ramp rising (no reordering, no wrap at the ends).
#[test]
fn a_ramp_stays_a_ramp() {
    let ramp: Vec<f32> = (0..4_800).map(|i| i as f32 / 4_800.0).collect();
    let out = to_mono_16k(&ramp, 1, 48_000);
    assert!(out.windows(2).all(|w| w[1] >= w[0]), "not monotonic");
    assert!(
        out[0] < 0.01 && *out.last().unwrap() > 0.98,
        "{:?}",
        (out[0], out.last())
    );
}

#[test]
fn a_turn_ends_after_about_0_8_seconds_of_silence() {
    assert_eq!(END_AFTER, Duration::from_millis(800));
}

/// Nothing said, nothing given: the hiss of a quiet room is no turn.
#[test]
fn silence_is_no_turn() {
    assert!(turns(&hush(5.0), 480).is_empty());
    assert!(turns(&[], 480).is_empty());
}

/// One sentence then silence: one turn that holds the sentence, and not the seconds of silence
/// after it (at most the 0.8 s that ended it, and a window).
#[test]
fn one_utterance_then_silence_is_one_turn() {
    let audio = [hush(1.0), tone(1.5, 0.3), hush(3.0)].concat();
    for chunk in [160, 480, 1_000] {
        let got = turns(&audio, chunk);
        assert_eq!(got.len(), 1, "chunk {chunk}: {} turns", got.len());
        let len = seconds(&got[0]);
        assert!(
            (1.5..=1.5 + 0.8 + 0.1 + 0.3).contains(&len),
            "chunk {chunk}: a turn of {len} s"
        );
        assert!(rms(&got[0]) > THRESHOLD, "the turn holds the speech");
    }
}

/// The turn ends at the silence, not at the flush: given before the input runs out.
#[test]
fn the_turn_is_given_as_soon_as_the_silence_is_long_enough() {
    let mut gate = Gate::new(THRESHOLD);
    let mut given_at = None;
    let audio = [tone(1.0, 0.3), hush(3.0)].concat();
    for (i, piece) in audio.chunks(160).enumerate() {
        if gate.push(piece).is_some() {
            given_at = Some((i + 1) * 160);
            break;
        }
    }
    let at = given_at.expect("a turn before the end of the input") as f32 / SAMPLE_RATE as f32;
    assert!(
        (1.7..=2.0).contains(&at),
        "given at {at} s, expected about 1.8 s"
    );
}

/// A pause shorter than 0.8 s (a breath between two clauses) does not split the turn.
#[test]
fn a_short_pause_does_not_split_a_turn() {
    let audio = [tone(1.0, 0.3), hush(0.4), tone(1.0, 0.3), hush(2.0)].concat();
    let got = turns(&audio, 480);
    assert_eq!(got.len(), 1, "{} turns", got.len());
    assert!(seconds(&got[0]) >= 2.4, "{} s", seconds(&got[0]));
}

/// Two sentences a second and a half apart are two turns, in order.
#[test]
fn a_long_pause_makes_two_turns() {
    let audio = [tone(1.0, 0.3), hush(1.5), tone(0.5, 0.1), hush(2.0)].concat();
    let got = turns(&audio, 480);
    assert_eq!(got.len(), 2, "{} turns", got.len());
    // the first was the loud one
    assert!(rms(&got[0]) > rms(&got[1]), "out of order");
}

/// Speech still going when the input ends (Ctrl-C, end of the WAV) is flushed as a last turn.
#[test]
fn speech_at_the_end_of_the_input_is_flushed() {
    let mut gate = Gate::new(THRESHOLD);
    assert!(gate.push(&tone(1.0, 0.3)).is_none());
    let last = gate.flush().expect("the speech in progress");
    assert!(seconds(&last) >= 0.9);
    assert!(gate.flush().is_none(), "flushed once");
}

// ---- Round 4 of task 344 (barge-in), decision 2: the interruption is the gate's ----

/// The gate says once per turn that speech began, when the turn's loud audio reaches 0.15 s (the
/// measure that already decides a turn is worth transcribing): not at the first loud window, not
/// again while the same turn goes on, and again for the next turn.
#[test]
fn the_gate_says_once_per_turn_that_speech_began() {
    let mut gate = Gate::new(THRESHOLD);
    gate.push(&hush(0.3));
    assert!(!gate.began(), "no speech yet");
    gate.push(&tone(0.1, 0.3));
    assert!(!gate.began(), "0.1 s of loud audio is not yet speech");
    gate.push(&tone(0.1, 0.3));
    assert!(gate.began(), "0.2 s of loud audio is speech");
    assert!(!gate.began(), "said once, not at every call");
    gate.push(&tone(0.5, 0.3));
    assert!(!gate.began(), "the same turn goes on: not said again");
    assert!(gate.push(&hush(1.0)).is_some(), "the turn ended");
    assert!(!gate.began());
    gate.push(&tone(0.3, 0.3));
    assert!(gate.began(), "a new turn says it again");
}

/// A click or a short knock (less than 0.15 s of loud audio) never says that speech began, and
/// is no turn.
#[test]
fn a_click_never_says_speech_began() {
    for knock in [0.03, 0.1] {
        let mut gate = Gate::new(THRESHOLD);
        let mut turns = Vec::new();
        for piece in [hush(0.3), tone(knock, 0.3), hush(1.5)] {
            turns.extend(gate.push(&piece));
            assert!(!gate.began(), "a {knock} s knock said speech began");
        }
        assert!(turns.is_empty());
    }
}

/// A turn that begins and ends inside one push (a caller with big pushes) still says, once, that
/// speech began: the report waits for the caller, it is not lost with the turn.
#[test]
fn speech_begun_and_ended_in_one_push_is_still_said() {
    let mut gate = Gate::new(THRESHOLD);
    let turn = gate.push(&[hush(0.3), tone(0.4, 0.3), hush(1.0)].concat());
    assert!(turn.is_some(), "the push ended a turn");
    assert!(gate.began(), "its beginning is still said");
    assert!(!gate.began(), "once");
}

// ---- task 358, round 3 (R28): the microphone's level for the web's meter ---------------------------

/// Silence is 0, a loud tone near 1, a level within 0 and 1 always; it is given about every 100 ms
/// of audio (a few times a second), not on every chunk.
#[test]
fn the_meter_reads_the_level_a_few_times_a_second() {
    use crate::gate::Meter;
    let mut meter = Meter::default();
    let chunk = SAMPLE_RATE as usize / 100; // 10 ms
    let mut given = Vec::new();
    for _ in 0..100 {
        given.extend(meter.hear(&hush(0.01)[..chunk]));
    }
    assert_eq!(
        given.len(),
        10,
        "one level per 100 ms of a second: {given:?}"
    );
    assert!(given.iter().all(|l| *l == 0.0), "silence is 0: {given:?}");
    let loud: Vec<f32> = (0..30)
        .filter_map(|_| meter.hear(&tone(0.1, 0.5)))
        .collect();
    let last = *loud.last().expect("a level");
    assert!(last > 0.9 && last <= 1.0, "a loud tone is near 1: {loud:?}");
    let falling: Vec<f32> = (0..3).filter_map(|_| meter.hear(&hush(0.1))).collect();
    assert!(
        falling.windows(2).all(|w| w[1] < w[0]) && falling[0] > 0.0,
        "it falls back gently, not at once: {falling:?}"
    );
    assert!(meter.hear(&[]).is_none());
}
