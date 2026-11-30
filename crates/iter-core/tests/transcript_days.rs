//! Task 358, s1: the chat page reads the transcripts one day at a time. `days(dir)` lists the
//! days that have transcripts, newest first, each with its count of conversations (the sidebar);
//! `day(dir, date)` reads one day's conversations oldest first (the main pane, sessions stacked).
//!
//! An integration test, so it fails to compile alone while the functions are missing and leaves
//! the crate's own unit tests and `tests/voice.rs` running.

use chrono::{Duration as Span, NaiveDate, NaiveDateTime, NaiveTime};
use iter_core::voice::transcript::{Conversation, Said, Transcript, Who, day, days};
use std::path::{Path, PathBuf};

fn date(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
}

fn at(d: u32, h: u32, m: u32) -> NaiveDateTime {
    date(d).and_hms_opt(h, m, 0).unwrap()
}

fn time(h: u32, m: u32, s: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, s).unwrap()
}

/// A fresh folder under the system's temp dir, gone before the test starts.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-core-days-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Writes a conversation that began at `start` with one line of each side.
fn conversation(dir: &Path, start: NaiveDateTime, words: &str) -> PathBuf {
    let mut t = Transcript::new(dir, start);
    t.append(start, words).unwrap();
    t.reply(start + Span::seconds(3), &format!("reply to {words}"))
        .unwrap();
    t.path().to_path_buf()
}

fn ids(conversations: &[Conversation]) -> Vec<String> {
    conversations.iter().map(|c| c.id.clone()).collect()
}

/// Leaves in `dir` what is not a transcript: the pid file, the log, the inbox, a stray file, a
/// folder that is not a day, a day folder with no transcript in it, a file in a day that is not
/// a transcript.
fn clutter(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("listen.pid"), "1").unwrap();
    std::fs::write(dir.join("listen.log"), "loading whisper...").unwrap();
    std::fs::create_dir_all(dir.join("inbox")).unwrap();
    std::fs::write(dir.join("inbox/1.txt"), "typed").unwrap();
    std::fs::write(dir.join("notes.txt"), "not a transcript").unwrap();
    std::fs::create_dir_all(dir.join("misc")).unwrap();
    std::fs::write(dir.join("misc/0900.md"), "# not a day folder\n").unwrap();
    std::fs::create_dir_all(dir.join("2026-11-20")).unwrap();
    std::fs::write(dir.join("2026-11-20/readme.txt"), "no transcript").unwrap();
}

// ---- days ---------------------------------------------------------------------------------------

/// The sidebar: one entry per day that has transcripts, newest first, each with how many
/// conversations it holds (a `-2` file of the same minute counts as its own). What is not a
/// transcript is not counted, and a day folder without one is no day.
#[test]
fn the_days_are_newest_first_with_their_counts() {
    let dir = scratch("days");
    conversation(&dir, at(27, 8, 0), "a");
    conversation(&dir, at(29, 11, 30), "b");
    conversation(&dir, at(29, 11, 30), "c"); // 1130-2.md
    conversation(&dir, at(29, 14, 5), "d");
    conversation(&dir, at(28, 17, 45), "e");
    conversation(&dir, at(28, 9, 0), "f");
    clutter(&dir);

    assert_eq!(
        days(&dir).unwrap(),
        [(date(29), 3), (date(28), 2), (date(27), 1)]
    );
}

/// No transcripts folder yet (nobody spoke): no days, not an error.
#[test]
fn a_missing_folder_has_no_days() {
    let dir = scratch("days-none");
    assert!(days(&dir).unwrap().is_empty());
}

/// A folder with only clutter has no days either.
#[test]
fn a_folder_without_transcripts_has_no_days() {
    let dir = scratch("days-clutter");
    clutter(&dir);
    assert!(days(&dir).unwrap().is_empty());
}

// ---- day ----------------------------------------------------------------------------------------

/// The main pane: the day's conversations oldest first (the reverse of the history), the plain
/// file of a minute before its `-2`, each with both sides; other days are left out.
#[test]
fn a_day_is_its_conversations_oldest_first() {
    let dir = scratch("day");
    conversation(&dir, at(29, 14, 5), "late");
    conversation(&dir, at(29, 11, 30), "first of the minute");
    conversation(&dir, at(29, 11, 30), "second of the minute"); // 1130-2.md
    conversation(&dir, at(29, 9, 5), "early");
    conversation(&dir, at(28, 17, 45), "yesterday");
    conversation(&dir, at(30, 8, 0), "tomorrow");
    clutter(&dir);

    let found = day(&dir, date(29)).unwrap();
    assert_eq!(
        ids(&found),
        [
            "2026-11-29/0905",
            "2026-11-29/1130",
            "2026-11-29/1130-2",
            "2026-11-29/1405"
        ]
    );
    assert_eq!(found[0].started, at(29, 9, 5));
    assert_eq!(found[0].path, dir.join("2026-11-29/0905.md"));
    assert_eq!(
        found[0].lines,
        [
            Said {
                at: time(9, 5, 0),
                who: Who::User,
                text: "early".into()
            },
            Said {
                at: time(9, 5, 3),
                who: Who::Iter,
                text: "reply to early".into()
            },
        ]
    );
    assert_eq!(found[2].lines[0].text, "second of the minute");
}

/// The session written under a conversation's heading comes along.
#[test]
fn a_days_conversation_keeps_its_session() {
    let dir = scratch("day-session");
    let mut t = Transcript::new(&dir, at(29, 10, 0));
    t.set_session("s-1").unwrap();
    t.append(at(29, 10, 0), "hello").unwrap();
    let found = day(&dir, date(29)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].session.as_deref(), Some("s-1"));
}

/// A day nobody spoke on (no folder), a day folder with only clutter and a missing transcripts
/// folder all read as no conversations, not an error: the web decides what to answer.
#[test]
fn a_day_without_transcripts_is_empty() {
    let dir = scratch("day-none");
    assert!(day(&dir, date(29)).unwrap().is_empty(), "missing folder");
    conversation(&dir, at(28, 9, 0), "other day");
    clutter(&dir);
    assert!(
        day(&dir, date(29)).unwrap().is_empty(),
        "no folder for the day"
    );
    assert!(day(&dir, date(20)).unwrap().is_empty(), "a day of clutter");
}
