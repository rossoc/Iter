//! Task 402, R4: on loudspeakers the ears hear iter's own `say`. Whether words heard while iter
//! talks are only that echo is a pure question, answered by `echo::is_echo(heard, spoken)`:
//! both sides lowercased, punctuation made into spaces (so `app/fix-it` matches whisper's "app
//! fix it"); a heard word is foreign when no spoken word equals it; the words are echo iff fewer
//! than 2 are foreign and the foreign ones are under half of them. Nothing heard is echo.
//!
//! Task 442, R3 (#418): a foreign word that is a stop word (stop, wait, hold, pause, quiet,
//! enough, iter) makes the words not echo, however long the echo around it: a "stop" said over
//! iter must stop it. A stop word iter itself said is no foreign word, so still echo.
//!
//! The API these tests expect, in `src/echo.rs`:
//!
//! - `pub fn is_echo(heard: &str, spoken: &[String]) -> bool`
//! - `pub const ECHO_TAIL: Duration` (1 s): how long after iter stops talking speech is still
//!   taken for its echo (the room's reverb, `say` ending after the poll counted it).

use crate::echo::{ECHO_TAIL, is_echo};
use std::time::Duration;

/// A reply as the loop holds it: its sentences.
fn spoken(sentences: &[&str]) -> Vec<String> {
    sentences.iter().map(|s| s.to_string()).collect()
}

fn reply() -> Vec<String> {
    spoken(&[
        "You have two tasks waiting.",
        "The first one fixes the build, the second writes the docs.",
        "Which one should I start?",
    ])
}

#[test]
fn the_echo_tail_is_one_second() {
    assert_eq!(ECHO_TAIL, Duration::from_secs(1));
}

/// The sentence being spoken, heard back exactly, is echo.
#[test]
fn the_exact_sentence_is_echo() {
    assert!(is_echo("You have two tasks waiting.", &reply()));
    assert!(is_echo(
        "The first one fixes the build, the second writes the docs.",
        &reply()
    ));
}

/// whisper's text differs from `say`'s in case and punctuation, and a turn spans sentences:
/// still echo.
#[test]
fn whisper_variants_of_the_spoken_words_are_echo() {
    for heard in [
        "you have two tasks waiting",
        "YOU HAVE TWO TASKS WAITING!",
        "You have two tasks waiting... The first one fixes the build.",
        "the second writes the docs, which one should I start",
        "  Which one should I start?  ",
    ] {
        assert!(is_echo(heard, &reply()), "{heard:?} is echo of the reply");
    }
}

/// One word whisper got wrong in a long echo ("bild" for "build") is not enough to be the user.
#[test]
fn one_misheard_word_in_a_long_echo_is_still_echo() {
    assert!(is_echo(
        "The first one fixes the bild, the second writes the docs.",
        &reply()
    ));
}

/// "stop" alone, not a word iter says, is the user: one foreign word of one is not under half.
#[test]
fn stop_alone_is_not_echo() {
    assert!(!is_echo("stop", &reply()));
    assert!(!is_echo("Stop.", &reply()));
}

/// Two foreign words are the user even inside a long echo (they speak over iter, the mic hears
/// both).
#[test]
fn two_foreign_words_in_a_long_echo_are_not_echo() {
    assert!(!is_echo(
        "The first one fixes the build, wait no, the second writes the docs.",
        &reply()
    ));
}

/// Mostly foreign words are not echo, even with some of iter's words among them.
#[test]
fn other_words_are_not_echo() {
    assert!(!is_echo("Open the calendar instead.", &reply()));
    assert!(!is_echo("No, open the calendar.", &reply()));
}

/// Nothing heard (whisper's VAD found no words, or only punctuation) is echo: it is no reason to
/// interrupt.
#[test]
fn nothing_heard_is_echo() {
    assert!(is_echo("", &reply()));
    assert!(is_echo("   ", &reply()));
    assert!(is_echo("...", &reply()));
}

/// With nothing spoken every word is foreign.
#[test]
fn with_nothing_spoken_words_are_not_echo() {
    assert!(!is_echo("You have two tasks waiting.", &[]));
    assert!(is_echo("", &[]));
}

/// An announcement names a task as `<project>/<task>`; `say` reads its slash and hyphens as
/// breaks and whisper writes the words apart: still echo.
#[test]
fn an_announced_label_heard_as_separate_words_is_echo() {
    let announcement = spoken(&["iter/fix-the-build is waiting for you."]);
    assert!(is_echo(
        "Iter fix the build is waiting for you.",
        &announcement
    ));
}

/// Task 442, R3 (#418): "stop" merged by whisper into a long echo (one foreign word in nine) is
/// not echo, so it stops iter; so is each stop word. Fails today: one foreign word under half is
/// echo, and the stop is dropped.
#[test]
fn a_stop_word_in_a_long_echo_is_not_echo() {
    assert!(!is_echo(
        "The first one fixes the build, stop, the second writes the docs.",
        &reply()
    ));
    for word in ["stop", "Wait", "hold", "pause", "quiet", "enough", "iter"] {
        let heard = format!("The first one fixes the build, {word}. The second writes the docs.");
        assert!(!is_echo(&heard, &reply()), "{heard:?} is echo");
    }
}

/// A stop word iter says itself, heard back, is still echo: it is no foreign word.
#[test]
fn a_stop_word_iter_says_is_echo() {
    let announcement = spoken(&["Please wait, the build is still running."]);
    assert!(is_echo(
        "please wait the build is still running",
        &announcement
    ));
}

/// The reply of the live check (task 442) as the loop holds it.
fn browser_reply() -> Vec<String> {
    spoken(&[
        "Correct, I have no access to your browser.",
        "I cannot open web pages for you.",
        "I can look at your tasks and projects.",
        "Ask me about one of those.",
    ])
}

/// The reply of the recorded tests (`listen_tests::RECORDED_REPLY`).
fn recorded_reply() -> Vec<String> {
    spoken(&[
        "You have two tasks waiting.",
        "The first one fixes the build.",
        "The second one writes the docs.",
        "Which one should I start?",
    ])
}

/// Task 442, R3e: whisper's real readings of a "Stop." said over iter's reply, merged into the
/// echo as one foreign word: live (Daniel's "Stop." over the browser reply: "so", "still",
/// "Store"). Each is the user stopping iter, not echo. Fails today: one foreign word in a long
/// echo is echo. (The recorded "is" at the end of the window is echo by choice: see the pure echo
/// table.)
#[test]
fn whispers_misreads_of_a_stop_over_the_reply_are_not_echo() {
    for heard in [
        "Correct, so I have no",
        "still correct I have",
        "still correct I have no access to your",
        "- Store. - Correct. I have no access to your browser.",
    ] {
        assert!(!is_echo(heard, &browser_reply()), "{heard:?} is echo");
    }
}

/// Task 442, R3e, the other side: every window whisper wrote of the pure echo, live and
/// recorded (cut mid-reply, unfinished), stays echo, and so does one misheard word inside an
/// echo: widening the barge-in rule must not stop iter on its own voice. Passes today (guard).
/// A foreign word last in the window is echo whatever it is (check run 11, live: "I cannot open
/// webp-" stopped iter on its own voice): iter must never stop itself, a missed stop can be said
/// again; so the recorded stop read as "is" at the window's end is echo too.
#[test]
fn whispers_windows_of_the_pure_echo_stay_echo() {
    for heard in [
        "Correct, I have no access to your browser.",
        "Correct, I have no axe to your browser.",
        "I cannot open webp-",
        "Correct, I have no axe",
    ] {
        assert!(is_echo(heard, &browser_reply()), "{heard:?} is not echo");
    }
    for heard in [
        "You have two tasks waiting.",
        "have two tasks waiting. The first one fixes the build.",
        "The second one.",
        "The second one writes the docs. Which one should I--",
        "one writes the docs. Which one should I start?",
        "You have two tasks waiting. The first one is...",
    ] {
        assert!(is_echo(heard, &recorded_reply()), "{heard:?} is not echo");
    }
}
