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
    assert_eq!(
        line(at(14, 5, 12), "Hello there."),
        "- 14:05:12 Hello there.\n"
    );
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

/// Round 3, finding 1: each conversation has a file of its own. A second conversation that
/// begins in the same minute as one whose file is there gets `HHMM-2.md` (then `-3`), with its
/// own heading, and the first file is left exactly as it was. `path_for` stays the pure name.
#[test]
fn a_second_conversation_in_the_same_minute_gets_a_file_of_its_own() {
    let dir = scratch("transcript-same-minute");
    let mut first = Transcript::new(&dir, at(11, 30, 0));
    first.append(at(11, 30, 5), "First words.").unwrap();
    let before = std::fs::read_to_string(first.path()).unwrap();

    let mut second = Transcript::new(&dir, at(11, 30, 40));
    assert_eq!(second.path(), dir.join("2026-11-29/1130-2.md"));
    second.append(at(11, 30, 41), "Second words.").unwrap();
    assert_eq!(
        std::fs::read_to_string(first.path()).unwrap(),
        before,
        "the first conversation's file was touched"
    );
    assert_eq!(
        std::fs::read_to_string(second.path()).unwrap(),
        "# 2026-11-29 11:30\n\n- 11:30:41 Second words.\n"
    );

    let third = Transcript::new(&dir, at(11, 30, 59));
    assert_eq!(third.path(), dir.join("2026-11-29/1130-3.md"));
    assert_eq!(
        path_for(&dir, at(11, 30, 59)),
        dir.join("2026-11-29/1130.md"),
        "path_for is the plain name, whatever is on disk"
    );
}

/// The free name is chosen when the conversation starts: a transcript whose file is not there
/// yet keeps the plain name (a conversation that wrote nothing took no name).
#[test]
fn a_minute_whose_file_is_not_there_keeps_the_plain_name() {
    let dir = scratch("transcript-free");
    let _silent = Transcript::new(&dir, at(8, 15, 0));
    let next = Transcript::new(&dir, at(8, 15, 30));
    assert_eq!(next.path(), dir.join("2026-11-29/0815.md"));
}
