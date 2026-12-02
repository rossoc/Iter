//! V5 of task 344, round 4 (barge-in), decision 7: the mouth speaks a sentence per `say`, so what
//! the user heard is known to the sentence. `speak` starts and returns at once, `poll` starts the
//! next `say` when the last one exited and tells how many are done, `stop` kills the running one
//! and tells how many were done. No thread, and the mouth does not mute the microphone: iter's own
//! voice heard back is told apart by its words in the loop (`echo.rs`, task 402). `--quiet`
//! (`Silent`) is done at once. Stand-ins for `say` are shell scripts.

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

/// A stand-in for `say`: logs `<number of arguments>|<standard input>` per run to `log`, then
/// sleeps `short` seconds, or 30 s when the text contains "long" (`exec`, so a signal reaches the
/// sleeping process itself).
#[cfg(unix)]
fn fake_say(dir: &Path, log: &Path, short: f32) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let program = dir.join("say");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\n\
             text=$(cat)\n\
             printf '%s|%s\\n' \"$#\" \"$text\" >> '{log}'\n\
             case \"$text\" in *long*) exec sleep 30 ;; esac\n\
             exec sleep {short}\n",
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

fn runs(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(String::from)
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

/// One `say` per sentence, in order, each with the text on standard input (a sentence that starts
/// with `-` is no flag) and no argument; `speak` returns at once (it does not wait for `say`);
/// `poll` counts the sentences done and, once all are, keeps saying all.
#[cfg(unix)]
#[test]
fn say_speaks_one_sentence_per_run_from_standard_input() {
    let dir = scratch("mouth-say");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.2));
    let started = Instant::now();
    mouth.speak(&owned(&["-n Two tasks wait.", "Shall I start one?"]));
    assert!(
        started.elapsed() < Duration::from_millis(150),
        "speak waited for say ({:?})",
        started.elapsed()
    );
    assert_eq!(poll_until(&mut mouth, 2, Duration::from_secs(5)), 2);
    assert_eq!(mouth.poll(), 2, "done stays done");
    assert_eq!(
        runs(&log),
        ["0|-n Two tasks wait.", "0|Shall I start one?"],
        "one run per sentence, in order, from standard input"
    );
}

/// Sentences are spoken one after the other, never two at once: while the first runs, `poll`
/// says 0 and has not started the second.
#[cfg(unix)]
#[test]
fn the_next_sentence_starts_only_when_the_last_one_ended() {
    let dir = scratch("mouth-order");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.6));
    mouth.speak(&owned(&["First.", "Second."]));
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(mouth.poll(), 0, "the first sentence still runs");
    assert_eq!(runs(&log), ["0|First."], "the second started early");
    assert_eq!(poll_until(&mut mouth, 2, Duration::from_secs(5)), 2);
}

/// `stop` kills the running `say` at once and tells how many sentences were fully spoken; the
/// rest are never started, not even by a later `poll`.
#[cfg(unix)]
#[test]
fn stop_kills_the_running_sentence_and_counts_the_spoken_ones() {
    let dir = scratch("mouth-stop");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.1));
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
    assert_eq!(runs(&log), ["0|Short.", "0|This one is long."]);
}

/// Stopping in the middle of the first sentence: none was heard.
#[cfg(unix)]
#[test]
fn stop_in_the_first_sentence_counts_none() {
    let dir = scratch("mouth-stop-first");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.1));
    mouth.speak(&owned(&["A long first one.", "Second."]));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(mouth.stop(), 0);
    assert_eq!(runs(&log), ["0|A long first one."]);
}

/// A new `speak` replaces what was being spoken (the loop speaks an unheard rest again).
#[cfg(unix)]
#[test]
fn speak_again_after_stop_starts_over_with_the_new_sentences() {
    let dir = scratch("mouth-again");
    let log = dir.join("log.txt");
    let mut mouth = Say::new(fake_say(&dir, &log, 0.1));
    mouth.speak(&owned(&["One is long.", "Two."]));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(mouth.stop(), 0);
    mouth.speak(&owned(&["Two."]));
    assert_eq!(poll_until(&mut mouth, 1, Duration::from_secs(5)), 1);
    assert_eq!(runs(&log), ["0|One is long.", "0|Two."]);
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
