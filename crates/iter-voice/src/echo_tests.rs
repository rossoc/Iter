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
//!
//! Each case is a row `(heard, reply)`: `reply` is what iter says, cut into sentences as the loop
//! holds it ([`sentences`]); "" is nothing spoken.

use crate::echo::{ECHO_TAIL, is_echo};
use crate::mouth::sentences;
use std::time::Duration;

/// A reply of three sentences, one of them long.
const REPLY: &str = "You have two tasks waiting. The first one fixes the build, the second writes \
     the docs. Which one should I start?";

/// The reply of the recorded tests (`listen_tests`, through `say` and whisper).
pub(crate) const RECORDED_REPLY: &str = "You have two tasks waiting. The first one fixes the \
     build. The second one writes the docs. Which one should I start?";

/// The reply of the user's screenshot and of the live check (task 442), four sentences: about
/// 8 s of the fake mouth.
pub(crate) const BROWSER_REPLY: &str = "Correct, I have no access to your browser. I cannot open \
     web pages for you. I can look at your tasks and projects. Ask me about one of those.";

#[test]
fn the_echo_tail_is_one_second() {
    assert_eq!(ECHO_TAIL, Duration::from_secs(1));
}

/// Heard words that are only the echo of the reply.
#[test]
fn echo_of_what_iter_says_is_echo() {
    for (heard, reply) in [
        // the sentence being spoken, heard back exactly
        ("You have two tasks waiting.", REPLY),
        (
            "The first one fixes the build, the second writes the docs.",
            REPLY,
        ),
        // whisper's text differs from `say`'s in case and punctuation, and a turn spans sentences
        ("you have two tasks waiting", REPLY),
        ("YOU HAVE TWO TASKS WAITING!", REPLY),
        (
            "You have two tasks waiting... The first one fixes the build.",
            REPLY,
        ),
        (
            "the second writes the docs, which one should I start",
            REPLY,
        ),
        ("  Which one should I start?  ", REPLY),
        // one word whisper got wrong in a long echo ("bild" for "build") is not the user
        (
            "The first one fixes the bild, the second writes the docs.",
            REPLY,
        ),
        // nothing heard (whisper's VAD found no words, or only punctuation): no reason to
        // interrupt, with or without anything spoken
        ("", REPLY),
        ("   ", REPLY),
        ("...", REPLY),
        ("", ""),
        // an announcement names a task as `<project>/<task>`; `say` reads its slash and hyphens
        // as breaks and whisper writes the words apart
        (
            "Iter fix the build is waiting for you.",
            "iter/fix-the-build is waiting for you.",
        ),
        // a stop word iter says itself, heard back, is no foreign word
        (
            "please wait the build is still running",
            "Please wait, the build is still running.",
        ),
        // Task 442, R3e, the other side: every window whisper wrote of the pure echo, live and
        // recorded (cut mid-reply, unfinished), stays echo, and so does one misheard word inside
        // an echo: widening the barge-in rule must not stop iter on its own voice. A foreign word
        // last in the window is echo whatever it is (check run 11, live: "I cannot open webp-"
        // stopped iter on its own voice): iter must never stop itself, a missed stop can be said
        // again; so the recorded stop read as "is" at the window's end is echo too.
        ("Correct, I have no access to your browser.", BROWSER_REPLY),
        ("Correct, I have no axe to your browser.", BROWSER_REPLY),
        ("I cannot open webp-", BROWSER_REPLY),
        ("Correct, I have no axe", BROWSER_REPLY),
        ("You have two tasks waiting.", RECORDED_REPLY),
        (
            "have two tasks waiting. The first one fixes the build.",
            RECORDED_REPLY,
        ),
        ("The second one.", RECORDED_REPLY),
        (
            "The second one writes the docs. Which one should I--",
            RECORDED_REPLY,
        ),
        (
            "one writes the docs. Which one should I start?",
            RECORDED_REPLY,
        ),
        (
            "You have two tasks waiting. The first one is...",
            RECORDED_REPLY,
        ),
    ] {
        assert!(
            is_echo(heard, &sentences(reply)),
            "{heard:?} is not echo of {reply:?}"
        );
    }
}

/// Heard words that are the user, said over iter or alone.
#[test]
fn the_users_words_are_not_echo() {
    for (heard, reply) in [
        // "stop" alone, not a word iter says: one foreign word of one is not under half
        ("stop", REPLY),
        ("Stop.", REPLY),
        // two foreign words even inside a long echo (they speak over iter, the mic hears both)
        (
            "The first one fixes the build, wait no, the second writes the docs.",
            REPLY,
        ),
        // mostly foreign words, even with some of iter's words among them
        ("Open the calendar instead.", REPLY),
        ("No, open the calendar.", REPLY),
        // with nothing spoken every word is foreign
        ("You have two tasks waiting.", ""),
        // Task 442, R3 (#418): "stop" merged by whisper into a long echo (one foreign word in
        // nine) stops iter; so does each stop word
        (
            "The first one fixes the build, stop, the second writes the docs.",
            REPLY,
        ),
        (
            "The first one fixes the build, stop. The second writes the docs.",
            REPLY,
        ),
        (
            "The first one fixes the build, Wait. The second writes the docs.",
            REPLY,
        ),
        (
            "The first one fixes the build, hold. The second writes the docs.",
            REPLY,
        ),
        (
            "The first one fixes the build, pause. The second writes the docs.",
            REPLY,
        ),
        (
            "The first one fixes the build, quiet. The second writes the docs.",
            REPLY,
        ),
        (
            "The first one fixes the build, enough. The second writes the docs.",
            REPLY,
        ),
        (
            "The first one fixes the build, iter. The second writes the docs.",
            REPLY,
        ),
        // Task 442, R3e: whisper's real readings of a "Stop." said over iter's reply, merged into
        // the echo as one foreign word: live (Daniel's "Stop." over the browser reply: "so",
        // "still", "Store"). Each is the user stopping iter. (The recorded "is" at the end of the
        // window is echo by choice: see the echo table.)
        ("Correct, so I have no", BROWSER_REPLY),
        ("still correct I have", BROWSER_REPLY),
        ("still correct I have no access to your", BROWSER_REPLY),
        (
            "- Store. - Correct. I have no access to your browser.",
            BROWSER_REPLY,
        ),
    ] {
        assert!(
            !is_echo(heard, &sentences(reply)),
            "{heard:?} is echo of {reply:?}"
        );
    }
}
