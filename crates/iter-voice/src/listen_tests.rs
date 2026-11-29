//! V2, V3, V5, V6 and V7 of task 344: the loop with fake ears (a list of what was heard), a fake
//! brain, a fake mouth and a fake watch of the awaiting tasks. Only the user's words reach the
//! transcript; a conversation closes after 10 minutes of silence or at the end of the input,
//! and the next turn starts a new file and a new session; a task newly awaiting is said once.

use crate::awaiting::Announcer;
use crate::brain::Brain;
use crate::listen::{CLOSE_AFTER, Heard, POLL_EVERY, Parts, Watch, run};
use crate::mouth::Mouth;
use chrono::{Duration as Span, NaiveDate, NaiveDateTime};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn t0() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 29)
        .unwrap()
        .and_hms_opt(14, 5, 0)
        .unwrap()
}

fn at(seconds: i64) -> NaiveDateTime {
    t0() + Span::seconds(seconds)
}

fn turn(seconds: i64, text: &str) -> Heard {
    Heard::Turn {
        at: at(seconds),
        text: text.into(),
    }
}

fn quiet(seconds: i64) -> Heard {
    Heard::Quiet { at: at(seconds) }
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-voice-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Replies `REPLY <n>: <words>`; a session id `fake-<k>` per conversation.
#[derive(Default)]
struct FakeBrain {
    heard: Vec<String>,
    forgets: usize,
    session: Option<String>,
    fail_on: Option<String>,
}

impl Brain for FakeBrain {
    fn reply(&mut self, said: &str) -> crate::Result<String> {
        if self.fail_on.as_deref() == Some(said) {
            // a stand-in for `claude` failing; the error type is the crate's
            return Err(std::io::Error::other("claude failed").into());
        }
        self.heard.push(said.to_string());
        if self.session.is_none() {
            self.session = Some(format!("fake-{}", self.forgets + 1));
        }
        Ok(format!("REPLY {}: {said}", self.heard.len()))
    }
    fn forget(&mut self) {
        self.forgets += 1;
        self.session = None;
    }
    fn session(&self) -> Option<String> {
        self.session.clone()
    }
}

#[derive(Default)]
struct FakeMouth {
    said: Vec<String>,
}

impl Mouth for FakeMouth {
    fn say(&mut self, text: &str) {
        self.said.push(text.to_string());
    }
}

/// Answers each poll with the next list of awaiting task labels (the last one forever after).
struct FakeWatch {
    answers: Vec<Vec<String>>,
    polls: usize,
}

impl FakeWatch {
    fn new(answers: &[&[&str]]) -> Self {
        FakeWatch {
            answers: answers
                .iter()
                .map(|a| a.iter().map(|s| s.to_string()).collect())
                .collect(),
            polls: 0,
        }
    }
}

impl Watch for FakeWatch {
    fn awaiting(&mut self) -> Vec<String> {
        let i = self.polls.min(self.answers.len().saturating_sub(1));
        self.polls += 1;
        self.answers.get(i).cloned().unwrap_or_default()
    }
}

/// What a run left: the transcripts closed (in order), what was printed, said and heard.
struct Outcome {
    closed: Vec<PathBuf>,
    printed: String,
    mouth: FakeMouth,
    brain: FakeBrain,
    polls: usize,
}

fn go(dir: &Path, heard: Vec<Heard>, brain: Option<FakeBrain>, watch: FakeWatch) -> Outcome {
    let mut closed = Vec::new();
    let mut printed: Vec<u8> = Vec::new();
    let mut mouth = FakeMouth::default();
    let mut watch = watch;
    let mut on_close = |p: &Path| closed.push(p.to_path_buf());
    let has_brain = brain.is_some();
    let mut brain = brain.unwrap_or_default();
    run(
        heard,
        Parts {
            transcripts: dir,
            brain: if has_brain { Some(&mut brain as &mut dyn Brain) } else { None },
            mouth: &mut mouth,
            watch: &mut watch,
            out: &mut printed,
            on_close: &mut on_close,
        },
    )
    .expect("the loop ends cleanly");
    Outcome {
        closed,
        printed: String::from_utf8(printed).unwrap(),
        mouth,
        brain,
        polls: watch.polls,
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_clocks_are_ten_minutes_and_ten_seconds() {
    assert_eq!(CLOSE_AFTER, Duration::from_secs(600));
    assert_eq!(POLL_EVERY, Duration::from_secs(10));
}

/// V2: each turn goes to the brain and its reply is printed and spoken, but the file holds
/// only what the user said.
#[test]
fn only_the_users_words_reach_the_transcript() {
    let dir = scratch("listen-words");
    let out = go(
        &dir,
        vec![turn(0, "What are my tasks?"), turn(20, "Start the first one.")],
        Some(FakeBrain::default()),
        FakeWatch::new(&[&[]]),
    );
    assert_eq!(out.brain.heard, ["What are my tasks?", "Start the first one."]);
    assert_eq!(out.closed, [dir.join("2026-11-29/1405.md")]);
    let text = read(&out.closed[0]);
    assert!(text.contains("- 14:05:00 What are my tasks?\n"), "{text}");
    assert!(text.contains("- 14:05:20 Start the first one.\n"), "{text}");
    assert!(!text.contains("REPLY"), "a reply reached the transcript: {text}");
    assert_eq!(
        out.mouth.said,
        ["REPLY 1: What are my tasks?", "REPLY 2: Start the first one."]
    );
    assert!(out.printed.contains("REPLY 1: What are my tasks?"), "{}", out.printed);
    assert!(out.printed.contains("REPLY 2: Start the first one."), "{}", out.printed);
}

/// V3: the line to open the session by hand is printed once per conversation, after the
/// first reply gave the id.
#[test]
fn the_inspect_line_is_printed_once_per_conversation() {
    let dir = scratch("listen-inspect");
    let out = go(
        &dir,
        vec![turn(0, "one"), turn(5, "two"), turn(10, "three")],
        Some(FakeBrain::default()),
        FakeWatch::new(&[&[]]),
    );
    assert_eq!(
        out.printed.matches("claude --resume fake-1").count(),
        1,
        "{}",
        out.printed
    );
    assert!(out.printed.contains(&format!("cd {}", dir.display())), "{}", out.printed);
}

/// `--no-agent`: the turns are written and nothing is answered.
#[test]
fn without_a_brain_the_turns_are_only_written() {
    let dir = scratch("listen-no-agent");
    let out = go(
        &dir,
        vec![turn(0, "Just taking notes."), turn(3, "Second line.")],
        None,
        FakeWatch::new(&[&[]]),
    );
    assert_eq!(out.closed.len(), 1);
    let text = read(&out.closed[0]);
    assert!(text.contains("Just taking notes.") && text.contains("Second line."), "{text}");
    assert!(out.mouth.said.is_empty(), "{:?}", out.mouth.said);
    assert!(!out.printed.contains("claude --resume"), "{}", out.printed);
}

/// V7: ten minutes without a turn close the conversation while still listening (the ingest
/// starts then, not at Ctrl-C); the next turn opens a new file and a new session.
#[test]
fn ten_minutes_of_silence_close_the_conversation() {
    let dir = scratch("listen-split");
    let mut heard = vec![turn(0, "Morning words.")];
    // a Quiet every 30 s for a quarter of an hour
    heard.extend((1..=30).map(|k| quiet(k * 30)));
    heard.push(turn(15 * 60 + 5, "Afternoon words."));
    let out = go(&dir, heard, Some(FakeBrain::default()), FakeWatch::new(&[&[]]));
    assert_eq!(out.brain.forgets, 1, "one new session for the second conversation");
    assert_eq!(out.brain.heard, ["Morning words.", "Afternoon words."]);
    assert!(out.printed.contains("claude --resume fake-1"), "{}", out.printed);
    assert!(out.printed.contains("claude --resume fake-2"), "{}", out.printed);
    assert_eq!(
        out.closed,
        [dir.join("2026-11-29/1405.md"), dir.join("2026-11-29/1420.md")]
    );
    assert!(read(&out.closed[0]).contains("Morning words."));
    assert!(!read(&out.closed[0]).contains("Afternoon words."));
    assert!(read(&out.closed[1]).contains("Afternoon words."));
}

/// Two turns more than ten minutes apart with no Quiet between them (the ears gave none) are
/// two conversations all the same.
#[test]
fn a_turn_after_ten_minutes_starts_a_new_conversation_even_without_a_quiet() {
    let dir = scratch("listen-gap");
    let out = go(
        &dir,
        vec![turn(0, "First."), turn(11 * 60, "Second.")],
        Some(FakeBrain::default()),
        FakeWatch::new(&[&[]]),
    );
    assert_eq!(out.closed.len(), 2, "{:?}", out.closed);
    assert_eq!(out.brain.forgets, 1);
}

/// The first close happens at the first Quiet ten minutes after the last turn, not later: the
/// on-close callback has run before the loop takes the next item.
#[test]
fn the_close_happens_at_the_quiet_that_crosses_ten_minutes() {
    let dir = scratch("listen-close-time");
    let heard = vec![turn(0, "Hello."), quiet(599), quiet(600), quiet(601)];
    let mut log: Vec<String> = Vec::new();
    {
        let log = std::cell::RefCell::new(&mut log);
        let mut printed = Vec::new();
        let mut mouth = FakeMouth::default();
        let mut watch = FakeWatch::new(&[&[]]);
        let mut on_close = |_: &Path| log.borrow_mut().push("closed".into());
        let items = heard.into_iter().inspect(|h| {
            if let Heard::Quiet { at: when } = h {
                log.borrow_mut().push(format!("quiet {}", (*when - t0()).num_seconds()));
            }
        });
        run(
            items,
            Parts {
                transcripts: &dir,
                brain: None,
                mouth: &mut mouth,
                watch: &mut watch,
                out: &mut printed,
                on_close: &mut on_close,
            },
        )
        .unwrap();
    }
    assert_eq!(log, ["quiet 599", "quiet 600", "closed", "quiet 601"]);
}

/// V7: the end of the input (Ctrl-C, the end of a WAV) closes the conversation; one with no
/// turn closes nothing and leaves no file.
#[test]
fn the_end_of_the_input_closes_and_an_empty_conversation_leaves_nothing() {
    let dir = scratch("listen-end");
    let out = go(&dir, vec![turn(0, "Only this.")], Some(FakeBrain::default()), FakeWatch::new(&[&[]]));
    assert_eq!(out.closed, [dir.join("2026-11-29/1405.md")]);

    let empty = scratch("listen-empty");
    let out = go(&empty, vec![quiet(0), quiet(30), quiet(900)], Some(FakeBrain::default()), FakeWatch::new(&[&[]]));
    assert!(out.closed.is_empty(), "{:?}", out.closed);
    assert!(!empty.join("2026-11-29").exists());
    assert_eq!(out.brain.forgets, 0);
}

/// A brain that fails on one turn does not end the loop: the words are kept, the user hears
/// that it failed, the next turn is answered.
#[test]
fn a_failing_turn_is_reported_and_the_loop_goes_on() {
    let dir = scratch("listen-fail");
    let brain = FakeBrain {
        fail_on: Some("break".into()),
        ..FakeBrain::default()
    };
    let out = go(&dir, vec![turn(0, "break"), turn(5, "and now?")], Some(brain), FakeWatch::new(&[&[]]));
    let text = read(&out.closed[0]);
    assert!(text.contains("break") && text.contains("and now?"), "{text}");
    assert_eq!(out.brain.heard, ["and now?"]);
    assert_eq!(out.mouth.said.len(), 2, "{:?}", out.mouth.said);
    assert!(!out.mouth.said[0].contains("REPLY"), "{:?}", out.mouth.said);
    assert_eq!(out.mouth.said[1], "REPLY 1: and now?");
}

// ---- V6: awaiting ----

/// A task is announced when it starts waiting, not again while it waits, and again if it
/// waits a second time after it was answered.
#[test]
fn the_announcer_says_each_new_wait_once() {
    let mut a = Announcer::default();
    let labels = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(a.update(&labels(&[])).is_empty());
    assert_eq!(a.update(&labels(&["app/fix-it"])), ["app/fix-it"]);
    assert!(a.update(&labels(&["app/fix-it"])).is_empty());
    assert_eq!(a.update(&labels(&["app/fix-it", "web/menu"])), ["web/menu"]);
    assert!(a.update(&labels(&["web/menu"])).is_empty());
    assert_eq!(a.update(&labels(&["web/menu", "app/fix-it"])), ["app/fix-it"]);
}

/// The watch is asked at most every 10 s (a poll reaches tmux and the database), and a task
/// that waits through every poll is spoken once, with its name, and never written to the file.
#[test]
fn a_waiting_task_is_spoken_once_and_polled_every_ten_seconds() {
    let dir = scratch("listen-awaiting");
    let mut heard = vec![turn(0, "Hello.")];
    heard.extend((1..=40).map(quiet)); // a Quiet every second for 40 s
    let out = go(
        &dir,
        heard,
        None,
        FakeWatch::new(&[&[], &["app/fix-it"]]),
    );
    assert!((4..=5).contains(&out.polls), "{} polls in 40 s", out.polls);
    let spoken: Vec<_> = out.mouth.said.iter().filter(|s| s.contains("app/fix-it")).collect();
    assert_eq!(spoken.len(), 1, "{:?}", out.mouth.said);
    assert!(out.printed.contains("app/fix-it"), "{}", out.printed);
    assert!(!read(&out.closed[0]).contains("fix-it"), "an announcement reached the transcript");
}
