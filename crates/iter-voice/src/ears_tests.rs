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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
    let ears = Ears::new(
        source,
        THRESHOLD,
        fake_transcriber(calls.clone()),
        clock,
        Arc::new(AtomicBool::new(false)),
    );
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
        Arc::new(AtomicBool::new(false)),
    );
    ears.map(|heard| {
        let when = fed.get() as f64 / f64::from(SAMPLE_RATE);
        match heard {
            Heard::Turn { at, text } => (Kind::Turn(text), at, when),
            Heard::Speech { at } => (Kind::Speech, at, when),
            Heard::Quiet { at } => (Kind::Quiet, at, when),
            Heard::Words { .. } => unreachable!("no Words while iter is not talking"),
            Heard::Typed { .. } => unreachable!("the ears never type"),
            Heard::Draft { .. } => unreachable!("no Draft without `with_drafts`"),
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

// ---- Task 402 (no headphones), R2: while iter talks the ears give the open turn's words ----
//
// The API these tests expect: `Ears::new` takes a fifth argument, `talking: Arc<AtomicBool>`,
// the flag the loop sets while iter speaks (and for `ECHO_TAIL` after). While it is set and the
// gate is open, every `WORDS_EVERY` (1 s) of audio the ears transcribe the open turn's last 3 s
// at most and give `Heard::Words { at, text }`, so the loop can tell iter's own echo from the
// user. Not set: no extra transcription, exactly as before.

/// One item the ears gave, for the R2 tests.
#[derive(Debug, PartialEq)]
enum Item {
    Words(String),
    Turn(String),
    Speech,
    Quiet,
    Typed,
    Draft(String),
}

/// What the ears gave over `audio` (0.1 s chunks) with the `talking` flag raised once
/// `talking_from` seconds of audio were fed (0 from the start, infinity never): each item with
/// the audio fed (in seconds) when it was handed out, and the length (in samples) of each audio
/// the transcriber was given.
fn hear_talking(audio: Vec<f32>, talking_from: f64) -> (Vec<(Item, f64)>, Vec<usize>) {
    let fed = Rc::new(Cell::new(0usize));
    let mut chunks = audio
        .chunks(SAMPLE_RATE as usize / 10)
        .map(<[f32]>::to_vec)
        .collect::<Vec<_>>()
        .into_iter();
    let counter = fed.clone();
    let talking = Arc::new(AtomicBool::new(talking_from <= 0.0));
    let flag = talking.clone();
    let source = move || match chunks.next() {
        Some(chunk) => {
            if counter.get() as f64 / f64::from(SAMPLE_RATE) >= talking_from {
                flag.store(true, Ordering::SeqCst);
            }
            counter.set(counter.get() + chunk.len());
            Chunk::Samples(chunk)
        }
        None => Chunk::End,
    };
    let clock_fed = fed.clone();
    let clock: Box<dyn FnMut() -> NaiveDateTime> =
        Box::new(move || at(clock_fed.get() as f64 / f64::from(SAMPLE_RATE)));
    let lengths = Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = lengths.clone();
    let transcribe: Transcribe = Box::new(move |samples: &[f32]| {
        seen.borrow_mut().push(samples.len());
        let loud = crate::gate::rms(samples) > 0.1;
        Ok(if loud { "Make a task" } else { "for the web." }.to_string())
    });
    let ears = Ears::new(source, THRESHOLD, transcribe, clock, talking);
    let items = ears
        .map(|heard| {
            let when = fed.get() as f64 / f64::from(SAMPLE_RATE);
            let item = match heard {
                Heard::Words { text, .. } => Item::Words(text),
                Heard::Turn { text, .. } => Item::Turn(text),
                Heard::Speech { .. } => Item::Speech,
                Heard::Quiet { .. } => Item::Quiet,
                Heard::Typed { .. } => Item::Typed,
                Heard::Draft { text, .. } => Item::Draft(text),
            };
            (item, when)
        })
        .collect();
    let lengths = lengths.borrow().clone();
    (items, lengths)
}

/// R2: told that iter talks, 3 s of speech give its words about every second while the gate is
/// open (the first about 1 s after it opened at 0.5 s), each the transcript of the open turn.
/// Each transcription for words is of 3 s of audio at most. Task 442, R1: the turn was heard
/// wholly while iter talked, so it is never transcribed as a turn and gives no Turn text (an
/// empty Turn, or none).
#[test]
fn while_iter_talks_the_open_turn_gives_its_words_every_second() {
    let (items, lengths) = hear_talking([hush(0.5), tone(3.0, 0.3), hush(3.0)].concat(), 0.0);
    let words: Vec<_> = items
        .iter()
        .filter_map(|(item, when)| match item {
            Item::Words(text) => Some((text.as_str(), *when)),
            _ => None,
        })
        .collect();
    assert!(words.len() >= 2, "words every second of speech: {items:?}");
    assert!(
        words.iter().all(|(text, _)| *text == "Make a task"),
        "{words:?}"
    );
    assert!(
        words[0].1 >= 1.3 && words[0].1 <= 1.75,
        "the first words came {} s in, expected about 1.5 s",
        words[0].1
    );
    for pair in words.windows(2) {
        let gap = pair[1].1 - pair[0].1;
        assert!(
            (0.85..=1.2).contains(&gap),
            "words {gap} s apart, expected about 1 s: {words:?}"
        );
    }
    assert!(
        !items
            .iter()
            .any(|(item, _)| matches!(item, Item::Turn(text) if !text.is_empty())),
        "iter's own voice became a turn's text: {items:?}"
    );
    let three_seconds = 3 * SAMPLE_RATE as usize;
    assert_eq!(
        lengths.len(),
        words.len(),
        "one transcription per words item, none for the turn: {lengths:?}"
    );
    assert!(
        lengths.iter().all(|n| *n <= three_seconds && *n > 0),
        "words are of the open turn's last 3 s at most: {lengths:?}"
    );
}

/// R2/R6: not told that iter talks, the same speech gives no words and is transcribed once, as
/// before; told, silence alone is never transcribed.
#[test]
fn without_the_flag_no_words_and_one_transcription_per_turn() {
    let (items, lengths) = hear_talking(
        [hush(0.5), tone(3.0, 0.3), hush(3.0)].concat(),
        f64::INFINITY,
    );
    assert!(
        !items.iter().any(|(item, _)| matches!(item, Item::Words(_))),
        "{items:?}"
    );
    assert_eq!(
        lengths.len(),
        1,
        "one transcription for one turn: {lengths:?}"
    );
    assert_eq!(
        items
            .iter()
            .filter(|(item, _)| matches!(item, Item::Turn(_)))
            .count(),
        1
    );

    let (items, lengths) = hear_talking(hush(5.0), 0.0);
    assert!(lengths.is_empty(), "silence transcribed: {lengths:?}");
    assert!(
        items.iter().all(|(item, _)| *item == Item::Quiet),
        "{items:?}"
    );
}

/// Task 417 (refactor), characterization: the words' due time counts from when the turn opened,
/// talking or not, so a flag raised over a turn open for more than [`WORDS_EVERY`] gives its
/// words at the next chunk (not a second later), then about every second.
///
/// [`WORDS_EVERY`]: crate::ears::WORDS_EVERY
#[test]
fn a_flag_raised_over_a_long_open_turn_gives_its_words_at_once() {
    let (items, _) = hear_talking([hush(0.5), tone(4.0, 0.3), hush(3.0)].concat(), 2.95);
    let words: Vec<f64> = items
        .iter()
        .filter(|(item, _)| matches!(item, Item::Words(_)))
        .map(|(_, when)| *when)
        .collect();
    assert!(
        !words.is_empty(),
        "no words once the flag was up: {items:?}"
    );
    assert!(
        words[0] >= 2.95 && words[0] <= 3.15,
        "the first words came {} s in, expected at the next chunk after 2.95 s",
        words[0]
    );
    for pair in words.windows(2) {
        let gap = pair[1] - pair[0];
        assert!(
            (0.85..=1.2).contains(&gap),
            "words {gap} s apart, expected about 1 s: {words:?}"
        );
    }
}

// ---- Task 357 (a live transcript), R1/R2: drafts of the words heard so far ----
//
// The API these tests expect: `Ears::with_drafts(self, draft) -> Self`, `draft` a second
// transcriber (whisper tiny.en) with the main one's signature. With it, while the gate's stretch
// is open and iter is not talking, every `DRAFT_EVERY` (1 s) of audio the ears give
// `Heard::Draft { at, text }`: the held stretches' text (the main model's), then the draft
// transcriber's words for the open stretch; and when a stretch closes and is held, a Draft of the
// held text at once, before its Turn. Without `with_drafts`, nothing changes.

/// What the ears gave over `audio` (0.1 s chunks) with a main transcriber that hears "good" and,
/// when `drafts`, a draft one that hears "rough"; `talking` raised from the start or never. Each
/// item with the audio fed (in seconds) when it was handed out, and how often each transcriber
/// was called.
fn hear_drafts(audio: Vec<f32>, talking: bool, drafts: bool) -> (Vec<(Item, f64)>, usize, usize) {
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
    let main_calls = Rc::new(Cell::new(0usize));
    let draft_calls = Rc::new(Cell::new(0usize));
    let main = main_calls.clone();
    let transcribe: Transcribe = Box::new(move |_: &[f32]| {
        main.set(main.get() + 1);
        Ok("good".to_string())
    });
    let mut ears = Ears::new(
        source,
        THRESHOLD,
        transcribe,
        clock,
        Arc::new(AtomicBool::new(talking)),
    );
    if drafts {
        let calls = draft_calls.clone();
        ears = ears.with_drafts(move |samples: &[f32]| {
            assert!(!samples.is_empty(), "a draft of no audio");
            calls.set(calls.get() + 1);
            Ok("rough".to_string())
        });
    }
    let items = ears
        .map(|heard| {
            let when = fed.get() as f64 / f64::from(SAMPLE_RATE);
            let item = match heard {
                Heard::Words { text, .. } => Item::Words(text),
                Heard::Turn { text, .. } => Item::Turn(text),
                Heard::Speech { .. } => Item::Speech,
                Heard::Quiet { .. } => Item::Quiet,
                Heard::Typed { .. } => Item::Typed,
                Heard::Draft { text, .. } => Item::Draft(text),
            };
            (item, when)
        })
        .collect();
    (items, main_calls.get(), draft_calls.get())
}

/// Two stretches 1.2 s apart (the gate cuts them, the join holds them as one turn): the first is
/// open from 0.5 s, loud to 3.0 s, closed at 3.8 s; the second opens at 4.2 s, loud to 5.7 s,
/// closes at 6.5 s; the turn is released at 7.2 s.
fn two_stretches() -> Vec<f32> {
    [
        hush(0.5),
        tone(2.5, 0.3),
        hush(1.2),
        tone(1.5, 0.3),
        hush(3.0),
    ]
    .concat()
}

/// R1/R2: with drafts, the open stretch gives the draft transcriber's words about every second
/// (the first about 1 s after it opened); its close gives the main model's text at once; the
/// next stretch's drafts put the held text first; the last Draft is the whole held text and
/// comes before the Turn, none after it. The main model still transcribes each stretch once.
/// Fails today: no `Ears::with_drafts`, no `Heard::Draft`.
#[test]
fn while_the_user_speaks_drafts_come_every_second_and_each_pause_refreshes_them() {
    let (items, main_calls, draft_calls) = hear_drafts(two_stretches(), false, true);
    let drafts: Vec<(&str, f64)> = items
        .iter()
        .filter_map(|(item, when)| match item {
            Item::Draft(text) => Some((text.as_str(), *when)),
            _ => None,
        })
        .collect();
    let first: Vec<_> = drafts.iter().filter(|(_, w)| *w < 3.75).collect();
    assert!(
        first.len() >= 2,
        "drafts while the first stretch is open: {items:?}"
    );
    assert!(first.iter().all(|(t, _)| *t == "rough"), "{first:?}");
    assert!(
        (1.3..=1.75).contains(&first[0].1),
        "the first draft came {} s in, expected about 1.5 s",
        first[0].1
    );
    for pair in first.windows(2) {
        let gap = pair[1].1 - pair[0].1;
        assert!(
            (0.85..=1.2).contains(&gap),
            "drafts {gap} s apart: {first:?}"
        );
    }
    assert!(
        drafts
            .iter()
            .any(|(t, w)| *t == "good" && (3.75..=3.95).contains(w)),
        "the first pause gives the main model's text at once (about 3.8 s): {drafts:?}"
    );
    let second: Vec<_> = drafts
        .iter()
        .filter(|(_, w)| (4.3..6.45).contains(w))
        .collect();
    assert!(
        !second.is_empty(),
        "drafts while the second stretch is open: {drafts:?}"
    );
    assert!(
        second.iter().all(|(t, _)| *t == "good rough"),
        "the held text, then the open stretch's draft: {second:?}"
    );
    let turn = items
        .iter()
        .position(|(item, _)| matches!(item, Item::Turn(_)))
        .expect("the turn still comes");
    assert_eq!(items[turn].0, Item::Turn("good good".into()));
    let last_draft = items
        .iter()
        .rposition(|(item, _)| matches!(item, Item::Draft(_)))
        .unwrap();
    assert!(last_draft < turn, "a draft after the turn: {items:?}");
    assert_eq!(items[last_draft].0, Item::Draft("good good".into()));
    assert!(
        (6.45..=6.65).contains(&items[last_draft].1),
        "the second pause's draft came {} s in, expected about 6.5 s",
        items[last_draft].1
    );
    assert_eq!(main_calls, 2, "the main model once per stretch");
    assert_eq!(
        draft_calls,
        drafts.iter().filter(|(t, _)| t.ends_with("rough")).count(),
        "one draft transcription per rough draft"
    );
}

/// R1: while iter talks (its own voice may be what is heard) and without `with_drafts`, no
/// Draft at all and the draft transcriber is never called. Without drafts the turn comes as
/// before; task 442, R1: heard wholly while iter talks, it gives no Turn text.
#[test]
fn no_drafts_while_iter_talks_or_without_a_draft_transcriber() {
    for (talking, drafts) in [(true, true), (false, false)] {
        let (items, main_calls, draft_calls) = hear_drafts(two_stretches(), talking, drafts);
        assert!(
            !items.iter().any(|(item, _)| matches!(item, Item::Draft(_))),
            "talking {talking}, drafts {drafts}: {items:?}"
        );
        assert_eq!(draft_calls, 0);
        if talking {
            assert!(
                !items
                    .iter()
                    .any(|(item, _)| matches!(item, Item::Turn(text) if !text.is_empty())),
                "iter's own voice became a turn's text: {items:?}"
            );
        } else {
            assert_eq!(main_calls, 2);
            assert!(
                items
                    .iter()
                    .any(|(item, _)| *item == Item::Turn("good good".into())),
                "{items:?}"
            );
        }
    }
}

// ---- Task 442, R1: the audio heard while iter talks is never a turn's nor a draft's ----
//
// The ears cut the audio taken while `talking` is set out of the open turn before the turn or a
// draft is transcribed: a turn that straddles the end of the talk is transcribed from the first
// sample after it. `Heard::Words` still hear the whole open turn (they only decide a barge-in).

/// What [`hear_over_a_talk`] saw: the items, with the audio fed (in seconds) when each was handed
/// out, and the audio each transcriber was given, in order.
struct OverATalk {
    items: Vec<(Item, f64)>,
    main: Vec<Vec<f32>>,
    drafts: Vec<Vec<f32>>,
}

/// The ears over `audio` (0.1 s chunks) with the `talking` flag up while less than
/// `talking_until` seconds were fed, the fake main transcriber of [`fake_transcriber`] (by
/// loudness) and, when `drafts`, a draft transcriber that hears "rough"; both keep the audio
/// they were given.
fn hear_over_a_talk(audio: Vec<f32>, talking_until: f64, drafts: bool) -> OverATalk {
    let fed = Rc::new(Cell::new(0usize));
    let mut chunks = audio
        .chunks(SAMPLE_RATE as usize / 10)
        .map(<[f32]>::to_vec)
        .collect::<Vec<_>>()
        .into_iter();
    let counter = fed.clone();
    let talking = Arc::new(AtomicBool::new(talking_until > 0.0));
    let flag = talking.clone();
    let source = move || match chunks.next() {
        Some(chunk) => {
            let seconds = counter.get() as f64 / f64::from(SAMPLE_RATE);
            flag.store(seconds < talking_until, Ordering::SeqCst);
            counter.set(counter.get() + chunk.len());
            Chunk::Samples(chunk)
        }
        None => Chunk::End,
    };
    let clock_fed = fed.clone();
    let clock: Box<dyn FnMut() -> NaiveDateTime> =
        Box::new(move || at(clock_fed.get() as f64 / f64::from(SAMPLE_RATE)));
    let main = Rc::new(std::cell::RefCell::new(Vec::new()));
    let kept = main.clone();
    let transcribe: Transcribe = Box::new(move |samples: &[f32]| {
        kept.borrow_mut().push(samples.to_vec());
        let loud = crate::gate::rms(samples) > 0.1;
        Ok(if loud { "Make a task" } else { "for the web." }.to_string())
    });
    let mut ears = Ears::new(source, THRESHOLD, transcribe, clock, talking);
    let rough = Rc::new(std::cell::RefCell::new(Vec::new()));
    if drafts {
        let kept = rough.clone();
        ears = ears.with_drafts(move |samples: &[f32]| {
            kept.borrow_mut().push(samples.to_vec());
            Ok("rough".to_string())
        });
    }
    let items = ears
        .map(|heard| {
            let when = fed.get() as f64 / f64::from(SAMPLE_RATE);
            let item = match heard {
                Heard::Words { text, .. } => Item::Words(text),
                Heard::Turn { text, .. } => Item::Turn(text),
                Heard::Speech { .. } => Item::Speech,
                Heard::Quiet { .. } => Item::Quiet,
                Heard::Typed { .. } => Item::Typed,
                Heard::Draft { text, .. } => Item::Draft(text),
            };
            (item, when)
        })
        .collect();
    let (main, drafts) = (main.borrow().clone(), rough.borrow().clone());
    OverATalk {
        items,
        main,
        drafts,
    }
}

/// The loudest sample of `audio`.
fn peak(audio: &[f32]) -> f32 {
    audio.iter().fold(0.0, |m, s| m.max(s.abs()))
}

/// iter's echo (a 0.3 tone) from 0.5 s while it talks, up to 2.5 s; the user (a 0.1 tone) right
/// after, to 4.0 s: one turn of the gate that straddles the end of the talk.
fn echo_then_the_user() -> Vec<f32> {
    [hush(0.5), tone(2.0, 0.3), tone(1.5, 0.1), hush(3.0)].concat()
}

/// R1: a turn that straddles the end of the talk is transcribed from the first sample after it:
/// its text is the user's alone ("for the web.") and the audio given for it holds none of the
/// echo. Fails today: the whole turn, echo first, is transcribed ("Make a task").
#[test]
fn a_turn_straddling_the_end_of_the_talk_is_transcribed_from_after_it() {
    let out = hear_over_a_talk(echo_then_the_user(), 2.5, false);
    let turns: Vec<&str> = out
        .items
        .iter()
        .filter_map(|(item, _)| match item {
            Item::Turn(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(turns, ["for the web."], "{:?}", out.items);
    let turn = out.main.last().expect("the turn was transcribed");
    assert!(!turn.is_empty(), "the user's audio was cut too");
    assert!(
        peak(turn) <= 0.1 + 1e-3,
        "the turn's audio holds iter's echo (peak {})",
        peak(turn)
    );
}

/// R1, drafts: a stretch that straddles the end of the talk is drafted from after it only; every
/// draft transcription is of the user's audio, and no draft holds the echo's words. Fails today:
/// the draft transcribes the open stretch's last 30 s, echo included.
#[test]
fn drafts_hold_none_of_the_audio_heard_while_iter_talked() {
    let out = hear_over_a_talk(echo_then_the_user(), 2.5, true);
    assert!(
        !out.drafts.is_empty(),
        "the user's speech after the talk is drafted: {:?}",
        out.items
    );
    for audio in &out.drafts {
        assert!(!audio.is_empty(), "a draft of no audio");
        assert!(
            peak(audio) <= 0.1 + 1e-3,
            "a draft of iter's echo (peak {})",
            peak(audio)
        );
    }
    assert!(
        !out.items
            .iter()
            .any(|(item, _)| matches!(item, Item::Draft(t) if t.contains("Make a task"))),
        "{:?}",
        out.items
    );
}

// Task 460 (simplify 442), characterization: pass on 442's code and pin the paths the cuts in
// `Ears::clean`, `Ears::hold` and the words/drafts due-tracking touch.

/// A turn whose only audio after the talk is the gate's closing silence (iter's echo to 2.5 s,
/// the flag down from 2.6 s) gives an empty Turn and is never transcribed as a turn: only the
/// words heard while iter talked reach the main transcriber.
#[test]
fn a_turn_with_only_silence_after_the_talk_gives_no_words() {
    let out = hear_over_a_talk([hush(0.5), tone(2.0, 0.3), hush(3.0)].concat(), 2.6, false);
    let turns: Vec<&str> = out
        .items
        .iter()
        .filter_map(|(item, _)| match item {
            Item::Turn(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(turns, [""], "{:?}", out.items);
    let words = out
        .items
        .iter()
        .filter(|(item, _)| matches!(item, Item::Words(_)))
        .count();
    assert_eq!(
        out.main.len(),
        words,
        "the silence after the talk was transcribed: {:?}",
        out.items
    );
}

/// Unlike the words (see `a_flag_raised_over_a_long_open_turn_gives_its_words_at_once`), a
/// draft's due time moves on while iter talks: the stretch opened at 0.5 s, iter talked to 2.0 s,
/// and the first draft comes on the stretch's beat (about 2.5 s), not at the first chunk after
/// the talk; then about every second.
#[test]
fn after_a_talk_the_first_draft_keeps_the_stretchs_beat() {
    let audio = [hush(0.5), tone(1.5, 0.3), tone(2.5, 0.1), hush(3.0)].concat();
    let out = hear_over_a_talk(audio, 2.0, true);
    let drafts: Vec<f64> = out
        .items
        .iter()
        .filter(|(item, _)| matches!(item, Item::Draft(t) if t == "rough"))
        .map(|(_, when)| *when)
        .collect();
    assert!(
        !drafts.is_empty(),
        "no draft after the talk: {:?}",
        out.items
    );
    assert!(
        (2.35..=2.65).contains(&drafts[0]),
        "the first draft came {} s in, expected about 2.5 s: {drafts:?}",
        drafts[0]
    );
    for pair in drafts.windows(2) {
        let gap = pair[1] - pair[0];
        assert!(
            (0.85..=1.2).contains(&gap),
            "drafts {gap} s apart: {drafts:?}"
        );
    }
}
