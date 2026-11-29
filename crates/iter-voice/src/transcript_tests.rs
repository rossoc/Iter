//! V1/V2 of task 344: a conversation's transcript is `<transcripts dir>/YYYY-MM-DD/HHMM.md`
//! (the day and minute of its first turn), one timestamped line per turn of the user's.

use crate::transcript::{Transcript, line, path_for};
use chrono::{NaiveDate, NaiveDateTime};
use std::path::{Path, PathBuf};

fn at(h: u32, m: u32, s: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 29)
        .unwrap()
        .and_hms_opt(h, m, s)
        .unwrap()
}

/// A fresh folder under the system's temp dir, gone before the test starts.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-voice-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_file_is_named_by_the_day_and_minute_the_conversation_began() {
    assert_eq!(
        path_for(Path::new("/t"), at(14, 5, 59)),
        PathBuf::from("/t/2026-11-29/1405.md")
    );
    assert_eq!(
        path_for(Path::new("/t"), at(9, 0, 0)),
        PathBuf::from("/t/2026-11-29/0900.md"),
        "the hour has two digits, so the files sort"
    );
}

/// A turn is one line: `- HH:MM:SS text`, the text trimmed and on one line (whisper may give
/// a leading space or a line break).
#[test]
fn a_turn_is_one_timestamped_line() {
    assert_eq!(line(at(14, 5, 12), "Hello there."), "- 14:05:12 Hello there.\n");
    assert_eq!(
        line(at(14, 5, 12), "  Make a task\nfor the  web.\n"),
        "- 14:05:12 Make a task for the web.\n"
    );
}

/// Nothing is written before the first turn (a conversation with no words leaves no file);
/// the first turn makes the day's folder and the file, under a heading with the day and time.
#[test]
fn the_file_is_made_at_the_first_turn_with_a_heading() {
    let dir = scratch("transcript-first");
    let mut t = Transcript::new(&dir, at(14, 5, 12));
    assert_eq!(t.path(), dir.join("2026-11-29/1405.md"));
    assert_eq!(t.turns(), 0);
    assert!(!t.path().exists(), "no file before a turn");
    t.append(at(14, 5, 12), "Hello there.").unwrap();
    t.append(at(14, 5, 30), "Make a task.").unwrap();
    assert_eq!(t.turns(), 2);
    let text = std::fs::read_to_string(t.path()).unwrap();
    assert_eq!(
        text,
        "# 2026-11-29 14:05\n\n- 14:05:12 Hello there.\n- 14:05:30 Make a task.\n"
    );
}

/// Whisper gives an empty string for a turn it heard nothing in: no line, no file, no turn.
#[test]
fn an_empty_turn_is_not_written() {
    let dir = scratch("transcript-empty");
    let mut t = Transcript::new(&dir, at(10, 0, 0));
    t.append(at(10, 0, 1), "   ").unwrap();
    t.append(at(10, 0, 2), "").unwrap();
    assert_eq!(t.turns(), 0);
    assert!(!t.path().exists());
}

/// A file that is already there (two conversations in the same minute) is appended to, never
/// overwritten: the user's words are not lost.
#[test]
fn an_existing_file_is_appended_to_not_overwritten() {
    let dir = scratch("transcript-append");
    let mut first = Transcript::new(&dir, at(11, 30, 0));
    first.append(at(11, 30, 5), "First words.").unwrap();
    let mut second = Transcript::new(&dir, at(11, 30, 40));
    assert_eq!(first.path(), second.path());
    second.append(at(11, 30, 41), "Second words.").unwrap();
    let text = std::fs::read_to_string(second.path()).unwrap();
    assert!(text.contains("- 11:30:05 First words.\n"), "{text}");
    assert!(text.ends_with("- 11:30:41 Second words.\n"), "{text}");
    assert_eq!(text.matches("# 2026-11-29").count(), 1, "one heading: {text}");
}
