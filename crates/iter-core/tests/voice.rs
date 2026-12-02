//! Task 347, s1: what `iter listen` and the web's voice panel share, whisper-free, in
//! `iter_core::voice`. R4: a transcript holds both sides (`- HH:MM:SS **iter:** text` for a
//! reply) and the session id (`<!-- session: <id> -->` under the heading); old files (the user's
//! lines only) still read. R5: the history is read newest first, a page at a time. R6: the brain
//! moved here with its arguments unchanged, and the voice-instruction lookup with it. R7, R8, R9:
//! the pid file of a running listen, the inbox a typed turn waits in, and a turn asked with no
//! listen running.
//!
//! An integration test, so it fails to compile alone (the module is missing) and leaves the
//! crate's own unit tests running. No test runs the real `claude`: a shell script stands in.

use chrono::{Duration as Span, NaiveDate, NaiveDateTime, NaiveTime};
use iter_core::voice::brain::{ALLOWED, DENIED, Session, args};
use iter_core::voice::transcript::{
    Conversation, Said, Transcript, Who, history, latest, line, newer, parse, path_for, reply_line,
};
use iter_core::voice::{CLOSE_AFTER, ask::Ask, inbox, listen_state};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn at(h: u32, m: u32, s: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 29)
        .unwrap()
        .and_hms_opt(h, m, s)
        .unwrap()
}

fn time(h: u32, m: u32, s: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, s).unwrap()
}

/// A fresh folder under the system's temp dir, gone before the test starts.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-core-voice-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn user(at: NaiveTime, text: &str) -> Said {
    Said {
        at,
        who: Who::User,
        text: text.into(),
    }
}

fn iter(at: NaiveTime, text: &str) -> Said {
    Said {
        at,
        who: Who::Iter,
        text: text.into(),
    }
}

// ---- moved from iter-voice: the file and the user's line (V1/V2 of task 344) -------------------

#[test]
fn the_file_is_named_by_the_day_and_minute_the_conversation_began() {
    assert_eq!(
        path_for(Path::new("/t"), at(14, 5, 59)),
        PathBuf::from("/t/2026-11-29/1405.md")
    );
    assert_eq!(
        path_for(Path::new("/t"), at(9, 0, 0)),
        PathBuf::from("/t/2026-11-29/0900.md")
    );
}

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

#[test]
fn the_file_is_made_at_the_first_turn_with_a_heading() {
    let dir = scratch("first");
    let mut t = Transcript::new(&dir, at(14, 5, 12));
    assert_eq!(t.path(), dir.join("2026-11-29/1405.md"));
    assert!(!t.path().exists(), "no file before a turn");
    t.append(at(14, 5, 12), "Hello there.").unwrap();
    t.append(at(14, 5, 30), "Make a task.").unwrap();
    assert_eq!(t.turns(), 2);
    assert_eq!(
        read(t.path()),
        "# 2026-11-29 14:05\n\n- 14:05:12 Hello there.\n- 14:05:30 Make a task.\n"
    );
}

#[test]
fn an_empty_turn_is_not_written() {
    let dir = scratch("empty");
    let mut t = Transcript::new(&dir, at(10, 0, 0));
    t.append(at(10, 0, 1), "   ").unwrap();
    t.reply(at(10, 0, 2), "  ").unwrap();
    assert_eq!(t.turns(), 0);
    assert!(!t.path().exists());
}

#[test]
fn a_second_conversation_in_the_same_minute_gets_a_file_of_its_own() {
    let dir = scratch("same-minute");
    let mut first = Transcript::new(&dir, at(11, 30, 0));
    first.append(at(11, 30, 5), "First words.").unwrap();
    let mut second = Transcript::new(&dir, at(11, 30, 40));
    assert_eq!(second.path(), dir.join("2026-11-29/1130-2.md"));
    second.append(at(11, 30, 41), "Second words.").unwrap();
    let third = Transcript::new(&dir, at(11, 30, 59));
    assert_eq!(third.path(), dir.join("2026-11-29/1130-3.md"));
}

// ---- R4: replies and the session ---------------------------------------------------------------

/// A reply is one line too, the user's line with `**iter:**` before the words.
#[test]
fn a_reply_is_one_timestamped_line_marked_iter() {
    assert_eq!(
        reply_line(at(14, 5, 15), "You have\nthree  tasks."),
        "- 14:05:15 **iter:** You have three tasks.\n"
    );
}

/// R4: the agent's replies go in the file between the user's lines, in the order they came,
/// and do not count as the user's turns (a conversation with only replies is not one).
#[test]
fn replies_are_written_between_the_users_lines() {
    let dir = scratch("replies");
    let mut t = Transcript::new(&dir, at(14, 5, 12));
    t.append(at(14, 5, 12), "What are my tasks?").unwrap();
    t.reply(at(14, 5, 15), "You have three tasks.").unwrap();
    t.append(at(14, 5, 30), "Start the first one.").unwrap();
    t.reply(at(14, 5, 33), "Started.").unwrap();
    assert_eq!(t.turns(), 2, "only the user's lines are turns");
    assert_eq!(
        read(t.path()),
        "# 2026-11-29 14:05\n\n\
         - 14:05:12 What are my tasks?\n\
         - 14:05:15 **iter:** You have three tasks.\n\
         - 14:05:30 Start the first one.\n\
         - 14:05:33 **iter:** Started.\n"
    );
}

/// R4: the session id is a comment under the heading, whether it is known before the first line
/// (the web's turn names it first) or only after lines were written (`iter listen` learns it from
/// the brain): it is put under the heading, never at the end, and only once.
#[test]
fn the_session_goes_under_the_heading_once() {
    let dir = scratch("session");
    let wanted = "# 2026-11-29 14:05\n\n<!-- session: abc-123 -->\n\n\
                  - 14:05:12 Hello.\n\
                  - 14:05:15 **iter:** Hi.\n";

    let mut late = Transcript::new(&dir, at(14, 5, 12));
    late.append(at(14, 5, 12), "Hello.").unwrap();
    late.set_session("abc-123").unwrap();
    late.reply(at(14, 5, 15), "Hi.").unwrap();
    late.set_session("abc-123").unwrap();
    assert_eq!(read(late.path()), wanted, "set after the first line");

    let mut early = Transcript::new(&dir, at(14, 5, 40));
    early.set_session("abc-123").unwrap();
    assert!(!early.path().exists(), "a session alone makes no file");
    early.append(at(14, 5, 12), "Hello.").unwrap();
    early.reply(at(14, 5, 15), "Hi.").unwrap();
    assert_eq!(read(early.path()), wanted, "set before the first line");
}

/// R4: a file reads back as its start, its session and its lines, each with who said it.
#[test]
fn a_transcript_reads_back_both_sides_and_the_session() {
    let parsed = parse(
        "# 2026-11-29 14:05\n\n<!-- session: abc-123 -->\n\n\
         - 14:05:12 What are my tasks?\n\
         - 14:05:15 **iter:** You have three tasks.\n",
    );
    assert_eq!(parsed.started, Some(at(14, 5, 0)));
    assert_eq!(parsed.session.as_deref(), Some("abc-123"));
    assert_eq!(
        parsed.lines,
        [
            user(time(14, 5, 12), "What are my tasks?"),
            iter(time(14, 5, 15), "You have three tasks."),
        ]
    );
}

/// R4: a transcript `iter listen` wrote before replies existed (task 344: the user's lines only,
/// no session) still reads, every line the user's; a line that is not a turn is skipped.
#[test]
fn an_old_transcript_reads_as_the_users_lines() {
    let parsed = parse(
        "# 2026-11-28 09:00\n\n- 09:00:04 Morning words.\n- 09:01:10 More words.\nstray text\n",
    );
    assert_eq!(
        parsed.started,
        NaiveDate::from_ymd_opt(2026, 11, 28)
            .unwrap()
            .and_hms_opt(9, 0, 0)
    );
    assert_eq!(parsed.session, None);
    assert_eq!(
        parsed.lines,
        [
            user(time(9, 0, 4), "Morning words."),
            user(time(9, 1, 10), "More words."),
        ]
    );
}

// ---- R5: the history ---------------------------------------------------------------------------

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

/// Task 351, R7: the /voice page's Newer link: `newer` gives the cursor of the page just newer
/// than the one `history` gives for a cursor, `None` when that page is the newest one.
#[test]
fn newer_steps_back_one_page() {
    let dir = scratch("newer");
    for h in 1..=7 {
        let start = NaiveDate::from_ymd_opt(2026, 11, 2)
            .unwrap()
            .and_hms_opt(h, 0, 0)
            .unwrap();
        conversation(&dir, start, &format!("w{h}"));
    }
    // pages of 2, newest first: [7 6] [5 4] [3 2] [1]
    let mut cursors = vec![None];
    let mut page = history(&dir, None, 2).unwrap();
    while let Some(c) = page.before.clone() {
        cursors.push(Some(c.clone()));
        page = history(&dir, Some(&c), 2).unwrap();
    }
    assert_eq!(cursors.len(), 4, "{cursors:?}");
    for i in 1..cursors.len() {
        let at = cursors[i].as_deref().unwrap();
        assert_eq!(
            newer(&dir, at, 2).unwrap(),
            cursors[i - 1],
            "the page before {at}"
        );
    }
    assert_eq!(newer(&dir, "not a cursor", 2).unwrap(), None);
}

/// R5: the conversations newest first, across days, a later file of the same minute (`-2`) before
/// the plain one; `before` is the cursor of the next, older page, `None` on the last one. Each
/// conversation carries both sides. What is not a transcript (the pid file, the log, the inbox,
/// a stray file, a folder that is not a day) is no conversation.
#[test]
fn the_history_is_newest_first_a_page_at_a_time() {
    let dir = scratch("history");
    let day = |d: u32, h: u32, m: u32| {
        NaiveDate::from_ymd_opt(2026, 11, d)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    };
    conversation(&dir, day(28, 9, 0), "a");
    conversation(&dir, day(28, 17, 45), "b");
    conversation(&dir, day(29, 11, 30), "c");
    conversation(&dir, day(29, 11, 30), "d"); // 1130-2.md
    conversation(&dir, day(29, 14, 5), "e");
    std::fs::write(dir.join("listen.pid"), "1").unwrap();
    std::fs::write(dir.join("listen.log"), "loading whisper...").unwrap();
    std::fs::create_dir_all(dir.join("inbox")).unwrap();
    std::fs::write(dir.join("inbox/1.txt"), "typed").unwrap();
    std::fs::write(dir.join("notes.txt"), "not a transcript").unwrap();
    std::fs::create_dir_all(dir.join("misc")).unwrap();
    std::fs::write(dir.join("misc/0900.md"), "# not a day folder\n").unwrap();

    let first = history(&dir, None, 2).unwrap();
    assert_eq!(
        ids(&first.conversations),
        ["2026-11-29/1405", "2026-11-29/1130-2"]
    );
    assert_eq!(first.conversations[0].started, day(29, 14, 5));
    assert_eq!(
        first.conversations[0].lines,
        [
            user(time(14, 5, 0), "e"),
            iter(time(14, 5, 3), "reply to e")
        ]
    );
    assert_eq!(first.conversations[0].path, dir.join("2026-11-29/1405.md"));
    let cursor = first.before.expect("an older page");

    let second = history(&dir, Some(cursor.as_str()), 2).unwrap();
    assert_eq!(
        ids(&second.conversations),
        ["2026-11-29/1130", "2026-11-28/1745"]
    );
    let cursor = second.before.expect("an older page");

    let last = history(&dir, Some(cursor.as_str()), 2).unwrap();
    assert_eq!(ids(&last.conversations), ["2026-11-28/0900"]);
    assert_eq!(last.before, None, "nothing older");

    let all = history(&dir, None, 50).unwrap();
    assert_eq!(all.conversations.len(), 5);
    assert_eq!(all.before, None);
}

/// No transcripts folder yet (nobody spoke): an empty history, not an error.
#[test]
fn a_missing_folder_is_an_empty_history() {
    let dir = scratch("history-none");
    let page = history(&dir, None, 10).unwrap();
    assert!(page.conversations.is_empty());
    assert_eq!(page.before, None);
    assert!(latest(&dir).unwrap().is_none());
}

/// The latest conversation is the history's first one, with its session.
#[test]
fn the_latest_conversation_is_the_newest() {
    let dir = scratch("latest");
    conversation(&dir, at(9, 0, 0), "old");
    let mut t = Transcript::new(&dir, at(10, 0, 0));
    t.set_session("s-1").unwrap();
    t.append(at(10, 0, 1), "new").unwrap();
    let found = latest(&dir).unwrap().expect("a conversation");
    assert_eq!(found.id, "2026-11-29/1000");
    assert_eq!(found.session.as_deref(), Some("s-1"));
}

// ---- R6: the brain moved unchanged -------------------------------------------------------------

/// R6: the arguments of a turn, as iter-voice passed them before the move (task 344, s21 and
/// s35), to the letter: print mode, JSON, the model, the session flag, `dontAsk`, the four tools,
/// no settings, the allow list, the deny list.
#[test]
fn the_brains_arguments_are_unchanged_by_the_move() {
    let allowed = [
        "Bash(iter task list*)",
        "Bash(iter task info *)",
        "Bash(iter task plan * --show)",
        "Bash(iter project list*)",
        "Bash(iter task new * --name *)",
        "Bash(iter session new *)",
        "Bash(iter session last *)",
        "Bash(iter session say * -m *)",
        "Bash(iter session open *)",
        "Bash(iter task solve * --instruction plan --yes)",
        "Bash(iter note list*)",
        "Bash(iter note show*)",
        "Bash(iter note read *)",
        "Bash(iter note sketch list*)",
        "Bash(iter note sketch read *)",
        "Bash(iter note task list*)",
        "Bash(iter note task read *)",
        "Bash(iter note task new *)",
        "Bash(iter wiki find *)",
        "Bash(iter wiki show *)",
        "Read",
        "Grep",
        "Glob",
    ];
    let denied = [
        "Bash(iter task done*)",
        "Bash(iter task delete*)",
        "Bash(iter task edit*)",
        "Bash(iter task push*)",
        "Bash(iter task run-worker*)",
        "Bash(iter project delete*)",
        "Bash(iter project edit*)",
        "Bash(iter organization delete*)",
        "Bash(iter organization edit*)",
        "Bash(iter organization push*)",
        "Bash(iter organization key*)",
        "Bash(iter org delete*)",
        "Bash(iter org edit*)",
        "Bash(iter org push*)",
        "Bash(iter org key*)",
        "Bash(iter tag delete*)",
        "Bash(iter tag edit*)",
        "Bash(iter board delete*)",
        "Bash(iter board edit*)",
        "Bash(iter session stop*)",
        "Bash(iter wiki mv*)",
        "Bash(iter internal*)",
        "Bash(iter comment*)",
        "Bash(* --replace*)",
    ];
    assert_eq!(ALLOWED, allowed);
    assert_eq!(DENIED, denied);
    let tail = |flag: &str, id: &str| {
        let mut argv: Vec<String> = [
            "-p",
            "--output-format",
            "json",
            "--model",
            "haiku",
            flag,
            id,
            "--permission-mode",
            "dontAsk",
            "--tools",
            "Bash,Read,Grep,Glob",
            "--setting-sources",
            "",
            "--allowedTools",
        ]
        .map(String::from)
        .to_vec();
        argv.extend(allowed.map(String::from));
        argv.push("--disallowedTools".into());
        argv.extend(denied.map(String::from));
        argv
    };
    assert_eq!(
        args("haiku", Session::New("id-1")),
        tail("--session-id", "id-1")
    );
    assert_eq!(
        args("haiku", Session::Resume("id-1")),
        tail("--resume", "id-1")
    );
}

/// The silence that closes a conversation is shared: the web's turn resumes a conversation only
/// within it, as `iter listen` does.
#[test]
fn a_conversation_closes_after_ten_minutes() {
    assert_eq!(CLOSE_AFTER, Duration::from_secs(600));
}

// ---- R7: the pid file of a running listen ------------------------------------------------------

/// R7: `claim` writes `<transcripts>/listen.pid` with this process's id; while it is held a second
/// claim is refused (naming the pid) and `running` gives the pid; dropped, the file is gone.
#[test]
fn a_running_listen_holds_its_pid_file_and_a_second_is_refused() {
    let dir = scratch("pid");
    assert_eq!(listen_state::pid_file(&dir), dir.join("listen.pid"));
    assert_eq!(listen_state::log_file(&dir), dir.join("listen.log"));
    assert_eq!(listen_state::running(&dir), None);
    let held = listen_state::claim(&dir).expect("the first listen starts");
    let pid = std::process::id();
    assert_eq!(read(&dir.join("listen.pid")).trim(), pid.to_string());
    assert_eq!(listen_state::running(&dir), Some(pid));
    let refused = listen_state::claim(&dir).expect_err("a second listen is refused");
    assert!(refused.to_string().contains(&pid.to_string()), "{refused}");
    drop(held);
    assert!(
        !dir.join("listen.pid").exists(),
        "the pid file outlived the listen"
    );
    assert_eq!(listen_state::running(&dir), None);
}

/// A pid file left by a listen that died (its process is gone) or that holds no number is not
/// a running listen, and a new claim takes its place.
#[test]
fn a_stale_pid_file_is_no_running_listen() {
    let dir = scratch("pid-stale");
    std::fs::create_dir_all(&dir).unwrap();
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    std::fs::write(dir.join("listen.pid"), format!("{dead}\n")).unwrap();
    assert_eq!(listen_state::running(&dir), None, "a dead pid");
    std::fs::write(dir.join("listen.pid"), "not a pid").unwrap();
    assert_eq!(listen_state::running(&dir), None, "garbage");
    let held = listen_state::claim(&dir).expect("a stale file is taken over");
    assert_eq!(listen_state::running(&dir), Some(std::process::id()));
    drop(held);
}

/// Task 351, R8: while a listen runs, its activity is in `<transcripts>/listen.state`
/// (`listening`, `thinking` or `talking`), written with `write_activity` and read with
/// `activity`; dropping the claim removes the state file with the pid file. Fails today: there is
/// no state file.
#[test]
fn a_running_listen_tells_its_activity_in_its_state_file() {
    use listen_state::Activity;
    let dir = scratch("state");
    assert_eq!(listen_state::state_file(&dir), dir.join("listen.state"));
    let held = listen_state::claim(&dir).expect("the listen starts");
    assert_eq!(listen_state::activity(&dir), None, "nothing written yet");
    for (activity, word) in [
        (Activity::Thinking, "thinking"),
        (Activity::Talking, "talking"),
        (Activity::Listening, "listening"),
    ] {
        let _ = listen_state::write_activity(&dir, activity);
        assert_eq!(read(&dir.join("listen.state")).trim(), word);
        assert_eq!(listen_state::activity(&dir), Some(activity));
    }
    drop(held);
    assert!(
        !dir.join("listen.state").exists(),
        "the state file outlived the listen"
    );
    assert_eq!(listen_state::activity(&dir), None);
}

/// Task 351, R8: a state file is believed only while its listen runs: with no pid file, or one
/// whose process is gone, there is no activity; a state file that holds no known word is none.
/// Fails today: there is no state file.
#[test]
fn a_state_file_without_a_running_listen_is_no_activity() {
    let dir = scratch("state-stale");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.state"), "talking\n").unwrap();
    assert_eq!(listen_state::activity(&dir), None, "no pid file");
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    std::fs::write(dir.join("listen.pid"), format!("{dead}\n")).unwrap();
    assert_eq!(listen_state::activity(&dir), None, "a dead pid");
    let held = listen_state::claim(&dir).expect("a stale file is taken over");
    std::fs::write(dir.join("listen.state"), "singing\n").unwrap();
    assert_eq!(listen_state::activity(&dir), None, "an unknown word");
    std::fs::write(dir.join("listen.state"), "talking\n").unwrap();
    assert_eq!(
        listen_state::activity(&dir),
        Some(listen_state::Activity::Talking)
    );
    drop(held);
}

// ---- R8/R9: the inbox ---------------------------------------------------------------------------

/// R8: a typed turn waits as a file in `<transcripts>/inbox/`; `take` gives the waiting texts
/// oldest first and removes them, so each becomes one turn once. A dotted file (one still being
/// written) is left alone.
#[test]
fn the_inbox_gives_each_typed_turn_once_oldest_first() {
    let dir = scratch("inbox");
    assert_eq!(inbox::dir(&dir), dir.join("inbox"));
    assert!(inbox::take(&dir).is_empty(), "no folder, nothing waiting");
    let first = inbox::put(&dir, "first words").unwrap();
    inbox::put(&dir, "second words").unwrap();
    inbox::put(&dir, "third words").unwrap();
    assert!(first.starts_with(dir.join("inbox")), "{}", first.display());
    std::fs::write(dir.join("inbox/.partial"), "half written").unwrap();
    assert_eq!(
        inbox::take(&dir),
        ["first words", "second words", "third words"]
    );
    assert!(inbox::take(&dir).is_empty(), "taken once");
    assert!(
        dir.join("inbox/.partial").exists(),
        "a dotted file is not taken"
    );
}

// ---- R9: a turn asked with no listen running ----------------------------------------------------

/// A stand-in for `claude -p --output-format json`: logs its arguments (`ARGS: ...`) and standard
/// input to `log`, and answers `Noted.` in the session it was given (`--session-id` or `--resume`).
#[cfg(unix)]
fn fake_claude(dir: &Path, log: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).unwrap();
    let script = dir.join("claude");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             id=''\nprev=''\n\
             for a in \"$@\"; do\n\
               if [ \"$prev\" = --session-id ] || [ \"$prev\" = --resume ]; then id=\"$a\"; fi\n\
               prev=\"$a\"\n\
             done\n\
             echo \"ARGS: $*\" >> '{log}'\n\
             cat >> '{log}'\n\
             echo >> '{log}'\n\
             printf '{{\"type\":\"result\",\"is_error\":false,\"result\":\"Noted.\",\"session_id\":\"%s\"}}\\n' \"$id\"\n",
            log = log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// The argument lines of each call of the stand-in.
fn calls(log: &Path) -> Vec<String> {
    read(log)
        .split("ARGS: ")
        .skip(1)
        .map(String::from)
        .collect()
}

/// The value after `flag` on a call's argument line.
fn after(call: &str, flag: &str) -> Option<String> {
    let first = call.lines().next()?;
    let words: Vec<&str> = first.split(' ').collect();
    let i = words.iter().position(|w| *w == flag)?;
    words.get(i + 1).map(|w| w.to_string())
}

/// R9: with no listen running, a typed turn is one turn of the same voice agent: the first opens
/// a conversation (a new session given with `--session-id`, the instruction before the words) and
/// writes the user's line, the session and the reply; a turn within ten minutes of the last line
/// resumes that conversation and its session (no instruction again); a turn after that opens a
/// new conversation.
#[cfg(unix)]
#[test]
fn a_turn_without_listen_resumes_a_recent_conversation_or_starts_one() {
    let dir = scratch("ask");
    let transcripts = dir.join("transcripts");
    let log = dir.join("log.txt");
    let program = fake_claude(&dir.join("bin"), &log);
    let ask = Ask {
        transcripts: &transcripts,
        program: &program,
        model: "haiku",
        instruction: "VOICE-INSTRUCTION",
    };

    let first = ask.turn(at(14, 5, 0), "What are my tasks?").unwrap();
    assert_eq!(first, transcripts.join("2026-11-29/1405.md"));
    let call = &calls(&log)[0];
    let session = after(call, "--session-id").expect("a new session");
    assert!(after(call, "--resume").is_none(), "{call}");
    assert!(
        call.contains("VOICE-INSTRUCTION") && call.contains("What are my tasks?"),
        "{call}"
    );
    let parsed = parse(&read(&first));
    assert_eq!(parsed.session.as_deref(), Some(session.as_str()));
    assert_eq!(parsed.lines.len(), 2, "{parsed:?}");
    assert_eq!(parsed.lines[0], user(time(14, 5, 0), "What are my tasks?"));
    assert_eq!(parsed.lines[1].who, Who::Iter);
    assert_eq!(parsed.lines[1].text, "Noted.");
    assert!(
        parsed.lines[1].at >= time(14, 5, 0) && parsed.lines[1].at <= time(14, 5, 30),
        "the reply is stamped when it came, after the words: {:?}",
        parsed.lines[1].at
    );

    let again = ask.turn(at(14, 9, 0), "Start the first one.").unwrap();
    assert_eq!(again, first, "within ten minutes: the same conversation");
    let call = &calls(&log)[1];
    assert_eq!(
        after(call, "--resume").as_deref(),
        Some(session.as_str()),
        "{call}"
    );
    assert!(!call.contains("VOICE-INSTRUCTION"), "{call}");
    let parsed = parse(&read(&first));
    assert_eq!(parsed.lines.len(), 4, "{parsed:?}");
    assert_eq!(
        parsed.lines[2],
        user(time(14, 9, 0), "Start the first one.")
    );
    assert_eq!(parsed.lines[3].who, Who::Iter);

    let later = ask.turn(at(14, 30, 0), "Anything new?").unwrap();
    assert_eq!(later, transcripts.join("2026-11-29/1430.md"));
    let call = &calls(&log)[2];
    let fresh = after(call, "--session-id").expect("a new session after ten minutes");
    assert_ne!(fresh, session);
    assert!(call.contains("VOICE-INSTRUCTION"), "{call}");
}

/// A recent conversation without a session (`iter listen --no-agent`, or a transcript from before
/// sessions were written) has nothing to resume: the turn opens a new one.
#[cfg(unix)]
#[test]
fn a_recent_conversation_without_a_session_is_not_resumed() {
    let dir = scratch("ask-no-session");
    let transcripts = dir.join("transcripts");
    let log = dir.join("log.txt");
    let program = fake_claude(&dir.join("bin"), &log);
    let mut old = Transcript::new(&transcripts, at(14, 0, 0));
    old.append(at(14, 0, 0), "Just taking notes.").unwrap();
    let ask = Ask {
        transcripts: &transcripts,
        program: &program,
        model: "haiku",
        instruction: "VOICE-INSTRUCTION",
    };
    let path = ask.turn(at(14, 2, 0), "Hello.").unwrap();
    assert_ne!(path, old.path(), "the old file is not resumed");
    assert!(after(&calls(&log)[0], "--session-id").is_some());
    assert_eq!(
        read(old.path()),
        "# 2026-11-29 14:00\n\n- 14:00:00 Just taking notes.\n",
        "the old file is left as it was"
    );
}

/// A turn whose `claude` fails is an error, but the user's words are written all the same.
#[cfg(unix)]
#[test]
fn a_failed_turn_keeps_the_users_words() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("ask-fail");
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("claude");
    std::fs::write(
        &program,
        "#!/bin/sh\ncat > /dev/null\necho 'not logged in' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let transcripts = dir.join("transcripts");
    let ask = Ask {
        transcripts: &transcripts,
        program: &program,
        model: "haiku",
        instruction: "I",
    };
    assert!(ask.turn(at(9, 0, 0), "Remember the milk.").is_err());
    let text = read(&transcripts.join("2026-11-29/0900.md"));
    assert!(text.contains("- 09:00:00 Remember the milk."), "{text}");
    assert!(!text.contains("**iter:**"), "{text}");
}

/// The process group of `pid`, as `ps` gives it.
#[cfg(unix)]
fn pgid_of(pid: u32) -> u32 {
    let out = std::process::Command::new("ps")
        .args(["-o", "pgid=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or_else(|e| panic!("ps -o pgid= -p {pid}: {e}"))
}

/// Task 353, R1: a typed turn's `claude` leads a process group of its own, as the listen brain's
/// does, so the terminal's Ctrl-C to `iter serve`'s group does not reach it. Fails today: it
/// inherits the group of the process that asks.
#[cfg(unix)]
#[test]
fn a_turns_claude_leads_a_process_group_of_its_own() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("ask-pgid");
    std::fs::create_dir_all(&dir).unwrap();
    let ids = dir.join("ids.txt");
    let program = dir.join("claude");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\n\
             cat > /dev/null\n\
             echo \"$$ $(ps -o pgid= -p $$)\" > '{ids}'\n\
             printf '{{\"type\":\"result\",\"is_error\":false,\"result\":\"Noted.\",\"session_id\":\"s\"}}\\n'\n",
            ids = ids.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let transcripts = dir.join("transcripts");
    let ask = Ask {
        transcripts: &transcripts,
        program: &program,
        model: "haiku",
        instruction: "I",
    };
    ask.turn(at(9, 0, 0), "Hello.").unwrap();
    let text = read(&ids);
    let words: Vec<u32> = text
        .split_whitespace()
        .map(|w| w.parse().unwrap())
        .collect();
    let [pid, pgid] = words[..] else {
        panic!("pid and pgid: {text:?}")
    };
    let ours = pgid_of(std::process::id());
    assert_ne!(pgid, ours, "claude is in the asker's group: {text:?}");
    assert_eq!(pgid, pid, "claude leads its own group: {text:?}");
}

// ---- R6: the voice instruction ------------------------------------------------------------------

/// Set in the child of [`in_scratch_config`].
const CHILD: &str = "ITER_CORE_VOICE_TEST_CHILD";

/// Runs test `name` again in a child of this binary whose config folder is a scratch one, with
/// `voice` (if any) installed as `instructions/voice.md`; `true` in the parent (the caller
/// returns), `false` in the child (the caller runs its body).
fn in_scratch_config(name: &str, voice: Option<&str>) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let home = scratch(&format!("cfg-{name}"));
    let config_home = home.join("config");
    let dir = config_home.join("iter");
    std::fs::create_dir_all(dir.join("instructions")).unwrap();
    if let Some(voice) = voice {
        std::fs::write(dir.join("instructions/voice.md"), voice).unwrap();
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env("XDG_CONFIG_HOME", &config_home)
        .env("HOME", &home)
        .env("TMUX_TMPDIR", &home)
        .env_remove("TMUX")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{name} in a scratch config failed:\n{stdout}\n{stderr}"
    );
    true
}

fn scratch_db() -> iter_core::db::Db {
    let config = iter_core::config::load().expect("the scratch config loads");
    iter_core::db::Db::open(config.db_path().expect("a db path")).expect("the scratch db opens")
}

/// R6: the voice agent's prompt is the `voice` instruction's body (its front matter dropped),
/// found in iter's config folder when no project is current; the web's turn and `iter listen`
/// read it from the same place.
#[test]
fn the_voice_instruction_is_found_in_the_config_folder() {
    if in_scratch_config(
        "the_voice_instruction_is_found_in_the_config_folder",
        Some("---\ndescription: the voice agent\n---\nYOU ARE THE VOICE.\n"),
    ) {
        return;
    }
    let prompt = iter_core::voice::instruction(&scratch_db()).expect("found");
    assert_eq!(prompt.trim(), "YOU ARE THE VOICE.");
}

/// R6: a missing `voice.md` is an error that says where it is expected and how to install it.
#[test]
fn a_missing_voice_instruction_says_where_it_goes() {
    if in_scratch_config("a_missing_voice_instruction_says_where_it_goes", None) {
        return;
    }
    let error = iter_core::voice::instruction(&scratch_db()).expect_err("missing");
    let text = error.to_string();
    assert!(text.contains("voice.md"), "{text}");
    assert!(text.contains("instructions"), "{text}");
}
