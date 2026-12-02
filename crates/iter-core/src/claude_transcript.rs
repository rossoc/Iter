//! Where a claude's transcript stood when one of its hooks last ran, and whether the user has
//! interrupted it since (task 425). Esc on a streaming reply or on a permission dialog fires no
//! hook at all, but Claude Code writes, at once, a `user` entry whose text is
//! `[Request interrupted by user]` (`... for tool use` on a dialog). So every hook records the
//! transcript's path and length in the task folder ([`RECORD`]), and a transcript whose last
//! `user`/`assistant` entry beyond that length is such an entry means claude waits for the user.
//!
//! Below `agent` (the task folder) and `live` (the live version), which both read it.

use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The record's name in a task folder: the transcript's path on the first line, its length in
/// bytes when the last hook ran on the second.
pub const RECORD: &str = "transcript";

/// The start of the text of the entry Claude Code writes when the user interrupts it.
pub const INTERRUPT: &str = "[Request interrupted by user";

/// The most of a transcript read past the record: the last entries are the ones that count.
const TAIL: u64 = 64 * 1024;

/// A transcript and its length when a hook last ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub path: PathBuf,
    pub len: u64,
}

impl Mark {
    /// The transcript at `path` as it stands now (a missing file: length 0).
    pub fn now(path: &Path) -> Mark {
        Mark {
            path: path.to_path_buf(),
            len: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        }
    }

    /// The record's text.
    pub fn text(&self) -> String {
        format!("{}\n{}\n", self.path.display(), self.len)
    }

    /// The record at `file`; none when there is none or it is not in the format.
    pub fn read(file: &Path) -> Option<Mark> {
        Mark::parse(&std::fs::read_to_string(file).ok()?)
    }

    /// The record's text read back; none when it names no path.
    fn parse(raw: &str) -> Option<Mark> {
        let mut lines = raw.lines();
        let path = lines.next().filter(|p| !p.is_empty())?;
        let len = lines
            .next()
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0);
        Some(Mark {
            path: PathBuf::from(path),
            len,
        })
    }

    /// Whether the transcript's last `user` or `assistant` entry written after the mark is the
    /// interrupt entry. Entries of other types (the bookkeeping claude writes after an
    /// interrupt, a request's copy of the prompt) do not count. A missing transcript is no
    /// interrupt; one shorter than the mark (rewritten) is read from its start.
    pub fn interrupted(&self) -> bool {
        let Ok(mut file) = std::fs::File::open(&self.path) else {
            return false;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            return false;
        };
        let from = if len < self.len { 0 } else { self.len };
        if len == from {
            return false;
        }
        let start = from.max(len.saturating_sub(TAIL));
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(start)).is_err() || file.read_to_end(&mut bytes).is_err() {
            return false;
        }
        let text = String::from_utf8_lossy(&bytes);
        // a tail cut short starts in the middle of a line: that line is dropped
        let text = match start == from {
            true => &text[..],
            false => text.split_once('\n').map_or("", |(_, rest)| rest),
        };
        text.lines()
            .rev()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|entry| entry["type"] == "user" || entry["type"] == "assistant")
            .is_some_and(|entry| is_interrupt(&entry))
    }
}

/// Whether `entry` is the `user` entry Claude Code writes when the user interrupts it.
pub fn is_interrupt(entry: &Value) -> bool {
    if entry["type"] != "user" {
        return false;
    }
    let starts = |text: &Value| text.as_str().is_some_and(|t| t.starts_with(INTERRUPT));
    match &entry["message"]["content"] {
        Value::String(_) => starts(&entry["message"]["content"]),
        Value::Array(blocks) => blocks
            .iter()
            .any(|b| b["type"] == "text" && starts(&b["text"])),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_interrupt_entry_is_a_user_text_starting_with_the_words() {
        let interrupt = |kind: &str, text: &str| json!({"type": kind, "message": {"role": "user", "content": [{"type": "text", "text": text}]}});
        assert!(is_interrupt(&interrupt(
            "user",
            "[Request interrupted by user]"
        )));
        assert!(is_interrupt(&interrupt(
            "user",
            "[Request interrupted by user for tool use]"
        )));
        assert!(!is_interrupt(&interrupt(
            "api-request-blob",
            "[Request interrupted by user]"
        )));
        assert!(!is_interrupt(&interrupt("user", "Go on.")));
        assert!(is_interrupt(
            &json!({"type": "user", "message": {"content": "[Request interrupted by user]"}})
        ));
    }

    /// Task 430 R4: the read past the mark is at most 64 KiB (it was 1 MiB).
    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn the_window_is_at_most_64_kib() {
        assert!(TAIL <= 64 * 1024, "TAIL is {TAIL} bytes");
    }

    #[test]
    fn a_record_reads_back() {
        let mark = Mark {
            path: PathBuf::from("/a/b c.jsonl"),
            len: 42,
        };
        assert_eq!(Mark::parse(&mark.text()), Some(mark));
        assert_eq!(Mark::parse(""), None);
    }
}
