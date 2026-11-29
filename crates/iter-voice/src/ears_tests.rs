//! Round 3, finding 2 of task 344: a short pause to think does not cut a request in two. The gate
//! still ends a turn at 0.8 s of silence and the turn is transcribed at once, but its text is
//! handed to the loop only when [`JOIN_WITHIN`] (1.5 s) of audio have passed since its last loud
//! window with no new turn open; a turn that opens meanwhile is joined to it. Measured in audio
//! time (samples), so these tests, the WAV and the microphone behave alike. No whisper: a fake
//! transcriber names each turn by how loud it is.

use crate::audio::SAMPLE_RATE;
use crate::ears::{Chunk, Ears, JOIN_WITHIN};
use crate::listen::Heard;
use chrono::{NaiveDate, NaiveDateTime};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

fn t0() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 29)
        .unwrap()
        .and_hms_opt(14, 5, 0)
        .unwrap()
}

/// `seconds` after the start of the audio.
fn at(seconds: f64) -> NaiveDateTime {
    t0() + chrono::Duration::milliseconds((seconds * 1000.0) as i64)
}

fn tone(seconds: f32, amplitude: f32) -> Vec<f32> {
    let n = (seconds * SAMPLE_RATE as f32) as usize;
    (0..n)
        .map(|i| {
            amplitude * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / SAMPLE_RATE as f32).sin()
        })
        .collect()
}

fn hush(seconds: f32) -> Vec<f32> {
    let n = (seconds * SAMPLE_RATE as f32) as usize;
    (0..n)
        .map(|i| if i % 2 == 0 { 0.001 } else { -0.001 })
        .collect()
}

const THRESHOLD: f32 = 0.02;

/// The fake whisper: a loud turn (a 0.3 tone) is "Make a task", a softer one (0.1) is
/// "for the web."; it counts its calls.
fn fake_transcriber(calls: Rc<Cell<usize>>) -> Box<dyn FnMut(&[f32]) -> crate::Result<String>> {
    Box::new(move |samples: &[f32]| {
        calls.set(calls.get() + 1);
        let loud = crate::gate::rms(samples) > 0.1;
        Ok(if loud { "Make a task" } else { "for the web." }.to_string())
    })
}

/// What came out, with the audio fed (in seconds) when each item was handed out.
struct Out {
    turns: Vec<(NaiveDateTime, String, f64)>,
    calls: usize,
}

/// Runs the ears over `audio` in 0.1 s chunks (as the WAV source does), then the end; the clock
/// is the audio fed so far.
fn hear(audio: Vec<f32>) -> Out {
    let fed = Rc::new(Cell::new(0usize));
    let mut chunks = audio
        .chunks(SAMPLE_RATE as usize / 10)
        .map(<[f32]>::to_vec)
        .collect::<Vec<_>>()
        .into_iter();
    let counter = fed.clone();
    let source = move || match chunks.next() {
        Some(chunk) => {
            counter.set(counter.get() + chunk.len());
            Chunk::Samples(chunk)
        }
        None => Chunk::End,
    };
    let clock_fed = fed.clone();
    let clock: Box<dyn FnMut() -> NaiveDateTime> =
        Box::new(move || at(clock_fed.get() as f64 / f64::from(SAMPLE_RATE)));
    let calls = Rc::new(Cell::new(0));
    let ears = Ears::new(source, THRESHOLD, fake_transcriber(calls.clone()), clock);
    let mut turns = Vec::new();
    for heard in ears {
        let when = fed.get() as f64 / f64::from(SAMPLE_RATE);
        if let Heard::Turn { at, text } = heard {
            turns.push((at, text, when));
        }
    }
    Out {
        turns,
        calls: calls.get(),
    }
}

#[test]
fn a_pause_up_to_a_second_and_a_half_joins() {
    assert_eq!(JOIN_WITHIN, Duration::from_millis(1500));
}

/// Two bursts 1.2 s apart (longer than the gate's 0.8 s, so the gate cuts them) come out as one
/// turn: the two texts joined in order, at the time of the first one (its words began at
/// 0.5 s and the gate closed it at 2.3 s; the second began at 2.7 s).
#[test]
fn two_bursts_1_2_seconds_apart_are_one_turn_with_the_first_ones_time() {
    let audio = [
        hush(0.5),
        tone(1.0, 0.3),
        hush(1.2),
        tone(1.0, 0.1),
        hush(3.0),
    ]
    .concat();
    let out = hear(audio);
    assert_eq!(
        out.turns.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(),
        ["Make a task for the web."],
        "{:?}",
        out.turns
    );
    let (when, _, _) = &out.turns[0];
    assert!(
        *when >= at(0.5) && *when <= at(2.4),
        "the joined turn is at {when}, not the first one's time"
    );
}

/// Two seconds apart is two turns, in order, each at its own time; and the first is handed out
/// when the 1.5 s since its last loud window have passed (about 3.0 s in), before the second is
/// heard: the join adds no wait beyond that window.
#[test]
fn two_bursts_2_seconds_apart_are_two_turns() {
    let audio = [
        hush(0.5),
        tone(1.0, 0.3),
        hush(2.0),
        tone(1.0, 0.1),
        hush(3.0),
    ]
    .concat();
    let out = hear(audio);
    assert_eq!(
        out.turns.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(),
        ["Make a task", "for the web."],
        "{:?}",
        out.turns
    );
    let (first_at, _, first_out) = &out.turns[0];
    let (second_at, _, _) = &out.turns[1];
    assert!(*first_at <= at(2.4), "{first_at}");
    assert!(
        *second_at >= at(3.5),
        "the second turn is at {second_at}, before its words began"
    );
    assert!(
        (2.9..=3.25).contains(first_out),
        "the first turn was handed out {first_out} s into the audio, expected about 3.0 s"
    );
    assert_eq!(
        out.calls, 2,
        "each turn is transcribed once, as soon as the gate ends it"
    );
}

/// A turn still held when the input ends (the end of a WAV, Ctrl-C) comes out: here the gate
/// closed it (0.8 s of silence) but the 1.5 s had not passed.
#[test]
fn a_turn_held_at_the_end_of_the_input_still_comes_out() {
    let out = hear([hush(0.5), tone(1.0, 0.3), hush(1.0)].concat());
    assert_eq!(
        out.turns.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(),
        ["Make a task"],
        "{:?}",
        out.turns
    );
    assert!(out.turns[0].0 <= at(2.4), "{}", out.turns[0].0);
}

/// Speech still going at the end (no silence at all) is flushed, transcribed and handed out
/// once; with a turn held before it, the two are joined.
#[test]
fn speech_at_the_end_is_flushed_and_joined_to_a_held_turn() {
    let out = hear([hush(0.5), tone(1.0, 0.3)].concat());
    assert_eq!(
        out.turns.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(),
        ["Make a task"]
    );

    let out = hear([hush(0.5), tone(1.0, 0.3), hush(1.0), tone(1.0, 0.1)].concat());
    assert_eq!(
        out.turns.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(),
        ["Make a task for the web."],
        "{:?}",
        out.turns
    );
}
