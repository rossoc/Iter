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
/// are under half of them (one misheard word in a long echo is still echo; "stop" alone is not)
/// and none is a stop word. Nothing heard is echo: it is no reason to interrupt.
pub fn is_echo(heard: &str, spoken: &[String]) -> bool {
    let heard = words(heard);
    if heard.is_empty() {
        return true;
    }
    let spoken: HashSet<String> = spoken.iter().flat_map(|s| words(s)).collect();
    let foreign: Vec<&String> = heard.iter().filter(|w| !spoken.contains(*w)).collect();
    foreign.len() < 2
        && foreign.len() * 2 < heard.len()
        && !foreign.iter().any(|w| STOP_WORDS.contains(&w.as_str()))
}
