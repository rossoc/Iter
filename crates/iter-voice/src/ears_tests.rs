//! Round 3, finding 2 of task 344: a short pause to think does not cut a request in two. The gate
//! still ends a turn at 0.8 s of silence and the turn is transcribed at once, but its text is
//! handed to the loop only when [`JOIN_WITHIN`] (1.5 s) of audio have passed since its last loud
//! window with no new turn open; a turn that opens meanwhile is joined to it. Measured in audio
//! time (samples), so these tests, the WAV and the microphone behave alike. No whisper: a fake
//! transcriber names each turn by how loud it is.
//!
//! Round 4 (barge-in): the ears also say when speech began (`Heard::Speech`, once per turn of the
//! gate, after 0.15 s of loud audio) and give an item at least every 0.1 s of audio, so the loop
//! can stop the agent at once and never waits on the ears.

use crate::audio::SAMPLE_RATE;
use crate::ears::{Chunk, Ears, JOIN_WITHIN, Transcribe};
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
fn fake_transcriber(calls: Rc<Cell<usize>>) -> Transcribe {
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

// ---- Round 4 (barge-in), decisions 1 and 2: the ears never keep the loop waiting ----

/// What an item was, for the round 4 tests.
#[derive(Debug, PartialEq)]
enum Kind {
    Turn(String),
    Speech,
    Quiet,
}

/// Every item the ears gave over `audio` fed in chunks of `chunk` seconds, then the end: its kind,
/// its time, and the audio fed (in seconds) when it was handed out.
fn items(audio: Vec<f32>, chunk: f32) -> Vec<(Kind, NaiveDateTime, f64)> {
    let fed = Rc::new(Cell::new(0usize));
    let size = (chunk * SAMPLE_RATE as f32) as usize;
    let mut chunks = audio
        .chunks(size)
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
    let ears = Ears::new(
        source,
        THRESHOLD,
        fake_transcriber(Rc::new(Cell::new(0))),
        clock,
    );
    ears.map(|heard| {
        let when = fed.get() as f64 / f64::from(SAMPLE_RATE);
        match heard {
            Heard::Turn { at, text } => (Kind::Turn(text), at, when),
            Heard::Speech { at } => (Kind::Speech, at, when),
            Heard::Quiet { at } => (Kind::Quiet, at, when),
            Heard::Typed { .. } => unreachable!("the ears never type"),
        }
    })
    .collect()
}

/// Decision 2: as soon as the turn's loud audio reaches 0.15 s the ears say that speech began,
/// stamped then (0.5 s + 0.15 s, give or take a chunk), long before its text (about 3 s in, when
/// the 1.5 s join window has passed). This is what stops the agent within about 0.3 s.
#[test]
fn the_ears_say_speech_began_before_the_turns_text() {
    let out = items([hush(0.5), tone(1.0, 0.3), hush(3.0)].concat(), 0.1);
    let speech: Vec<_> = out.iter().filter(|i| i.0 == Kind::Speech).collect();
    assert_eq!(speech.len(), 1, "{out:?}");
    let (_, when, handed) = speech[0];
    assert!(
        *when >= at(0.6) && *when <= at(0.8),
        "speech began is stamped {when}"
    );
    assert!(*handed <= 0.85, "speech began handed out {handed} s in");
    let speech_index = out.iter().position(|i| i.0 == Kind::Speech).unwrap();
    let turn_index = out
        .iter()
        .position(|i| matches!(i.0, Kind::Turn(_)))
        .expect("the turn's text");
    assert!(speech_index < turn_index, "{out:?}");
    assert_eq!(out[turn_index].0, Kind::Turn("Make a task".into()));
}

/// A click (0.05 s loud) is not speech: no `Speech`, no turn. Typing must not stop the agent for
/// nothing more than the gate already lets through.
#[test]
fn a_click_is_no_speech() {
    let out = items([hush(0.5), tone(0.05, 0.3), hush(3.0)].concat(), 0.1);
    assert!(
        out.iter().all(|i| i.0 == Kind::Quiet),
        "a click gave more than Quiet: {:?}",
        out.iter()
            .filter(|i| i.0 != Kind::Quiet)
            .collect::<Vec<_>>()
    );
}

/// Speech began is said once per turn of the gate: two bursts 1.2 s apart (two gate turns joined
/// into one text) say it twice, each at its own beginning, and the joined text comes after both.
#[test]
fn speech_began_is_said_once_per_turn_of_the_gate() {
    let out = items(
        [
            hush(0.5),
            tone(1.0, 0.3),
            hush(1.2),
            tone(1.0, 0.1),
            hush(3.0),
        ]
        .concat(),
        0.1,
    );
    let speech: Vec<_> = out.iter().filter(|i| i.0 == Kind::Speech).collect();
    assert_eq!(speech.len(), 2, "{out:?}");
    assert!(speech[0].1 <= at(0.8) && speech[1].1 >= at(2.7) && speech[1].1 <= at(3.0));
    let turns: Vec<_> = out
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i.0, Kind::Turn(_)))
        .collect();
    assert_eq!(turns.len(), 1, "{out:?}");
    assert_eq!(turns[0].1.0, Kind::Turn("Make a task for the web.".into()));
    let last_speech = out.iter().rposition(|i| i.0 == Kind::Speech).unwrap();
    assert!(last_speech < turns[0].0);
}

/// Decision 1: the loop never waits on the ears for long. Whatever the source's chunk size (the
/// WAV gives 0.1 s, a microphone often 10 ms), an item comes out at least every 0.1 s of audio
/// (one chunk of slack), also during speech and while a turn is held for the join; and their
/// times never go back.
#[test]
fn an_item_comes_at_least_every_tenth_of_a_second_of_audio() {
    for chunk in [0.1, 0.05, 0.01] {
        let out = items(
            [
                hush(0.5),
                tone(1.0, 0.3),
                hush(1.2),
                tone(1.0, 0.1),
                hush(3.0),
            ]
            .concat(),
            chunk,
        );
        let mut last = 0.0;
        for (kind, _, handed) in &out {
            assert!(
                handed - last <= 0.1 + f64::from(chunk) + 1e-6,
                "chunks of {chunk} s: nothing from {last} s to {handed} s (then {kind:?})"
            );
            last = *handed;
        }
        assert!(
            last >= 6.6,
            "chunks of {chunk} s: the items stop at {last} s"
        );
        let quiets: Vec<_> = out.iter().filter(|i| i.0 == Kind::Quiet).collect();
        assert!(
            quiets.windows(2).all(|w| w[0].1 <= w[1].1),
            "chunks of {chunk} s: a Quiet went back in time"
        );
    }
}

// ---- task 358, round 4 (R33): no level writes while the listen is paused -----------------------

/// A fresh transcripts folder for `tag`.
fn level_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-voice-level-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Feeds the microphone's source half a second of loud tone (mono 16 kHz, in 0.1 s chunks), as the
/// stream would, with `dir` as its transcripts folder; what `listen.level` holds after.
fn level_after_loud_audio(dir: &std::path::Path) -> Option<String> {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
    for chunk in tone(0.5, 0.3).chunks(SAMPLE_RATE as usize / 10) {
        tx.send(chunk.to_vec()).unwrap();
    }
    let stop = Arc::new(AtomicBool::new(false));
    let mut source = crate::ears::microphone_source(rx, 1, SAMPLE_RATE, stop, dir.to_path_buf());
    for _ in 0..5 {
        let _ = source();
    }
    std::fs::read_to_string(iter_core::voice::listen_state::level_file(dir)).ok()
}

/// R33 (task 358, round 4): while the listen is paused (`listen.paused` flag, the web's pause) the
/// microphone's level is not written: `listen.level` keeps what it held (or stays absent), so the
/// disk is not touched ten times a second for a meter nobody shows. Not paused, the same audio
/// writes it (the check can see a write). Fails today: the level is written paused or not.
#[test]
fn a_paused_listen_does_not_write_the_level() {
    let heard = level_dir("heard");
    let written = level_after_loud_audio(&heard);
    assert!(
        written
            .as_deref()
            .and_then(|t| t.trim().parse::<f32>().ok())
            .is_some_and(|l| l > 0.5),
        "not paused, a loud tone writes a high level: {written:?}"
    );

    let paused = level_dir("paused");
    iter_core::voice::listen_state::pause(&paused).unwrap();
    let old = "0.125\n";
    std::fs::write(iter_core::voice::listen_state::level_file(&paused), old).unwrap();
    let after = level_after_loud_audio(&paused);
    assert!(
        after.is_none() || after.as_deref() == Some(old),
        "paused, the level was rewritten: {after:?} (was {old:?})"
    );
}
