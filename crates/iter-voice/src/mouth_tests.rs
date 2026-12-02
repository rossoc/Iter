//! V5 of task 344, round 4 (barge-in), decision 7: what the user heard is known to the sentence.
//! Since task 356 a reply is one `say --interactive` run, the sentences one per line on standard
//! input, and the line breaks it writes as it finishes each line tell how many were heard.
//! `speak` starts and returns at once, `poll` tells how many are done, `stop` kills the run and
//! tells how many were done. A thread reads what `say` writes; the mouth does not mute the
//! microphone: iter's own voice heard back is told apart by its words in the loop (`echo.rs`,
//! task 402). `--quiet` (`Silent`) is done at once. Stand-ins for `say` are shell scripts.

use crate::mouth::{Mouth, Say, Silent, sentences};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-voice-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn owned(sentences: &[&str]) -> Vec<String> {
    sentences.iter().map(|s| s.to_string()).collect()
}

// ---- sentences ----

#[test]
fn three_sentences_are_three() {
    assert_eq!(
        sentences("You have two tasks. Shall I start one? Say yes!"),
        ["You have two tasks.", "Shall I start one?", "Say yes!"]
    );
}

/// A stop not followed by white space (a decimal, a file name, a version) does not end a
/// sentence; a line break is white space.
#[test]
fn a_decimal_does_not_end_a_sentence() {
    assert_eq!(
        sentences("It took 3.5 seconds, see notes.md for it.\nDone."),
        ["It took 3.5 seconds, see notes.md for it.", "Done."]
    );
}

#[test]
fn the_last_sentence_needs_no_stop() {
    assert_eq!(
        sentences("Created it.  It is called fix the menu"),
        ["Created it.", "It is called fix the menu"]
    );
}

#[test]
fn no_text_is_no_sentence() {
    assert!(sentences("").is_empty());
    assert!(sentences("  \n ").is_empty());
}

// ---- Say, against a stand-in ----

/// A stand-in for `say --interactive`: reads the whole reply from standard input, logs
/// `run|<arguments>` and `in|<line>` per input line to `log`, then speaks the lines one by one:
/// it writes the line (no line break), sleeps `per_line` seconds (30 s when the line contains
/// "long"), logs `said|<line>`, and writes `\n` when it moves on to the next line, as the real
/// `say --interactive` does. After the last line it stays `tail` seconds before it exits. Every
/// `sleep` has its standard output elsewhere, so only the shell holds the pipe the mouth reads.
#[cfg(unix)]
fn fake_say(dir: &Path, log: &Path, per_line: f32, tail: f32) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let program = dir.join("say");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\n\
             text=$(cat)\n\
             [ -n \"$text\" ] || exit 0\n\
             printf 'run|%s\\n' \"$*\" >> '{log}'\n\
             printf '%s\\n' \"$text\" | sed 's/^/in|/' >> '{log}'\n\
             first=1\n\
             while IFS= read -r line; do\n\
             [ $first = 1 ] || printf '\\n'\n\
             first=0\n\
             printf '%s' \"$line\"\n\
             case \"$line\" in *long*) sleep 30 >/dev/null ;; *) sleep {per_line} >/dev/null ;; esac\n\
             printf 'said|%s\\n' \"$line\" >> '{log}'\n\
             done <<EOF\n\
             $text\n\
             EOF\n\
             exec sleep {tail} >/dev/null\n",
            log = log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    // macOS checks a freshly written executable on its first run, which takes 0.2-0.3 s (measured
    // in s28; later runs start in about 25 ms, like the real `say`): run it once and forget that
    // run, so the times below measure the mouth and not that check
    let warm = std::process::Command::new(&program)
        .stdin(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(warm.success());
    let _ = std::fs::remove_file(log);
    program
}

/// The log lines that start with `kind|`, without it.
fn logged(log: &Path, kind: &str) -> Vec<String> {
    let prefix = format!("{kind}|");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix(&prefix).map(String::from))
        .collect()
}

/// Polls every 10 ms until `done` sentences are spoken or `limit` passed; the last count.
fn poll_until(mouth: &mut dyn Mouth, done: usize, limit: Duration) -> usize {
    let start = Instant::now();
    loop {
        let n = mouth.poll();
        if n >= done || start.elapsed() > limit {
            return n;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Task 356, R1: a reply is one `say` run, not one per sentence (each new `say` takes ~0.7 s to
/// start, the pause heard at every full stop). It is given `--interactive`, and the sentences
/// come on standard input, one per line: a sentence's own line breaks and runs of white space
/// become single spaces, and a sentence that starts with `-` is no flag. `speak` returns at once.
#[cfg(unix)]
#[test]
fn a_reply_is_one_say_run_with_a_sentence_per_line() {
    let dir = scratch("mouth-say");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.05, 0.0));
    let started = Instant::now();
    mouth.speak(&owned(&[
        "-n Two tasks wait.",
        "Shall I\n  start one?",
        "Say yes.",
    ]));
    assert!(
        started.elapsed() < Duration::from_millis(150),
        "speak waited for say ({:?})",
        started.elapsed()
    );
    assert_eq!(poll_until(&mut mouth, 3, Duration::from_secs(5)), 3);
    assert_eq!(mouth.poll(), 3, "done stays done");
    let runs = logged(&log, "run");
    assert_eq!(runs.len(), 1, "one say run per reply, got {runs:?}");
    assert!(
        runs[0].split(' ').any(|a| a.starts_with("--interactive")),
        "say is not given --interactive: {:?}",
        runs[0]
    );
    assert_eq!(
        logged(&log, "in"),
        ["-n Two tasks wait.", "Shall I start one?", "Say yes."],
        "the sentences, one per line, on standard input"
    );
}

/// Task 356, R2: what was heard is known to the sentence by the line breaks `say` writes when
/// it moves on to the next line: `poll` rises with them, not with time or with the run's end,
/// and the last sentence, which no line break follows, counts when `say` exits.
#[cfg(unix)]
#[test]
fn poll_counts_the_line_breaks_say_writes_and_all_at_its_exit() {
    let dir = scratch("mouth-progress");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.3, 0.8));
    let started = Instant::now();
    mouth.speak(&owned(&["First.", "Second.", "Third."]));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(mouth.poll(), 0, "nothing is heard yet");
    assert_eq!(poll_until(&mut mouth, 1, Duration::from_secs(5)), 1);
    assert!(
        started.elapsed() < Duration::from_millis(550),
        "the first line break came at ~0.3 s, counted only at {:?}",
        started.elapsed()
    );
    assert_eq!(poll_until(&mut mouth, 2, Duration::from_secs(5)), 2);
    assert!(
        started.elapsed() < Duration::from_millis(850),
        "the second line break came at ~0.6 s, counted only at {:?}",
        started.elapsed()
    );
    // the third sentence ends at ~0.9 s with no line break; say exits at ~1.7 s
    std::thread::sleep(Duration::from_millis(1100).saturating_sub(started.elapsed()));
    assert_eq!(
        mouth.poll(),
        2,
        "say still runs: the last sentence is not known heard"
    );
    assert_eq!(poll_until(&mut mouth, 3, Duration::from_secs(5)), 3);
    assert_eq!(mouth.poll(), 3, "never more than the sentences");
}

/// Task 356, R3: the output of `say` is read off the caller's thread: `speak`, `poll` and `stop`
/// return at once while `say` is in the middle of a line.
#[cfg(unix)]
#[test]
fn speak_poll_and_stop_never_wait_for_say() {
    let dir = scratch("mouth-never-blocks");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.05, 0.0));
    let started = Instant::now();
    mouth.speak(&owned(&["This one is long.", "Second."]));
    assert!(
        started.elapsed() < Duration::from_millis(150),
        "speak took {:?}",
        started.elapsed()
    );
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..5 {
        let asked = Instant::now();
        assert_eq!(mouth.poll(), 0);
        assert!(
            asked.elapsed() < Duration::from_millis(50),
            "poll took {:?}",
            asked.elapsed()
        );
    }
    let asked = Instant::now();
    assert_eq!(mouth.stop(), 0);
    assert!(
        asked.elapsed() < Duration::from_millis(500),
        "stop took {:?}",
        asked.elapsed()
    );
}

/// Task 356, R4: `stop` kills the run at once and tells how many sentences were fully spoken;
/// nothing more is spoken after it, not even by a later `poll`.
#[cfg(unix)]
#[test]
fn stop_kills_the_run_and_counts_the_spoken_sentences() {
    let dir = scratch("mouth-stop");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.1, 0.0));
    mouth.speak(&owned(&["Short.", "This one is long.", "Never said."]));
    assert_eq!(poll_until(&mut mouth, 1, Duration::from_secs(5)), 1);
    std::thread::sleep(Duration::from_millis(100));
    let asked = Instant::now();
    assert_eq!(mouth.stop(), 1, "one sentence was fully spoken");
    assert!(
        asked.elapsed() < Duration::from_millis(500),
        "stop took {:?}",
        asked.elapsed()
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(mouth.poll(), 1);
    assert_eq!(logged(&log, "run").len(), 1, "one run for the reply");
    assert_eq!(logged(&log, "said"), ["Short."], "spoken after the stop");
}

/// Stopping in the middle of the first sentence: none was heard.
#[cfg(unix)]
#[test]
fn stop_in_the_first_sentence_counts_none() {
    let dir = scratch("mouth-stop-first");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.1, 0.0));
    mouth.speak(&owned(&["A long first one.", "Second."]));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(mouth.stop(), 0);
    assert!(logged(&log, "said").is_empty());
}

/// A new `speak` replaces what was being spoken (the loop speaks an unheard rest again): a new
/// run with only the new sentences.
#[cfg(unix)]
#[test]
fn speak_again_after_stop_starts_over_with_the_new_sentences() {
    let dir = scratch("mouth-again");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.1, 0.0));
    mouth.speak(&owned(&["One is long.", "Two."]));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(mouth.stop(), 0);
    mouth.speak(&owned(&["Two."]));
    assert_eq!(poll_until(&mut mouth, 1, Duration::from_secs(5)), 1);
    assert_eq!(logged(&log, "run").len(), 2, "one run per reply");
    assert_eq!(logged(&log, "in"), ["One is long.", "Two.", "Two."]);
    assert_eq!(logged(&log, "said"), ["Two."]);
}

/// Task 356, R4: a `say` that cannot start is warned about and the whole reply counts as spoken,
/// so a reply never hangs on a broken `say`.
#[test]
fn a_say_that_cannot_start_counts_the_reply_as_spoken() {
    let dir = scratch("mouth-missing");
    let mut mouth = Say::new(dir.join("no-such-say"));
    mouth.speak(&owned(&["One.", "Two."]));
    assert_eq!(mouth.poll(), 2);
    assert_eq!(mouth.stop(), 2);
}

/// `--quiet`: nothing is spoken and the sentences are done at once, so a printed reply is
/// accepted at once.
#[test]
fn silent_is_done_at_once() {
    let mut mouth = Silent::default();
    mouth.speak(&owned(&["One.", "Two.", "Three."]));
    assert_eq!(mouth.poll(), 3);
    assert_eq!(mouth.stop(), 3);
}
