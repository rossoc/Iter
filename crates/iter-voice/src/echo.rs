//! Task 402: on loudspeakers the ears hear iter's own `say`. No echo cancellation (macOS
//! voice-processing I/O only cancels what plays through its own unit, and `say` is another
//! process): `say` is clean speech that whisper writes back nearly word for word, so words heard
//! while iter talks are told apart from the user by comparing them with what iter said.

use std::collections::HashSet;
use std::time::Duration;

/// How long after iter stops talking speech is still taken for its echo: the room's reverb, and
/// `say` ending a little after the mouth counted its sentence done.
pub const ECHO_TAIL: Duration = Duration::from_secs(1);

/// The tail after the user stopped iter (task 442): `say` is killed at once, so only the room's
/// reverb is left, and the user's next words must not be cut out with it.
pub const BARGE_TAIL: Duration = Duration::from_millis(300);

/// `text` lowercased and cut into words, any punctuation a break (`app/fix-it` is "app fix it",
/// as whisper writes what `say` read).
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// Words the user says to stop iter (task 442, #418): one of them heard over iter, and not said by
/// it, is never echo, however long the echo it is merged into.
const STOP_WORDS: [&str; 7] = ["stop", "wait", "hold", "pause", "quiet", "enough", "iter"];

/// Whether `heard` is only the echo of the `spoken` sentences: a heard word is foreign when no
/// spoken word equals it, and the words are echo when fewer than 2 are foreign, the foreign ones
/// are under half of them (one misheard word in a long echo is still echo; "stop" alone is not),
/// none is a stop word, and the one foreign word, if any, takes the place of a spoken word rather
/// than coming between them ([`inserted`]). Nothing heard is echo: it is no reason to interrupt.
pub fn is_echo(heard: &str, spoken: &[String]) -> bool {
    let heard = words(heard);
    if heard.is_empty() {
        return true;
    }
    let spoken: Vec<String> = spoken.iter().flat_map(|s| words(s)).collect();
    let known: HashSet<&str> = spoken.iter().map(String::as_str).collect();
    let foreign: Vec<usize> = (0..heard.len())
        .filter(|&i| !known.contains(heard[i].as_str()))
        .collect();
    foreign.len() < 2
        && foreign.len() * 2 < heard.len()
        && !foreign
            .iter()
            .any(|&i| STOP_WORDS.contains(&heard[i].as_str()) || inserted(&heard, i, &spoken))
}

/// Task 442, R3e: whether the one foreign word `heard[i]` (the words around it are all iter's)
/// came between iter's words rather than in place of one. whisper reads a "stop" said over iter
/// as a short word of its own, put between two words iter said one after the other ("Correct, so
/// I have"), before the first word of the talk ("still correct I have") or after the last word
/// of its window ("The first one is..."). A mishearing of iter's own voice takes a word's place
/// instead ("no axe to your" for "no access to your"), and so does a word cut at the end of
/// whisper's window, part of the spoken word that follows ("fix" of "fixes"). A foreign word
/// first in the window after the talk's start may be the end of a cut word, and one whose
/// neighbours are not iter's words in a row or one apart (whisper dropped words around it): both
/// are taken for echo, so iter goes on.
fn inserted(heard: &[String], i: usize, spoken: &[String]) -> bool {
    let word = heard[i].as_str();
    let at =
        |w: &String| -> Vec<usize> { (0..spoken.len()).filter(|&j| spoken[j] == *w).collect() };
    match (i.checked_sub(1).map(|p| &heard[p]), heard.get(i + 1)) {
        (Some(before), Some(after)) => at(before)
            .into_iter()
            .any(|j| spoken.get(j + 1) == Some(after)),
        (None, Some(after)) => at(after).contains(&0),
        (Some(before), None) => !at(before)
            .into_iter()
            .any(|j| spoken.get(j + 1).is_some_and(|next| next.contains(word))),
        (None, None) => true,
    }
}
