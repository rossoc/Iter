//! V2, V3, V5, V6 and V7 of task 344: the loop with fake ears (a list of what was heard), a fake
//! brain, a fake mouth and a fake watch of the awaiting tasks. The user's words and (task 347,
//! R7) the agent's replies and session id reach the transcript; a conversation closes after 10
//! minutes of silence or at the end of the input, and the next turn starts a new file and a new
//! session; a task newly awaiting is said once. Task 347, R8: a turn typed on the web waits in
//! the inbox and joins the loop as a turn of the user's.
//!
//! Task 351, R8: the loop tells what it does in `<transcripts>/listen.state` (listening,
//! thinking, talking) as its flight changes, and removes the file when it ends.
//!
//! Round 4 (barge-in): the brain and the mouth are started, polled and stopped, never waited on,
//! and the user may speak over them. Time is the items' `at`, never the wall clock: the fakes
//! share a clock that the item stream moves forward (to the latest `at` seen), so a fake brain
//! "thinks" [`THINK`] and a fake mouth speaks a sentence in [`SENTENCE`] of item time. The ears
//! give an item every 0.1 s (decision 1), and so do the scripts here.

use crate::awaiting::Announcer;
use crate::listen::{
    CLOSE_AFTER, HEARD_AFTER, Heard, POLL_EVERY, PROJECTS_QUESTION, Parts, THROWN_AWAY, Watch,
    heard_in_part, run, with_inbox,
};
use crate::mouth::{Mouth, Silent, sentences};
use chrono::{Duration as Span, NaiveDate, NaiveDateTime};
use iter_core::voice::brain::Brain;
use iter_core::voice::inbox;
use iter_core::voice::transcript::{Who, parse};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn t0() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 29)
        .unwrap()
        .and_hms_opt(14, 5, 0)
        .unwrap()
}

/// `ms` milliseconds after the start.
fn ms(ms: i64) -> NaiveDateTime {
    t0() + Span::milliseconds(ms)
}

/// A turn whose words began at `begun` ms (the ears hand it out later, see [`script`]).
fn turn(begun: i64, text: &str) -> Heard {
    Heard::Turn {
        at: ms(begun),
        text: text.into(),
    }
}

fn speech(at: i64) -> Heard {
    Heard::Speech { at: ms(at) }
}

fn quiet(at: i64) -> Heard {
    Heard::Quiet { at: ms(at) }
}

/// Task 402: what the ears transcribed of the open turn while iter talks.
fn said_words(at: i64, text: &str) -> Heard {
    Heard::Words {
        at: ms(at),
        text: text.into(),
    }
}

fn at_of(heard: &Heard) -> NaiveDateTime {
    match heard {
        Heard::Turn { at, .. }
        | Heard::Typed { at, .. }
        | Heard::Words { at, .. }
        | Heard::Draft { at, .. }
        | Heard::Speech { at }
        | Heard::Quiet { at } => *at,
    }
}

/// The user speaking over the reply to `FIRST` (task 402): FIRST delivered at 1.5 s, speech at
/// `at` ms (its words began 150 ms before), the open turn's `words` a second later, and the turn
/// `text` delivered at `turn_at` ms.
fn barge(at: i64, words: &str, turn_at: i64, text: &str) -> Vec<(i64, Heard)> {
    vec![
        (1500, turn(0, FIRST)),
        (at, speech(at)),
        (at + 1000, said_words(at + 1000, words)),
        (turn_at, turn(at - 150, text)),
    ]
}

/// What the ears would give: a Quiet every 100 ms from 0 to `until` ms, and each event handed out
/// (in the order given) just before the Quiet of the first 100 ms step at or after its `deliver`
/// ms. A turn is delivered after its words began (the ears hold it for the 1.5 s join), so its
/// `at` is earlier than the items around it, as with the real ears.
fn script(events: Vec<(i64, Heard)>, until: i64) -> Vec<Heard> {
    let mut events = events.into_iter().peekable();
    let mut out = Vec::new();
    for t in (0..=until).step_by(100) {
        while events.peek().is_some_and(|(deliver, _)| *deliver <= t) {
            out.push(events.next().unwrap().1);
        }
        out.push(quiet(t));
    }
    out.extend(events.map(|(_, h)| h));
    out
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-voice-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The time the item stream has reached, shared by the fakes.
type Clock = Rc<Cell<NaiveDateTime>>;

fn clock() -> Clock {
    Rc::new(Cell::new(t0()))
}

/// How long the fake brain thinks.
const THINK: i64 = 2000;
/// How long the fake mouth takes per sentence.
const SENTENCE: i64 = 2000;

/// The fake brain's `n`-th reply (from 1): four sentences, each naming the reply.
fn reply(n: usize) -> String {
    format!("R{n} one. R{n} two. R{n} three. R{n} four.")
}

fn reply_sentences(n: usize) -> Vec<String> {
    sentences(&reply(n))
}

/// What a turn of the fake brain will give.
enum Flight {
    Reply(usize),
    Fail,
    Closing,
}

/// A brain that replies [`reply`]`(n)` to its `n`-th message, [`THINK`] ms of item time after it
/// was asked; a session id `fake-<k>` per conversation, known once a reply came. The closing
/// question (which projects) is kept apart: answered at once with `close_answer` (or failing
/// with `fail_close`), counted in `asked_in` with the session it was asked in, and not in
/// `asked`.
#[derive(Default)]
struct FakeBrain {
    now: Clock,
    /// Each message and the time it was asked.
    asked: Vec<(NaiveDateTime, String)>,
    /// The times `cancel` stopped a turn in flight.
    cancels: Vec<NaiveDateTime>,
    waits: usize,
    in_flight: Option<(NaiveDateTime, Flight)>,
    forgets: usize,
    session: Option<String>,
    fail_on: Option<String>,
    close_answer: Option<String>,
    fail_close: bool,
    asked_in: Vec<Option<String>>,
    /// Task 402: the replies to give instead of [`reply`]`(n)`, the `n`-th first (when there).
    replies: Vec<String>,
}

impl FakeBrain {
    fn messages(&self) -> Vec<&str> {
        self.asked.iter().map(|(_, m)| m.as_str()).collect()
    }

    fn give(&mut self, flight: Flight) -> crate::Result<String> {
        match flight {
            Flight::Reply(n) => {
                if self.session.is_none() {
                    self.session = Some(format!("fake-{}", self.forgets + 1));
                }
                Ok(self.replies.get(n - 1).cloned().unwrap_or_else(|| reply(n)))
            }
            // a stand-in for `claude` failing; the error type is the crate's
            Flight::Fail => Err(std::io::Error::other("claude failed").into()),
            Flight::Closing if self.fail_close => {
                Err(std::io::Error::other("claude failed at close").into())
            }
            Flight::Closing => Ok(self.close_answer.clone().unwrap_or_default()),
        }
    }
}

impl Brain for FakeBrain {
    fn ask(&mut self, said: &str) -> crate::Result<()> {
        assert!(
            self.in_flight.is_none(),
            "asked {said:?} while a turn was in flight"
        );
        let now = self.now.get();
        let flight = if said == PROJECTS_QUESTION {
            self.asked_in.push(self.session.clone());
            Flight::Closing
        } else {
            self.asked.push((now, said.to_string()));
            if self.fail_on.as_deref() == Some(said) {
                Flight::Fail
            } else {
                Flight::Reply(self.asked.len())
            }
        };
        self.in_flight = Some((now, flight));
        Ok(())
    }

    fn poll(&mut self) -> Option<crate::Result<String>> {
        let (since, _) = self.in_flight.as_ref()?;
        let closing = matches!(self.in_flight, Some((_, Flight::Closing)));
        if !closing && self.now.get() < *since + Span::milliseconds(THINK) {
            return None;
        }
        let (_, flight) = self.in_flight.take().unwrap();
        Some(self.give(flight))
    }

    fn cancel(&mut self) {
        if self.in_flight.take().is_some() {
            self.cancels.push(self.now.get());
        }
    }

    fn wait(&mut self) -> crate::Result<String> {
        self.waits += 1;
        let (_, flight) = self.in_flight.take().expect("wait with nothing in flight");
        self.give(flight)
    }

    fn forget(&mut self) {
        self.forgets += 1;
        self.session = None;
    }

    fn session(&self) -> Option<String> {
        self.session.clone()
    }
}

/// A mouth that speaks a sentence in [`SENTENCE`] ms of item time. It records each `speak` (when,
/// what) and each `stop` (when, how many were done).
#[derive(Default)]
struct FakeMouth {
    now: Clock,
    spoken: Vec<(NaiveDateTime, Vec<String>)>,
    stops: Vec<(NaiveDateTime, usize)>,
    /// What is being spoken: since when, how many sentences, and the count frozen by a stop.
    current: Option<(NaiveDateTime, usize, Option<usize>)>,
    /// Task 442: up while the voice comes out of the speakers (spoken and not stopped, not all
    /// done at the last poll), so a fake microphone can hear it.
    playing: Rc<Cell<bool>>,
}

impl FakeMouth {
    fn done(&self) -> usize {
        match self.current {
            None => 0,
            Some((_, _, Some(frozen))) => frozen,
            Some((since, len, None)) => {
                let spent = (self.now.get() - since).num_milliseconds();
                ((spent / SENTENCE) as usize).min(len)
            }
        }
    }

    /// What each `speak` was given, in order.
    fn talks(&self) -> Vec<Vec<String>> {
        self.spoken.iter().map(|s| s.1.clone()).collect()
    }

    /// Every sentence given to `speak`, in order.
    fn all(&self) -> Vec<String> {
        self.spoken.iter().flat_map(|(_, s)| s.clone()).collect()
    }
}

impl Mouth for FakeMouth {
    fn speak(&mut self, sentences: &[String]) {
        let now = self.now.get();
        self.spoken.push((now, sentences.to_vec()));
        self.current = Some((now, sentences.len(), None));
        self.playing.set(!sentences.is_empty());
    }

    fn poll(&mut self) -> usize {
        let done = self.done();
        self.playing
            .set(matches!(self.current, Some((_, len, None)) if done < len));
        done
    }

    fn stop(&mut self) -> usize {
        let done = self.done();
        if let Some((_, _, frozen)) = &mut self.current {
            *frozen = Some(done);
        }
        self.playing.set(false);
        self.stops.push((self.now.get(), done));
        done
    }
}

/// Answers each poll with the next list of awaiting task labels (the last one forever after),
/// and records when it was asked.
struct FakeWatch {
    now: Clock,
    answers: Vec<Vec<String>>,
    polls: Vec<NaiveDateTime>,
}

impl FakeWatch {
    fn new(answers: &[&[&str]]) -> Self {
        FakeWatch {
            now: clock(),
            answers: answers
                .iter()
                .map(|a| a.iter().map(|s| s.to_string()).collect())
                .collect(),
            polls: Vec::new(),
        }
    }
}

impl Watch for FakeWatch {
    fn awaiting(&mut self) -> Vec<String> {
        let i = self.polls.len().min(self.answers.len().saturating_sub(1));
        self.polls.push(self.now.get());
        self.answers.get(i).cloned().unwrap_or_default()
    }
}

/// What a run left: the transcripts closed (in order) and the project names each close was
/// given, what was printed, and the fakes.
struct Outcome {
    closed: Vec<PathBuf>,
    named: Vec<Vec<String>>,
    printed: String,
    mouth: FakeMouth,
    brain: FakeBrain,
    watch: FakeWatch,
    /// Task 402: the `talking` flag the loop shares with the ears, read as each item was handed
    /// to the loop (so after the items before it), with that item's time.
    talking: Vec<(NaiveDateTime, bool)>,
}

impl Outcome {
    /// The `talking` flag as the last item at `when` ms reached the loop.
    fn flag(&self, when: i64) -> bool {
        self.talking
            .iter()
            .rev()
            .find(|(at, _)| *at == ms(when))
            .map(|(_, talking)| *talking)
            .unwrap_or_else(|| panic!("no item at {when} ms"))
    }
}

/// How [`go`] runs the loop: by default with a fake brain, a watch that finds no task waiting,
/// the fake mouth and nobody observing.
struct Run<'a> {
    /// `None`: `--no-agent`.
    brain: Option<FakeBrain>,
    watch: FakeWatch,
    /// The real `Silent` mouth (`--quiet`) instead of the fake one.
    silent: bool,
    /// Called with each item just before the loop gets it.
    observe: Box<dyn FnMut(&Heard) + 'a>,
    /// Called with each transcript as the loop hands it to `on_close` (task 358, R27: while the
    /// closing ingest runs).
    at_close: Box<dyn FnMut(&Path) + 'a>,
    /// The flag the loop shares with the ears (task 402).
    talking: Arc<AtomicBool>,
    /// Task 442: the fake mouth's voice is coming out of the speakers (see [`FakeMouth`]).
    playing: Rc<Cell<bool>>,
    /// Task 442, R7: a mouth to use instead of the fake one (the real `say`).
    mouth: Option<&'a mut dyn Mouth>,
}

impl Default for Run<'_> {
    fn default() -> Self {
        Run {
            brain: Some(FakeBrain::default()),
            watch: FakeWatch::new(&[&[]]),
            silent: false,
            observe: Box::new(|_| {}),
            at_close: Box::new(|_| {}),
            talking: Arc::default(),
            playing: Rc::default(),
            mouth: None,
        }
    }
}

impl<'a> Run<'a> {
    fn brain(self, brain: Option<FakeBrain>) -> Self {
        Run { brain, ..self }
    }

    /// The watch answers each poll with the next of `answers` (see [`FakeWatch`]).
    fn watch(self, answers: &[&[&str]]) -> Self {
        let watch = FakeWatch::new(answers);
        Run { watch, ..self }
    }

    fn observe(self, observe: impl FnMut(&Heard) + 'a) -> Self {
        let observe = Box::new(observe);
        Run { observe, ..self }
    }
}

/// Runs the loop over `heard` (scripted, or the real ears in task 402) with the fakes on one
/// clock.
fn go(dir: &Path, heard: impl IntoIterator<Item = Heard>, opts: Run) -> Outcome {
    let Run {
        brain,
        watch,
        silent,
        mut observe,
        mut at_close,
        talking,
        playing,
        mouth: real_mouth,
    } = opts;
    let now = clock();
    let mut closed = Vec::new();
    let mut named = Vec::new();
    let mut printed: Vec<u8> = Vec::new();
    let mut mouth = FakeMouth {
        now: now.clone(),
        playing,
        ..FakeMouth::default()
    };
    let mut silence = Silent::default();
    let mut watch = FakeWatch {
        now: now.clone(),
        ..watch
    };
    let mut on_close = |p: &Path, names: &[String]| {
        at_close(p);
        closed.push(p.to_path_buf());
        named.push(names.to_vec());
    };
    let has_brain = brain.is_some();
    let mut brain = FakeBrain {
        now: now.clone(),
        ..brain.unwrap_or_default()
    };
    let ticking = now.clone();
    let flag = talking.clone();
    let seen_talking = RefCell::new(Vec::new());
    let items = heard.into_iter().inspect(|h| {
        ticking.set(ticking.get().max(at_of(h)));
        seen_talking
            .borrow_mut()
            .push((at_of(h), flag.load(Ordering::SeqCst)));
        observe(h);
    });
    run(
        items,
        Parts {
            transcripts: dir,
            brain: if has_brain {
                Some(&mut brain as &mut dyn Brain)
            } else {
                None
            },
            mouth: match real_mouth {
                Some(real) => real,
                None if silent => &mut silence,
                None => &mut mouth,
            },
            watch: &mut watch,
            out: &mut printed,
            on_close: &mut on_close,
            talking,
        },
    )
    .expect("the loop ends cleanly");
    Outcome {
        closed,
        named,
        printed: String::from_utf8(printed).unwrap(),
        mouth,
        brain,
        watch,
        talking: seen_talking.into_inner(),
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The user's lines of a transcript (the agent's replies are `- HH:MM:SS **iter:** ...`).
fn turn_lines(path: &Path) -> Vec<String> {
    read(path)
        .lines()
        .filter(|l| l.starts_with("- ") && !l.contains("**iter:**"))
        .map(String::from)
        .collect()
}

/// The words of the agent's lines of a transcript, as the transcript reader gives them.
fn reply_texts(path: &Path) -> Vec<String> {
    parse(&read(path))
        .lines
        .into_iter()
        .filter(|l| l.who == Who::Iter)
        .map(|l| l.text)
        .collect()
}

/// `text` holds each of `parts` in this order.
fn in_order(text: &str, parts: &[&str]) -> bool {
    let mut from = 0;
    for part in parts {
        match text[from..].find(part) {
            Some(i) => from += i + part.len(),
            None => return false,
        }
    }
    true
}

#[test]
fn the_clocks_are_ten_minutes_and_ten_seconds() {
    assert_eq!(CLOSE_AFTER, Duration::from_secs(600));
    assert_eq!(POLL_EVERY, Duration::from_secs(10));
}

/// V2: each turn goes to the brain as it was said (no note, nothing pending: the message is the
/// words), its reply is printed and spoken a sentence at a time. Task 347, R7: the file holds
/// both sides, each reply on one `**iter:**` line after the words it answers, stamped when it
/// came (the fake brain thinks 2 s), and the session id under the heading. Fails today: the
/// replies and the session are never written.
#[test]
fn both_sides_and_the_session_reach_the_transcript() {
    let dir = scratch("listen-words");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, "What are my tasks?")),
                (21500, turn(20000, "Start the first one.")),
            ],
            40000,
        ),
        Run::default(),
    );
    assert_eq!(
        out.brain.messages(),
        ["What are my tasks?", "Start the first one."]
    );
    assert_eq!(out.closed, [dir.join("2026-11-29/1405.md")]);
    assert_eq!(
        turn_lines(&out.closed[0]),
        [
            "- 14:05:00 What are my tasks?",
            "- 14:05:20 Start the first one."
        ]
    );
    assert_eq!(
        out.mouth.talks(),
        [reply_sentences(1), reply_sentences(2)],
        "each reply spoken as its sentences"
    );
    assert!(out.printed.contains(&reply(1)), "{}", out.printed);
    assert!(out.printed.contains(&reply(2)), "{}", out.printed);
    assert_eq!(
        read(&out.closed[0]),
        format!(
            "# 2026-11-29 14:05\n\n<!-- session: fake-1 -->\n\n\
             - 14:05:00 What are my tasks?\n\
             - 14:05:03 **iter:** {}\n\
             - 14:05:20 Start the first one.\n\
             - 14:05:23 **iter:** {}\n",
            reply(1),
            reply(2)
        )
    );
    assert_eq!(reply_texts(&out.closed[0]), [reply(1), reply(2)]);
}

/// R7: each conversation's file carries its own session (a new one after ten minutes of
/// silence), and the closing question's answer is never written as a reply.
#[test]
fn each_conversation_writes_its_own_session() {
    let dir = scratch("listen-sessions");
    let brain = FakeBrain {
        close_answer: Some("iter\n".into()),
        ..FakeBrain::default()
    };
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, "Morning words.")),
                (906_500, turn(905_000, "Afternoon words.")),
            ],
            930_000,
        ),
        Run::default().brain(Some(brain)),
    );
    assert_eq!(out.closed.len(), 2, "{:?}", out.closed);
    let first = parse(&read(&out.closed[0]));
    let second = parse(&read(&out.closed[1]));
    assert_eq!(first.session.as_deref(), Some("fake-1"));
    assert_eq!(second.session.as_deref(), Some("fake-2"));
    assert_eq!(reply_texts(&out.closed[0]), [reply(1)]);
    assert_eq!(reply_texts(&out.closed[1]), [reply(2)]);
}

/// R7: without an agent (`--no-agent`) there is no reply and no session: the file is the user's
/// lines only, as before.
#[test]
fn without_a_brain_no_session_is_written() {
    let dir = scratch("listen-no-agent-session");
    let out = go(
        &dir,
        script(vec![(1500, turn(0, "Just taking notes."))], 6000),
        Run::default().brain(None),
    );
    assert_eq!(
        read(&out.closed[0]),
        "# 2026-11-29 14:05\n\n- 14:05:00 Just taking notes.\n"
    );
}

/// V3: the line to open the session by hand is printed once per conversation, after the
/// first reply gave the id.
#[test]
fn the_inspect_line_is_printed_once_per_conversation() {
    let dir = scratch("listen-inspect");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, "one")),
                (15000, turn(14000, "two")),
                (30000, turn(29000, "three")),
            ],
            45000,
        ),
        Run::default(),
    );
    assert_eq!(out.brain.messages(), ["one", "two", "three"]);
    assert_eq!(
        out.printed.matches("claude --resume fake-1").count(),
        1,
        "{}",
        out.printed
    );
    assert!(
        out.printed.contains(&format!("cd {}", dir.display())),
        "{}",
        out.printed
    );
}

/// `--no-agent`: the turns are written and nothing is answered.
#[test]
fn without_a_brain_the_turns_are_only_written() {
    let dir = scratch("listen-no-agent");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, "Just taking notes.")),
                (4500, turn(3000, "Second line.")),
            ],
            6000,
        ),
        Run::default().brain(None),
    );
    assert_eq!(out.closed.len(), 1);
    let text = read(&out.closed[0]);
    assert!(
        text.contains("Just taking notes.") && text.contains("Second line."),
        "{text}"
    );
    assert!(out.mouth.spoken.is_empty(), "{:?}", out.mouth.spoken);
    assert!(!out.printed.contains("claude --resume"), "{}", out.printed);
    assert_eq!(
        out.named,
        [Vec::<String>::new()],
        "no agent, no names: the fallback decides"
    );
}

/// V7: ten minutes without a turn close the conversation while still listening (the ingest
/// starts then, not at Ctrl-C); the next turn opens a new file and a new session.
#[test]
fn ten_minutes_of_silence_close_the_conversation() {
    let dir = scratch("listen-split");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, "Morning words.")),
                (906_500, turn(905_000, "Afternoon words.")),
            ],
            930_000,
        ),
        Run::default(),
    );
    assert_eq!(
        out.brain.forgets, 1,
        "one new session for the second conversation"
    );
    assert_eq!(out.brain.messages(), ["Morning words.", "Afternoon words."]);
    assert!(
        out.printed.contains("claude --resume fake-1"),
        "{}",
        out.printed
    );
    assert!(
        out.printed.contains("claude --resume fake-2"),
        "{}",
        out.printed
    );
    assert_eq!(
        out.closed,
        [
            dir.join("2026-11-29/1405.md"),
            dir.join("2026-11-29/1420.md")
        ]
    );
    assert!(read(&out.closed[0]).contains("Morning words."));
    assert!(!read(&out.closed[0]).contains("Afternoon words."));
    assert!(read(&out.closed[1]).contains("Afternoon words."));
    // each conversation is asked for its projects in its own session, before it is forgotten
    assert_eq!(
        out.brain.asked_in,
        [Some("fake-1".to_string()), Some("fake-2".to_string())]
    );
}

/// Two turns more than ten minutes apart with no item between them (the reply of the first one
/// was spoken long before) are two conversations all the same.
#[test]
fn a_turn_after_ten_minutes_starts_a_new_conversation_even_without_a_quiet() {
    let dir = scratch("listen-gap");
    let mut heard = script(vec![(1500, turn(0, "First."))], 30_000);
    heard.push(turn(11 * 60_000, "Second."));
    heard.extend((6601..=7000).map(|k| quiet(k * 100)));
    let out = go(&dir, heard, Run::default());
    assert_eq!(out.closed.len(), 2, "{:?}", out.closed);
    assert_eq!(out.brain.forgets, 1);
}

/// The first close happens at the first item ten minutes after the last turn, not later: the
/// on-close callback has run before the loop takes the next item.
#[test]
fn the_close_happens_at_the_quiet_that_crosses_ten_minutes() {
    let dir = scratch("listen-close-time");
    let heard = vec![
        turn(0, "Hello."),
        quiet(599_000),
        quiet(600_000),
        quiet(601_000),
    ];
    let mut log: Vec<String> = Vec::new();
    {
        let log = std::cell::RefCell::new(&mut log);
        let mut printed = Vec::new();
        let mut mouth = FakeMouth::default();
        let mut watch = FakeWatch::new(&[&[]]);
        let mut on_close = |_: &Path, _: &[String]| log.borrow_mut().push("closed".into());
        let items = heard.into_iter().inspect(|h| {
            if let Heard::Quiet { at: when } = h {
                log.borrow_mut()
                    .push(format!("quiet {}", (*when - t0()).num_seconds()));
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
                talking: Arc::default(),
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
    let out = go(
        &dir,
        script(vec![(1500, turn(0, "Only this."))], 15_000),
        Run::default(),
    );
    assert_eq!(out.closed, [dir.join("2026-11-29/1405.md")]);

    let empty = scratch("listen-empty");
    let out = go(
        &empty,
        vec![quiet(0), quiet(30_000), quiet(900_000)],
        Run::default(),
    );
    assert!(out.closed.is_empty(), "{:?}", out.closed);
    assert!(!empty.join("2026-11-29").exists());
    assert_eq!(out.brain.forgets, 0);
}

/// A brain that fails on one turn does not end the loop: the words are kept, the user hears
/// that it failed (not a reply), the next turn is answered.
#[test]
fn a_failing_turn_is_reported_and_the_loop_goes_on() {
    let dir = scratch("listen-fail");
    let brain = FakeBrain {
        fail_on: Some("break".into()),
        ..FakeBrain::default()
    };
    let out = go(
        &dir,
        script(
            vec![(1500, turn(0, "break")), (21500, turn(20000, "and now?"))],
            40000,
        ),
        Run::default().brain(Some(brain)),
    );
    let text = read(&out.closed[0]);
    assert!(
        text.contains("break") && text.contains("and now?"),
        "{text}"
    );
    assert_eq!(out.brain.messages(), ["break", "and now?"]);
    assert_eq!(out.mouth.spoken.len(), 2, "{:?}", out.mouth.spoken);
    assert!(
        !out.mouth.spoken[0].1.join(" ").contains("R1"),
        "{:?}",
        out.mouth.spoken
    );
    assert_eq!(out.mouth.spoken[1].1, reply_sentences(2));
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
    assert_eq!(
        a.update(&labels(&["web/menu", "app/fix-it"])),
        ["app/fix-it"]
    );
}

/// The watch is asked at most every 10 s (a poll reaches tmux and the database), and a task
/// that waits through every poll is spoken once, with its name, and never written to the file.
#[test]
fn a_waiting_task_is_spoken_once_and_polled_every_ten_seconds() {
    let dir = scratch("listen-awaiting");
    let out = go(
        &dir,
        script(vec![(1500, turn(0, "Hello."))], 40_000),
        Run::default().brain(None).watch(&[&[], &["app/fix-it"]]),
    );
    let polls = out.watch.polls.len();
    assert!((4..=5).contains(&polls), "{polls} polls in 40 s");
    let spoken: Vec<_> = out
        .mouth
        .spoken
        .iter()
        .filter(|s| s.1.join(" ").contains("app/fix-it"))
        .collect();
    assert_eq!(spoken.len(), 1, "{:?}", out.mouth.spoken);
    assert!(out.printed.contains("app/fix-it"), "{}", out.printed);
    assert!(
        !read(&out.closed[0]).contains("fix-it"),
        "an announcement reached the transcript"
    );
}

// ---- V7, round 3 finding 4: the agent says which projects the conversation was about ----

/// The closing question asks for project names, one per line.
#[test]
fn the_closing_question_asks_for_the_projects_one_per_line() {
    let lower = PROJECTS_QUESTION.to_lowercase();
    assert!(lower.contains("project"), "{PROJECTS_QUESTION}");
    assert!(lower.contains("one per line"), "{PROJECTS_QUESTION}");
}

/// At close, one last turn in the same session asks for the projects; the lines of the answer
/// reach `on_close`. The question and the answer are the program's, not the user's: neither
/// reaches the transcript, and the answer is not spoken.
#[test]
fn at_close_the_agent_is_asked_for_the_projects_in_the_same_session() {
    let dir = scratch("listen-close-projects");
    let brain = FakeBrain {
        close_answer: Some("iter\ngarden\n".into()),
        ..FakeBrain::default()
    };
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, "Make a task in iter.")),
                (15000, turn(14000, "Yes.")),
            ],
            30000,
        ),
        Run::default().brain(Some(brain)),
    );
    assert_eq!(
        out.brain.asked_in,
        [Some("fake-1".to_string())],
        "asked once, in the session"
    );
    assert_eq!(out.brain.forgets, 0, "the same session, not a new one");
    assert_eq!(out.closed, [dir.join("2026-11-29/1405.md")]);
    assert_eq!(out.named, [vec!["iter".to_string(), "garden".to_string()]]);
    let text = read(&out.closed[0]);
    assert!(
        !text.contains(PROJECTS_QUESTION),
        "the question reached the transcript: {text}"
    );
    assert!(
        !text.contains("garden"),
        "the answer reached the transcript: {text}"
    );
    assert_eq!(turn_lines(&out.closed[0]).len(), 2, "{text}");
    assert!(
        !out.mouth.all().iter().any(|s| s.contains("garden")),
        "the answer was spoken: {:?}",
        out.mouth.spoken
    );
}

/// A closing turn that fails gives no names (the fallback decides) and does not fail the loop.
#[test]
fn a_failing_closing_turn_gives_no_names() {
    let dir = scratch("listen-close-fail");
    let brain = FakeBrain {
        fail_close: true,
        ..FakeBrain::default()
    };
    let out = go(
        &dir,
        script(vec![(1500, turn(0, "Hello."))], 15000),
        Run::default().brain(Some(brain)),
    );
    assert_eq!(out.brain.asked_in.len(), 1);
    assert_eq!(out.closed.len(), 1);
    assert_eq!(out.named, [Vec::<String>::new()]);
}

/// A conversation with no turn closes nothing, so nothing is asked.
#[test]
fn an_empty_conversation_asks_nothing() {
    let dir = scratch("listen-close-empty");
    let out = go(&dir, vec![quiet(0), quiet(700_000)], Run::default());
    assert!(out.brain.asked_in.is_empty(), "{:?}", out.brain.asked_in);
    assert!(out.named.is_empty());
}

// ---- Round 4 (barge-in), decision 4: the notes are the program's ----

#[test]
fn the_line_between_thrown_away_and_heard_is_five_seconds() {
    assert_eq!(HEARD_AFTER, Duration::from_secs(5));
}

/// The note for a reply thrown away (or a run stopped while thinking), word for word: a question
/// in that reply was never heard, so no words below it (re-sent ones included) answer it (check
/// of round 4, run F: a re-sent "Yes" was taken as consent to a question nobody heard).
#[test]
fn the_thrown_away_note_says_its_question_was_never_asked_and_what_ran_is_done() {
    assert_eq!(
        THROWN_AWAY,
        "[iter: the user went on speaking before hearing your reply, so a question in it was \
         never asked and nothing below answers it: ask it again. Below is everything they said. \
         What you already ran is done: do not run it again.]"
    );
}

/// The note for a reply heard in part names the sentences heard and those not heard, each list
/// joined by a space, word for word as decided.
#[test]
fn the_heard_in_part_note_names_the_heard_and_the_unheard_sentences() {
    let heard = ["You have two tasks.".to_string(), "One waits.".to_string()];
    let unheard = ["Shall I start it?".to_string()];
    assert_eq!(
        heard_in_part(&heard, &unheard),
        "[iter: the user interrupted your reply. They heard: \"You have two tasks. One waits.\". \
         They did not hear: \"Shall I start it?\". Answer what they say now, then repeat what \
         they did not hear if it still matters: a question in it was never asked and nothing \
         they said answers it.]"
    );
}

// ---- Round 4 (barge-in), decision 3: what an interruption does ----
//
// The common start: "List my tasks." begins at 0 and is handed out at 1.5 s, so the brain is
// asked at 1.5 s, thinks until 3.5 s, and the mouth speaks the four sentences of R1 from about
// 3.5 s, one every 2 s (heard: 1 by 5.5 s, 2 by 7.5 s, 3 by 9.5 s, all by 11.5 s).

const FIRST: &str = "List my tasks.";

/// Speech while the brain thinks stops the run at once (at the `Speech` item, not at the turn's
/// text); its reply is never spoken; the next message is the thrown-away note, then the first
/// words and the new ones, as one message.
#[test]
fn speech_while_thinking_cancels_the_run_and_sends_both_speeches_as_one() {
    let dir = scratch("barge-thinking");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (2500, speech(2500)),
                (4500, turn(2350, "And the web ones.")),
            ],
            20_000,
        ),
        Run::default(),
    );
    assert_eq!(out.brain.cancels, [ms(2500)], "cancelled at the speech");
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[0], FIRST);
    assert!(
        messages[1].starts_with(THROWN_AWAY),
        "the note first: {:?}",
        messages[1]
    );
    assert!(
        in_order(messages[1], &[THROWN_AWAY, FIRST, "And the web ones."]),
        "{:?}",
        messages[1]
    );
    assert!(
        !out.mouth.all().iter().any(|s| s.starts_with("R1")),
        "the cancelled reply was spoken: {:?}",
        out.mouth.spoken
    );
    assert_eq!(out.mouth.spoken[0].1, reply_sentences(2));
}

/// A turn that arrives while a reply is in flight is an interruption too, even with no `Speech`
/// item before it (one rule, no hole).
#[test]
fn a_turn_while_thinking_interrupts_even_without_its_speech_item() {
    let dir = scratch("barge-turn-only");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (2500, turn(2000, "Only the open ones.")),
            ],
            20_000,
        ),
        Run::default(),
    );
    assert_eq!(out.brain.cancels.len(), 1, "{:?}", out.brain.cancels);
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        in_order(messages[1], &[THROWN_AWAY, FIRST, "Only the open ones."]),
        "{:?}",
        messages[1]
    );
}

/// Speech 3 s into the spoken reply (under [`HEARD_AFTER`]) stops the mouth as soon as its words
/// are not the reply's (task 402: at the `Words`, a second after the speech began), throws the
/// reply away and does the same as while thinking.
#[test]
fn speech_three_seconds_into_the_reply_stops_it_and_throws_it_away() {
    let dir = scratch("barge-early");
    let out = go(
        &dir,
        script(
            barge(6600, "Only the open ones.", 8500, "Only the open ones."),
            25_000,
        ),
        Run::default(),
    );
    assert_eq!(out.mouth.spoken[0].1, reply_sentences(1));
    assert_eq!(
        out.mouth.stops.first().map(|s| s.0),
        Some(ms(7600)),
        "the mouth is stopped at the foreign words: {:?}",
        out.mouth.stops
    );
    assert!(out.brain.cancels.is_empty(), "{:?}", out.brain.cancels);
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        in_order(messages[1], &[THROWN_AWAY, FIRST, "Only the open ones."]),
        "{:?}",
        messages[1]
    );
    assert_eq!(
        out.mouth.spoken.len(),
        2,
        "R1 once, then R2: {:?}",
        out.mouth.spoken
    );
    assert_eq!(out.mouth.spoken[1].1, reply_sentences(2));
}

/// Speech 6.5 s into the spoken reply (over [`HEARD_AFTER`]) stops the mouth at its foreign words
/// (task 402) but the reply stands: the next message is the heard/unheard note (three sentences
/// heard, the cut fourth not) and only the new words; the first words are not sent again.
#[test]
fn speech_six_seconds_into_the_reply_keeps_it_and_says_what_was_heard() {
    let dir = scratch("barge-late");
    let out = go(
        &dir,
        script(
            barge(10_100, "Yes, the second.", 12_000, "Yes, the second."),
            30_000,
        ),
        Run::default(),
    );
    assert_eq!(out.mouth.stops.first().map(|s| s.0), Some(ms(11_100)));
    let r1 = reply_sentences(1);
    let note = heard_in_part(&r1[..3], &r1[3..]);
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[1].starts_with(&note),
        "expected the note {note:?} first: {:?}",
        messages[1]
    );
    assert!(
        messages[1].contains("Yes, the second."),
        "{:?}",
        messages[1]
    );
    assert!(
        !messages[1].contains(FIRST),
        "the words already answered were sent again: {:?}",
        messages[1]
    );
    assert!(!messages[1].contains(THROWN_AWAY), "{:?}", messages[1]);
}

/// Speech after the reply was fully spoken sends the new words with no note at all.
#[test]
fn speech_after_the_reply_ended_sends_no_note() {
    let dir = scratch("barge-after");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (13_000, speech(13_000)),
                (15_000, turn(12_850, "Thanks.")),
            ],
            30_000,
        ),
        Run::default(),
    );
    assert_eq!(out.brain.messages(), [FIRST, "Thanks."]);
}

/// The transcript has each speech once, as it was heard, with its own time; no note. Task 347,
/// R7: a reply is written when it came, as it is printed, so the one cancelled while thinking is
/// never written; every reply that is written is an `**iter:**` line.
#[test]
fn an_interrupted_conversation_writes_each_speech_once_and_nothing_else() {
    for (tag, interrupt) in [("think", 2500), ("early", 6600), ("late", 10_100)] {
        let dir = scratch(&format!("barge-transcript-{tag}"));
        // task 402: while iter talks the ears give the words a second in, and they interrupt
        let out = go(
            &dir,
            script(
                barge(
                    interrupt,
                    "And the web ones.",
                    interrupt + 2000,
                    "And the web ones.",
                ),
                30_000,
            ),
            Run::default(),
        );
        let lines = turn_lines(&out.closed[0]);
        let second = format!(
            "- {} And the web ones.",
            ms(interrupt - 150).format("%H:%M:%S")
        );
        assert_eq!(
            lines,
            ["- 14:05:00 List my tasks.".to_string(), second],
            "{tag}"
        );
        let text = read(&out.closed[0]);
        assert!(
            !text.contains("[iter"),
            "{tag}: a note reached the file: {text}"
        );
        for l in text
            .lines()
            .filter(|l| l.contains("R1") || l.contains("R2"))
        {
            assert!(l.contains("**iter:**"), "{tag}: a reply not marked: {text}");
        }
        let replies = reply_texts(&out.closed[0]);
        match tag {
            "think" => assert_eq!(replies, [reply(2)], "{tag}: {text}"),
            _ => assert_eq!(replies, [reply(1), reply(2)], "{tag}: {text}"),
        }
    }
}

/// Task 442, R4: after the user's words stopped the reply (a "Stop." over it, cut early: thrown
/// away), a turn with no words leaves iter stopped: the reply is not spoken again and nothing is
/// sent. The user's next turn carries the thrown-away note, the first words and the new ones.
/// Fails today: the wordless turn speaks the reply again from its start.
#[test]
fn a_wordless_turn_after_words_stopped_the_reply_leaves_iter_stopped() {
    let dir = scratch("barge-stop-early");
    let mut events = barge(6600, "Stop.", 8500, "");
    events.extend([
        (12_000, speech(12_000)),
        (14_000, turn(11_850, "The other project.")),
    ]);
    let out = go(&dir, script(events, 30_000), Run::default());
    assert_eq!(out.mouth.stops.first().map(|s| s.0), Some(ms(7600)));
    assert_eq!(
        out.mouth.talks(),
        [reply_sentences(1), reply_sentences(2)],
        "R1 once, never resumed, then the reply to the next turn"
    );
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        in_order(messages[1], &[THROWN_AWAY, FIRST, "The other project."]),
        "{:?}",
        messages[1]
    );
    assert_eq!(
        turn_lines(&out.closed[0]).len(),
        2,
        "the wordless turn is not written"
    );
}

/// Task 442, R4, a reply heard in part (stopped over 5 s in): a wordless turn does not speak the
/// unheard rest; the next turn carries the heard/unheard note. Fails today: the rest is spoken.
#[test]
fn a_wordless_turn_after_words_stopped_a_reply_heard_in_part_leaves_iter_stopped() {
    let dir = scratch("barge-stop-late");
    let mut events = barge(10_100, "Stop.", 12_000, "");
    events.extend([
        (15_000, speech(15_000)),
        (17_000, turn(14_850, "The other project.")),
    ]);
    let out = go(&dir, script(events, 30_000), Run::default());
    let r1 = reply_sentences(1);
    assert_eq!(out.mouth.talks(), [r1.clone(), reply_sentences(2)]);
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[1].starts_with(&heard_in_part(&r1[..3], &r1[3..])),
        "{:?}",
        messages[1]
    );
    assert!(
        messages[1].ends_with("The other project."),
        "{:?}",
        messages[1]
    );
}

/// Task 442, R4a: after a lone "stop" left iter stopped, a later wordless turn (a cough, a door)
/// does not take the cut: the reply is not said again, and the cut's note waits for the next
/// turn with words. Fails today: the cough takes `stopped` and speaks R1 again.
#[test]
fn a_cough_after_a_lone_stop_does_not_say_the_reply_again() {
    let dir = scratch("barge-stop-cough");
    let mut events = barge(6600, "Stop.", 8500, "");
    events.extend([
        (11_000, speech(11_000)),
        (12_500, turn(10_850, "")),
        (21_000, speech(21_000)),
        (23_000, turn(20_850, "The other project.")),
    ]);
    let out = go(&dir, script(events, 40_000), Run::default());
    assert_eq!(
        out.mouth.talks(),
        [reply_sentences(1), reply_sentences(2)],
        "R1 once, not said again after the cough, then the reply to the next turn"
    );
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        in_order(messages[1], &[THROWN_AWAY, FIRST, "The other project."]),
        "the note waits for the turn with words: {:?}",
        messages[1]
    );
}

/// Task 442, R4b: the cut a lone "stop" left is forgotten when the conversation closes, so its
/// note never reaches the fresh session of the next one. Fails today: `stopped` outlives the
/// close and the first message of the next conversation starts with the note.
#[test]
fn a_lone_stop_is_forgotten_when_the_conversation_closes() {
    let dir = scratch("barge-stop-close");
    let mut events = barge(6600, "Stop.", 8500, "");
    events.extend([
        (700_000, speech(700_000)),
        (702_000, turn(699_850, "The other project.")),
    ]);
    let out = go(&dir, script(events, 720_000), Run::default());
    assert_eq!(out.closed.len(), 2, "{:?}", out.closed);
    let messages = out.brain.messages();
    assert_eq!(
        messages.last().copied(),
        Some("The other project."),
        "{messages:?}"
    );
}

/// After the brain was stopped while thinking, a wordless turn sends the same message again.
#[test]
fn a_wordless_turn_after_a_cancelled_run_sends_the_same_message_again() {
    let dir = scratch("barge-cough-thinking");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (2500, speech(2500)),
                (4500, turn(2350, "")),
            ],
            20_000,
        ),
        Run::default(),
    );
    assert_eq!(out.brain.cancels.len(), 1);
    assert_eq!(out.brain.messages(), [FIRST, FIRST]);
    assert_eq!(out.mouth.spoken[0].1, reply_sentences(2));
}

/// `--quiet`: a printed reply is accepted at once, so speech 1 s after it is a new turn with no
/// note, and the first words are not sent again.
#[test]
fn with_quiet_a_printed_reply_is_accepted_at_once() {
    let dir = scratch("barge-quiet");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (4600, speech(4600)),
                (6500, turn(4450, "More.")),
            ],
            15_000,
        ),
        Run {
            silent: true,
            ..Run::default()
        },
    );
    assert!(out.printed.contains(&reply(1)), "{}", out.printed);
    assert_eq!(out.brain.messages(), [FIRST, "More."]);
}

/// Decision 10: the awaiting poll runs only when nothing is in flight. Here a task starts waiting
/// while the reply is thought and spoken (1.5 s to 11.5 s): the watch is not asked meanwhile, and
/// the announcement comes after the reply, never over it (the reply is not stopped).
#[test]
fn no_awaiting_announcement_while_a_reply_is_in_flight() {
    let dir = scratch("barge-awaiting");
    let out = go(
        &dir,
        script(vec![(1500, turn(0, FIRST))], 30_000),
        Run::default().watch(&[&[], &["app/fix-it"]]),
    );
    let busy = (ms(1500), ms(11_500));
    let during: Vec<_> = out
        .watch
        .polls
        .iter()
        .filter(|p| **p > busy.0 && **p < busy.1)
        .collect();
    assert!(during.is_empty(), "polled while in flight at {during:?}");
    let spoken = &out.mouth.spoken;
    assert_eq!(spoken.len(), 2, "{spoken:?}");
    assert!(
        out.mouth.stops.iter().all(|s| s.0 > spoken[1].0),
        "the reply was stopped: {:?}",
        out.mouth.stops
    );
    assert_eq!(spoken[0].1, reply_sentences(1));
    assert!(spoken[1].1.join(" ").contains("app/fix-it"), "{spoken:?}");
    assert!(spoken[1].0 >= busy.1, "announced at {}", spoken[1].0);
}

/// Nor while the user is speaking (between the `Speech` and its turn): an announcement never
/// talks over the user.
#[test]
fn no_awaiting_announcement_while_the_user_speaks() {
    let dir = scratch("barge-awaiting-speaking");
    let out = go(
        &dir,
        script(
            vec![
                (9_950, speech(9_950)),
                (14_000, turn(9_800, "Hm, let me think.")),
            ],
            14_000,
        ),
        Run::default().brain(None).watch(&[&[], &["app/fix-it"]]),
    );
    let during: Vec<_> = out
        .watch
        .polls
        .iter()
        .filter(|p| **p > ms(9_950) && **p < ms(14_000))
        .collect();
    assert!(
        during.is_empty(),
        "polled while the user spoke at {during:?}"
    );
}

/// Decision 9: at the end of the input a reply still being thought is waited for and printed,
/// nothing more is spoken, and the conversation closes as before (the closing question asked).
#[test]
fn at_the_end_of_the_input_the_running_reply_is_waited_for_and_printed() {
    let dir = scratch("barge-end");
    let brain = FakeBrain {
        close_answer: Some("iter\n".into()),
        ..FakeBrain::default()
    };
    let out = go(
        &dir,
        script(vec![(1500, turn(0, FIRST))], 2000),
        Run::default().brain(Some(brain)),
    );
    assert!(out.brain.waits >= 1);
    assert!(out.printed.contains(&reply(1)), "{}", out.printed);
    assert!(
        !out.mouth.all().iter().any(|s| s.starts_with("R1")),
        "spoken after the end: {:?}",
        out.mouth.spoken
    );
    assert_eq!(out.brain.asked_in, [Some("fake-1".to_string())]);
    assert_eq!(out.named, [vec!["iter".to_string()]]);
}

// ---- Task 347, R8: a turn typed on the web joins the loop ----

/// R8: while `iter listen` runs, the web leaves a typed turn in `<transcripts>/inbox/`. The ears'
/// stream, merged with the inbox (`with_inbox`), hands it to the loop as a turn of the user's at
/// the time it was found: it is written, sent to the same session and its reply spoken, and the
/// file is taken once. Fails today: there is no inbox.
#[test]
fn a_typed_turn_in_the_inbox_is_a_turn_of_the_loop() {
    let dir = scratch("listen-inbox");
    let web = dir.clone();
    let heard = script(vec![(1500, turn(0, "Hello."))], 30_000)
        .into_iter()
        .inspect(move |h| {
            if matches!(h, Heard::Quiet { at } if *at == ms(10_000)) {
                inbox::put(&web, "Typed words.").unwrap();
            }
        });
    let merged: Vec<Heard> = with_inbox(heard, &dir).collect();
    let out = go(&dir, merged, Run::default());
    assert_eq!(out.brain.messages(), ["Hello.", "Typed words."]);
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:00 Hello.", "- 14:05:10 Typed words."]
    );
    assert_eq!(out.closed.len(), 1, "the same conversation");
    assert!(
        out.mouth.spoken.iter().any(|s| s.1 == reply_sentences(2)),
        "the typed turn's reply is spoken: {:?}",
        out.mouth.spoken
    );
    assert!(out.printed.contains("you: Typed words."), "{}", out.printed);
    assert!(
        inbox::take(&dir).is_empty(),
        "the typed turn was taken once"
    );
}

/// R8: the merge only adds the typed turns: with an empty inbox the stream is the ears' own,
/// item for item.
#[test]
fn an_empty_inbox_leaves_the_stream_as_it_was() {
    let dir = scratch("listen-inbox-empty");
    let heard = script(vec![(1500, turn(0, "Hello."))], 3_000);
    let count = heard.len();
    let merged: Vec<Heard> = with_inbox(heard, &dir).collect();
    assert_eq!(merged.len(), count);
    assert!(matches!(&merged[15], Heard::Turn { text, .. } if text == "Hello."));
}

// ---- task 351, R8: the state file --------------------------------------------------------------

/// The word in the state file `file`, `"none"` when there is none.
fn state_word(file: &Path) -> String {
    std::fs::read_to_string(file)
        .map(|t| t.trim().to_string())
        .unwrap_or_else(|_| "none".into())
}

/// Runs the loop and reads `<dir>/listen.state` as each item reaches it: the states seen, as
/// `(ms of the item, the file's word or "none")`, one entry per change.
fn states_seen(
    dir: &Path,
    heard: Vec<Heard>,
    brain: Option<FakeBrain>,
    watch: FakeWatch,
) -> (Vec<(i64, String)>, Outcome) {
    let file = dir.join("listen.state");
    let mut seen: Vec<(i64, String)> = Vec::new();
    let observe = |h: &Heard| {
        let word = state_word(&file);
        if seen.last().is_none_or(|(_, w)| *w != word) {
            seen.push(((at_of(h) - t0()).num_milliseconds(), word));
        }
    };
    let run = Run {
        brain,
        watch,
        ..Run::default()
    };
    let out = go(dir, heard, run.observe(observe));
    (seen, out)
}

/// The words of `seen` from the first one written (a file not there yet at the start is no
/// change).
fn words(seen: &[(i64, String)]) -> Vec<&str> {
    seen.iter()
        .map(|(_, w)| w.as_str())
        .skip_while(|w| *w == "none")
        .collect()
}

/// The ms at which `word` was first seen after `after` ms.
fn first(seen: &[(i64, String)], word: &str, after: i64) -> Option<i64> {
    seen.iter()
        .find(|(at, w)| *at >= after && w == word)
        .map(|(at, _)| *at)
}

/// R8: across a turn the state file goes listening (or not there yet) → thinking while the brain
/// thinks (from 1.5 s, 2 s of item time) → talking while the reply is spoken (from 3.5 s, four
/// sentences of 2 s) → listening; it is never removed while the loop runs, and it is gone once
/// the loop ended. Fails today: nothing writes it.
#[test]
fn the_state_file_follows_a_turn_and_goes_at_the_end() {
    let dir = scratch("state-turn");
    let (seen, _) = states_seen(
        &dir,
        script(vec![(1500, turn(0, "What are my tasks?"))], 30_000),
        Some(FakeBrain::default()),
        FakeWatch::new(&[&[]]),
    );
    let w = words(&seen);
    assert!(!w.is_empty(), "the state file was never written: {seen:?}");
    let from = usize::from(w[0] == "listening");
    assert_eq!(
        w.get(from..from + 3),
        Some(&["thinking", "talking", "listening"][..]),
        "listening, thinking, talking, listening: {seen:?}"
    );
    assert!(
        !w.contains(&"none"),
        "the state file went away while the loop ran: {seen:?}"
    );
    let thinking = first(&seen, "thinking", 0).expect("thinking");
    let talking = first(&seen, "talking", thinking).expect("talking");
    let listening = first(&seen, "listening", talking).expect("listening again");
    assert!(
        (1500..3500).contains(&thinking),
        "thinking from the turn (1.5 s): {seen:?}"
    );
    assert!(
        (3500..5000).contains(&talking),
        "talking once the reply came (3.5 s): {seen:?}"
    );
    assert!(
        listening >= 11_500,
        "listening once the reply was spoken (11.5 s): {seen:?}"
    );
    assert!(
        !dir.join("listen.state").exists(),
        "the state file outlived the loop"
    );
}

/// R8: an announcement of a waiting task is talking too (Announcing), then listening; with no
/// brain nothing is ever thinking. Fails today: nothing writes the state file.
#[test]
fn an_announcement_is_talking_in_the_state_file() {
    let dir = scratch("state-announce");
    let (seen, out) = states_seen(
        &dir,
        script(vec![], 40_000),
        None,
        FakeWatch::new(&[&[], &["app/fix-it"]]),
    );
    assert!(
        out.mouth
            .spoken
            .iter()
            .any(|s| s.1.join(" ").contains("app/fix-it")),
        "the waiting task was announced: {:?}",
        out.mouth.spoken
    );
    let w = words(&seen);
    let talking = first(&seen, "talking", 0)
        .unwrap_or_else(|| panic!("never talking while announcing: {seen:?}"));
    assert!(
        first(&seen, "listening", talking).is_some(),
        "listening after the announcement: {seen:?}"
    );
    assert!(!w.contains(&"thinking"), "thinking with no brain: {seen:?}");
    assert!(
        !dir.join("listen.state").exists(),
        "the state file outlived the loop"
    );
}

// ---- task 351, R30: pausing the whole loop -------------------------------------------------------

/// The flag the web's pause writes (`POST /voice/listen/pause`) and its resume removes.
fn paused_flag(dir: &Path) -> PathBuf {
    dir.join("listen.paused")
}

/// What a run with pauses saw: the states of `listen.state` (as [`states_seen`]), and the
/// transcripts' text at the ms of `peek`, if given.
struct PausedRun {
    seen: Vec<(i64, String)>,
    peeked: Option<String>,
    out: Outcome,
}

/// The transcripts written under `dir` (`<day>/<name>.md`), their text joined.
fn transcripts_text(dir: &Path) -> String {
    let mut text = String::new();
    for day in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !day.path().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(day.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if file.path().extension().is_some_and(|e| e == "md") {
                text.push_str(&std::fs::read_to_string(file.path()).unwrap_or_default());
            }
        }
    }
    text
}

/// Runs the loop with the pause flag toggled as the items pass: each `(ms, on)` of `toggles`
/// creates (`on`) or removes the flag just before the first item at or after `ms` reaches the
/// loop, as the web does between two items. `peek` reads the transcripts at that ms.
fn run_paused(
    dir: &Path,
    heard: Vec<Heard>,
    brain: Option<FakeBrain>,
    toggles: &[(i64, bool)],
    peek: Option<i64>,
) -> PausedRun {
    std::fs::create_dir_all(dir).unwrap();
    let file = dir.join("listen.state");
    let flag = paused_flag(dir);
    let mut toggles = toggles.to_vec();
    toggles.sort_by_key(|(at, _)| *at);
    let mut toggles = toggles.into_iter().peekable();
    let mut seen: Vec<(i64, String)> = Vec::new();
    let mut peeked = None;
    let observe = |h: &Heard| {
        let at = (at_of(h) - t0()).num_milliseconds();
        let word = state_word(&file);
        if seen.last().is_none_or(|(_, w)| *w != word) {
            seen.push((at, word));
        }
        if peek.is_some_and(|p| at >= p) && peeked.is_none() {
            peeked = Some(transcripts_text(dir));
        }
        while toggles.peek().is_some_and(|(t, _)| *t <= at) {
            let (_, on) = toggles.next().unwrap();
            if on {
                std::fs::write(&flag, "").unwrap();
            } else {
                let _ = std::fs::remove_file(&flag);
            }
        }
    };
    let out = go(dir, heard, Run::default().brain(brain).observe(observe));
    PausedRun { seen, peeked, out }
}

/// R30: while `listen.paused` is there the loop hears nothing: speech and turns are dropped (no
/// interruption, nothing written, nothing asked), `listen.state` says `paused`, and when the loop
/// ends the flag is gone with the state file (the next loop does not start paused). Fails today:
/// the loop does not know the flag.
#[test]
fn a_paused_loop_hears_nothing() {
    let dir = scratch("paused-deaf");
    let run = run_paused(
        &dir,
        script(
            vec![(500, speech(500)), (1500, turn(0, "What are my tasks?"))],
            10_000,
        ),
        Some(FakeBrain::default()),
        &[(0, true)],
        None,
    );
    assert!(
        run.out.brain.asked.is_empty(),
        "a paused loop asked the agent: {:?}",
        run.out.brain.messages()
    );
    assert!(
        transcripts_text(&dir).is_empty() && run.out.closed.is_empty(),
        "a paused loop wrote what it heard: {}",
        transcripts_text(&dir)
    );
    assert!(
        words(&run.seen).contains(&"paused"),
        "listen.state never said paused: {:?}",
        run.seen
    );
    assert!(
        !words(&run.seen).contains(&"thinking"),
        "thinking while paused: {:?}",
        run.seen
    );
    assert!(
        !paused_flag(&dir).exists(),
        "the pause flag outlived the loop"
    );
    assert!(
        !dir.join("listen.state").exists(),
        "the state file outlived the loop"
    );
}

/// R30: a pause while a reply is spoken stops the mouth at once and keeps what was not spoken; it
/// is no interruption (the agent is not told, nothing is thrown away). The state is `paused`
/// until the resume, which speaks the unspoken sentences, then `talking`, then `listening` once
/// they are spoken. The reply comes at 3.5 s (four sentences of 2 s); the pause is at 6 s, the
/// resume at 9 s. Fails today: the pause is not heard and the reply is spoken whole at once.
#[test]
fn a_pause_stops_the_mouth_and_the_resume_speaks_the_rest() {
    let dir = scratch("paused-mouth");
    let run = run_paused(
        &dir,
        script(vec![(1500, turn(0, "What are my tasks?"))], 30_000),
        Some(FakeBrain::default()),
        &[(6000, true), (9000, false)],
        None,
    );
    let at = |t: NaiveDateTime| (t - t0()).num_milliseconds();
    let stop = run
        .out
        .mouth
        .stops
        .iter()
        .find(|(t, _)| (6000..6500).contains(&at(*t)))
        .unwrap_or_else(|| {
            panic!(
                "the pause at 6 s did not stop the mouth: stops {:?}",
                run.out.mouth.stops
            )
        });
    let done = stop.1;
    let all = reply_sentences(1);
    assert!(
        done < all.len(),
        "the reply was done before the pause: {done}"
    );
    let speaks: Vec<(i64, Vec<String>)> = run
        .out
        .mouth
        .spoken
        .iter()
        .map(|(t, s)| (at(*t), s.clone()))
        .collect();
    assert!(
        !speaks.iter().any(|(t, _)| (6000..9000).contains(t)),
        "the mouth spoke while paused: {speaks:?}"
    );
    let resumed = speaks
        .iter()
        .find(|(t, _)| (9000..9500).contains(t))
        .unwrap_or_else(|| panic!("the resume at 9 s spoke nothing: {speaks:?}"));
    assert_eq!(
        resumed.1,
        all[done..].to_vec(),
        "the resume does not speak the unspoken rest of the reply"
    );
    assert_eq!(
        run.out.brain.messages().len(),
        1,
        "the pause was taken for an interruption: {:?}",
        run.out.brain.messages()
    );
    let paused = first(&run.seen, "paused", 6000)
        .unwrap_or_else(|| panic!("listen.state never said paused: {:?}", run.seen));
    assert!(paused < 6500, "paused only at {paused} ms: {:?}", run.seen);
    let talking = first(&run.seen, "talking", 9000)
        .unwrap_or_else(|| panic!("not talking after the resume: {:?}", run.seen));
    assert!(
        talking < 9500,
        "talking only at {talking} ms: {:?}",
        run.seen
    );
    assert!(
        first(&run.seen, "listening", talking).is_some(),
        "listening once the rest was spoken: {:?}",
        run.seen
    );
}

/// R30: a reply that comes while paused is written to the transcript at once (the web shows it)
/// and spoken whole only after the resume. Paused at 2 s while the agent thinks (its reply comes
/// at 3.5 s), resumed at 8 s. Fails today: the reply is spoken at 3.5 s.
#[test]
fn a_reply_that_comes_while_paused_is_written_then_spoken_after_the_resume() {
    let dir = scratch("paused-reply");
    let run = run_paused(
        &dir,
        script(vec![(1500, turn(0, "What are my tasks?"))], 30_000),
        Some(FakeBrain::default()),
        &[(2000, true), (8000, false)],
        Some(6000),
    );
    let peeked = run.peeked.clone().unwrap_or_default();
    assert!(
        peeked.contains("R1 one."),
        "the reply that came while paused was not written by 6 s: {peeked}"
    );
    let at = |t: NaiveDateTime| (t - t0()).num_milliseconds();
    let speaks: Vec<(i64, Vec<String>)> = run
        .out
        .mouth
        .spoken
        .iter()
        .map(|(t, s)| (at(*t), s.clone()))
        .collect();
    assert!(
        !speaks.iter().any(|(t, _)| *t < 8000),
        "the reply was spoken while paused: {speaks:?}"
    );
    let resumed = speaks
        .iter()
        .find(|(t, _)| (8000..8500).contains(t))
        .unwrap_or_else(|| panic!("the resume at 8 s spoke nothing: {speaks:?}"));
    assert_eq!(
        resumed.1,
        reply_sentences(1),
        "the held reply is spoken whole"
    );
    assert!(
        first(&run.seen, "paused", 2000).is_some_and(|t| t < 2500),
        "paused at 2 s: {:?}",
        run.seen
    );
    assert!(
        !paused_flag(&dir).exists(),
        "the pause flag outlived the loop"
    );
}

// ---- task 358, round 3 (R27): the closing ingest is `ingesting` in the state file ---------------

/// Runs the loop and reads `<dir>/listen.state` as each item reaches it (as [`states_seen`]) and
/// as each conversation is handed to its closing ingest (`on_close`): the word at each close
/// (`"none"` when there is no file), the states seen, what the run left.
fn states_at_close(
    dir: &Path,
    heard: Vec<Heard>,
    brain: Option<FakeBrain>,
) -> (Vec<String>, Vec<(i64, String)>, Outcome) {
    let file = dir.join("listen.state");
    let word = || state_word(&file);
    let mut seen: Vec<(i64, String)> = Vec::new();
    let mut at_close: Vec<String> = Vec::new();
    let run = Run {
        at_close: Box::new(|_| at_close.push(word())),
        ..Run::default().brain(brain)
    };
    let out = go(
        dir,
        heard,
        run.observe(|h| {
            let w = word();
            if seen.last().is_none_or(|(_, last)| *last != w) {
                seen.push(((at_of(h) - t0()).num_milliseconds(), w));
            }
        }),
    );
    (at_close, seen, out)
}

/// R27 (task 358, round 3): a conversation closed by ten minutes of silence is handed to its
/// wiki ingest while `listen.state` says `ingesting` (the chat's mic mode shows "Ingesting"); once
/// the ingest is under way the loop listens again (`listening` before the input ends). Fails
/// today: the state file says `listening` during the close.
#[test]
fn the_closing_ingest_is_ingesting_then_it_listens_again() {
    let dir = scratch("state-ingest");
    let (at_close, seen, out) = states_at_close(
        &dir,
        script(vec![(1500, turn(0, "What are my tasks?"))], 640_000),
        Some(FakeBrain::default()),
    );
    assert_eq!(
        out.closed.len(),
        1,
        "the conversation closed after ten minutes of silence: {:?}",
        out.closed
    );
    assert_eq!(
        at_close,
        ["ingesting"],
        "listen.state while the closing ingest runs: {at_close:?} (seen {seen:?})"
    );
    let last = seen
        .iter()
        .rev()
        .map(|(_, w)| w.as_str())
        .find(|w| *w != "none");
    assert_eq!(
        last,
        Some("listening"),
        "after the closing ingest the loop listens again: {seen:?}"
    );
}

/// R27: the conversation in progress when the input ends (a stop: the loop's Ctrl-C) is handed to
/// its ingest while `listen.state` says `ingesting` too, and the file is gone once the loop
/// ended. Fails today: the state file is removed before the close.
#[test]
fn the_last_closing_ingest_is_ingesting_too() {
    let dir = scratch("state-ingest-end");
    let (at_close, seen, out) = states_at_close(
        &dir,
        script(vec![(1500, turn(0, "What are my tasks?"))], 30_000),
        Some(FakeBrain::default()),
    );
    assert_eq!(out.closed.len(), 1, "closed at the end: {:?}", out.closed);
    assert_eq!(
        at_close,
        ["ingesting"],
        "listen.state while the last closing ingest runs: {at_close:?} (seen {seen:?})"
    );
    assert!(
        !dir.join("listen.state").exists(),
        "the state file outlived the loop"
    );
}

// ---- Task 402: on loudspeakers iter's own voice never interrupts it nor becomes a turn ----
//
// The ears hear iter's `say`. While iter talks (a reply or an announcement) and for `ECHO_TAIL`
// (1 s) after, speech beginning does not stop the mouth; the ears then give the open turn's
// words every second (`Heard::Words`) and the loop interrupts only when they are not echo of
// what is being spoken (`echo::is_echo`). A finished turn whose speech began while iter talked
// and whose text is only echo is dropped. `Parts` gains `talking: Arc<AtomicBool>`, the flag the
// loop sets while it talks (+ the tail, on the items' clock) and the ears read.
//
// The timeline of the fakes: FIRST delivered at 1.5 s, the reply R1 spoken from 3.5 s, one
// sentence every 2 s, ended at 11.5 s.

/// R1: speech that begins over the reply does not stop it (it may be iter's own voice): the
/// reply is spoken to its end and nothing more is sent. Fails today: the `Speech` stops the
/// mouth at once.
#[test]
fn speech_over_the_reply_does_not_stop_it() {
    let dir = scratch("echo-speech");
    let out = go(
        &dir,
        script(vec![(1500, turn(0, FIRST)), (5000, speech(5000))], 20_000),
        Run::default(),
    );
    assert!(
        out.mouth.stops.is_empty(),
        "the reply was stopped: {:?}",
        out.mouth.stops
    );
    assert_eq!(out.mouth.all(), reply_sentences(1));
    assert_eq!(out.brain.messages(), [FIRST]);
}

/// R3: words that are echo of the reply (whisper's case and punctuation) do not stop it; words
/// that are not stop it at once, and the cut is today's (under 5 s: thrown away, so the note and
/// both turns go as one message).
#[test]
fn echo_words_do_not_stop_the_reply_and_foreign_words_do() {
    let dir = scratch("echo-words");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (3700, speech(3700)),
                (4700, said_words(4700, "R1 one.")),
                (5700, said_words(5700, "r1 one, r1 two")),
                (6700, said_words(6700, "R1 two. Stop, open the calendar.")),
                (8000, turn(3600, "R1 one. R1 two. Stop, open the calendar.")),
            ],
            25_000,
        ),
        Run::default(),
    );
    assert_eq!(
        out.mouth.stops.first().map(|s| s.0),
        Some(ms(6700)),
        "stopped at the foreign words, not before: {:?}",
        out.mouth.stops
    );
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        in_order(messages[1], &[THROWN_AWAY, FIRST, "open the calendar"]),
        "{:?}",
        messages[1]
    );
}

/// R3, later in the reply: foreign words over 5 s in keep the reply and say what was heard.
#[test]
fn foreign_words_late_in_the_reply_say_what_was_heard() {
    let dir = scratch("echo-words-late");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (9_000, speech(9_000)),
                (10_000, said_words(10_000, "R1 four.")),
                (11_000, said_words(11_000, "Yes, the second please.")),
                (12_500, turn(8_900, "Yes, the second please.")),
            ],
            30_000,
        ),
        Run::default(),
    );
    assert_eq!(out.mouth.stops.first().map(|s| s.0), Some(ms(11_000)));
    let r1 = reply_sentences(1);
    let note = heard_in_part(&r1[..3], &r1[3..]);
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages[1].starts_with(&note), "{:?}", messages[1]);
    assert!(messages[1].contains("Yes, the second please."));
}

/// R5: the whole reply heard back as a turn (its speech began while iter talked, its text comes
/// after the join) is dropped: not written, not printed, not sent, nothing cut. Fails today: it
/// stops the reply and becomes the user's turn (iter answers itself).
#[test]
fn a_turn_of_pure_echo_is_dropped() {
    let dir = scratch("echo-turn");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (3700, speech(3700)),
                (4700, said_words(4700, "R1 one.")),
                (6700, said_words(6700, "r1 one r1 two")),
                (8700, said_words(8700, "R1 two, R1 three.")),
                (10_700, said_words(10_700, "R1 three. R1 four.")),
                (14_000, turn(3600, "r1 one, r1 two, r1 three, r1 four.")),
            ],
            25_000,
        ),
        Run::default(),
    );
    assert!(out.mouth.stops.is_empty(), "{:?}", out.mouth.stops);
    assert_eq!(out.mouth.all(), reply_sentences(1));
    assert_eq!(out.brain.messages(), [FIRST], "the echo was sent");
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:00 List my tasks."],
        "the echo was written as the user's"
    );
    assert!(
        !out.printed.contains("you: r1"),
        "the echo was printed as the user's: {}",
        out.printed
    );
}

/// R5: a short "Stop." over the reply (under a second: no words came before its turn) is not
/// echo: the turn interrupts as today, is written and sent with the thrown-away note.
#[test]
fn a_short_foreign_turn_over_the_reply_interrupts_as_today() {
    let dir = scratch("echo-stop");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (5000, speech(5000)),
                (7400, turn(4850, "Stop.")),
            ],
            25_000,
        ),
        Run::default(),
    );
    // The script hands the loop the "Stop." turn before its 7.4 s tick, so the loop's
    // clock still reads the last tick, 7.3 s, when it interrupts.
    assert_eq!(
        out.mouth.stops.first().map(|s| s.0),
        Some(ms(7300)),
        "{:?}",
        out.mouth.stops
    );
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        in_order(messages[1], &[THROWN_AWAY, FIRST, "Stop."]),
        "{:?}",
        messages[1]
    );
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:00 List my tasks.", "- 14:05:04 Stop."]
    );
}

/// R5: a cough over the reply (speech, then a turn with no words) cuts nothing: the reply goes
/// on to its end, once, and nothing is sent or written.
#[test]
fn a_cough_over_the_reply_cuts_nothing() {
    let dir = scratch("echo-cough");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (6600, speech(6600)),
                (8500, turn(6450, "")),
            ],
            25_000,
        ),
        Run::default(),
    );
    assert!(out.mouth.stops.is_empty(), "{:?}", out.mouth.stops);
    assert_eq!(out.mouth.spoken.len(), 1, "{:?}", out.mouth.spoken);
    assert_eq!(out.brain.messages(), [FIRST]);
    assert_eq!(turn_lines(&out.closed[0]).len(), 1);
}

/// R1 tail: speech beginning 0.5 s after the reply ended is still taken for its echo (the room,
/// `say` ending after the mouth counted it): the last sentence heard back is dropped.
#[test]
fn echo_in_the_tail_after_the_reply_is_dropped() {
    let dir = scratch("echo-tail");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (12_000, speech(12_000)),
                (14_500, turn(11_900, "R1 four.")),
            ],
            25_000,
        ),
        Run::default(),
    );
    assert_eq!(out.brain.messages(), [FIRST], "the tail's echo was sent");
    assert_eq!(turn_lines(&out.closed[0]), ["- 14:05:00 List my tasks."]);
}

/// R1 tail, R6: 2 s after the reply ended iter is quiet again, so the same words are the user's
/// (repeating iter): written and sent as today, with no note.
#[test]
fn after_the_tail_the_same_words_are_the_users() {
    let dir = scratch("echo-after-tail");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (13_500, speech(13_500)),
                (16_000, turn(13_400, "R1 four.")),
            ],
            25_000,
        ),
        Run::default(),
    );
    assert_eq!(out.brain.messages(), [FIRST, "R1 four."]);
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:00 List my tasks.", "- 14:05:13 R1 four."]
    );
}

/// R1/R2 wiring: the loop sets the flag it shares with the ears while the reply is spoken and
/// for `ECHO_TAIL` after (on the items' clock), and only then: not while the brain thinks, not
/// once the tail has passed.
#[test]
fn the_talking_flag_covers_the_reply_and_its_tail() {
    let dir = scratch("echo-flag");
    let out = go(
        &dir,
        script(vec![(1500, turn(0, FIRST))], 20_000),
        Run::default(),
    );
    assert!(!out.flag(1000), "talking before anything was said");
    assert!(!out.flag(2500), "talking while the brain thinks");
    assert!(out.flag(3600), "not talking while the reply is spoken");
    assert!(out.flag(11_000), "not talking at the reply's last sentence");
    assert!(out.flag(12_200), "not talking in the tail");
    assert!(!out.flag(13_000), "still talking 1.5 s after the reply");
    assert_eq!(crate::echo::ECHO_TAIL, Duration::from_secs(1));
}

/// R1/R3 for an announcement: speech and echo words over "app/fix-it is waiting for you." do
/// not stop it (whisper writes the label as words); foreign words do.
#[test]
fn an_announcement_is_stopped_only_by_foreign_words() {
    let dir = scratch("echo-announce");
    let out = go(
        &dir,
        script(
            vec![
                (500, speech(500)),
                (1000, said_words(1000, "App fix it is waiting")),
                (1500, said_words(1500, "Hold on, not now.")),
                (3000, turn(400, "Hold on, not now.")),
            ],
            6000,
        ),
        Run::default().brain(None).watch(&[&["app/fix-it"]]),
    );
    assert_eq!(out.mouth.spoken.len(), 1, "{:?}", out.mouth.spoken);
    assert_eq!(
        out.mouth.stops.first().map(|s| s.0),
        Some(ms(1500)),
        "{:?}",
        out.mouth.stops
    );
}

// Task 417 (refactor of the echo guard): characterization tests that pass on 402's code and pin
// the paths the refactor touches, so that behaviour does not move by accident.

/// Task 442, R6 (changing 417's pin of a full [`ECHO_TAIL`] after a stop): an announcement stopped
/// by the user's words (at 1.5 s) has only a short tail: the flag is up at the stop, down half a
/// second later, so the ears keep the user's next words; the foreign turn that stopped it is the
/// user's. Fails today: the flag stays up a whole second after the stop.
///
/// [`ECHO_TAIL`]: crate::echo::ECHO_TAIL
#[test]
fn the_tail_after_a_stopped_announcement_is_short() {
    let dir = scratch("echo-announce-tail");
    let out = go(
        &dir,
        script(
            vec![
                (500, speech(500)),
                (1000, said_words(1000, "App fix it is waiting")),
                (1500, said_words(1500, "Hold on, not now.")),
                (1800, turn(400, "Hold on, not now.")),
            ],
            6000,
        ),
        Run::default().brain(None).watch(&[&["app/fix-it"]]),
    );
    assert_eq!(out.mouth.stops.first().map(|s| s.0), Some(ms(1500)));
    assert!(out.flag(1500), "not talking right at the stop");
    assert!(
        !out.flag(2100),
        "still talking half a second after the user stopped iter"
    );
    assert_eq!(turn_lines(&out.closed[0]), ["- 14:05:00 Hold on, not now."]);
}

/// Task 442, R6: the same for a reply stopped by the user's words (at 7.6 s): half a second
/// later iter is not talking any more, while a reply that ends by itself keeps its whole second
/// of tail (see `the_talking_flag_covers_the_reply_and_its_tail`). Fails today: a 1 s tail.
#[test]
fn the_tail_after_a_stopped_reply_is_short() {
    let dir = scratch("echo-reply-tail");
    let out = go(
        &dir,
        script(barge(6600, "Stop.", 8500, ""), 20_000),
        Run::default(),
    );
    assert_eq!(out.mouth.stops.first().map(|s| s.0), Some(ms(7600)));
    assert!(out.flag(7600), "not talking right at the stop");
    assert!(
        !out.flag(8200),
        "still talking half a second after the user stopped iter"
    );
}

/// Task 460 (simplify 442), characterization: only a barge-in shortens the tail. An
/// announcement that ends by itself (spoken from 0 s, one sentence of 2 s) and a reply stopped by
/// a pause (spoken from 3.5 s, paused at 6 s) keep the whole [`ECHO_TAIL`]: the flag is still up
/// 0.9 s after iter stopped and down 1.2 s after.
///
/// [`ECHO_TAIL`]: crate::echo::ECHO_TAIL
#[test]
fn a_talk_ended_without_a_barge_in_keeps_the_whole_tail() {
    let dir = scratch("echo-announce-ends");
    let out = go(
        &dir,
        script(vec![], 6000),
        Run::default().brain(None).watch(&[&["app/fix-it"]]),
    );
    assert_eq!(out.mouth.spoken.len(), 1, "{:?}", out.mouth.spoken);
    assert!(out.mouth.stops.is_empty(), "{:?}", out.mouth.stops);
    assert!(out.flag(2900), "not talking 0.9 s after the announcement");
    assert!(
        !out.flag(3200),
        "still talking 1.2 s after the announcement"
    );

    let dir = scratch("echo-pause-tail");
    let run = run_paused(
        &dir,
        script(vec![(1500, turn(0, FIRST))], 10_000),
        Some(FakeBrain::default()),
        &[(6000, true)],
        None,
    );
    let stops: Vec<i64> = run
        .out
        .mouth
        .stops
        .iter()
        .map(|s| s.0 - t0())
        .map(|d| d.num_milliseconds())
        .collect();
    assert_eq!(stops, [6000], "the pause did not stop the reply at 6 s");
    assert!(run.out.flag(6900), "not talking 0.9 s after the pause");
    assert!(!run.out.flag(7200), "still talking 1.2 s after the pause");
}

/// What iter said is kept across a new talk that begins while an earlier talk's echo turn is
/// still open: the announcement ends at 2 s, the typed turn waiting for it is sent, speech begins
/// in the tail (2.5 s: an echo turn, the thinking brain is not cancelled), the reply starts at
/// 4 s, and the turn that comes then with the announcement's words is still its echo: dropped,
/// the reply spoken to its end.
#[test]
fn what_was_said_is_kept_while_an_echo_turn_is_open() {
    let dir = scratch("echo-said-kept");
    let out = go(
        &dir,
        script(
            vec![
                (
                    1000,
                    Heard::Typed {
                        at: ms(1000),
                        text: "Typed words.".into(),
                    },
                ),
                (2500, speech(2500)),
                (4500, turn(2400, "App fix it is waiting for you.")),
            ],
            20_000,
        ),
        Run::default().watch(&[&["app/fix-it"]]),
    );
    assert_eq!(
        out.mouth.spoken.first().map(|s| s.1.clone()),
        Some(vec!["app/fix-it is waiting for you.".to_string()])
    );
    assert!(out.brain.cancels.is_empty(), "{:?}", out.brain.cancels);
    assert!(out.mouth.stops.is_empty(), "{:?}", out.mouth.stops);
    assert_eq!(out.brain.messages(), ["Typed words."]);
    assert_eq!(out.mouth.all()[1..], reply_sentences(1));
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:01 Typed words."],
        "the announcement's echo was written as the user's"
    );
}

/// Task 442, R3 (#418), changing 402's pin on purpose: a "Stop." that whisper merges into the
/// reply's echo (one foreign word in five) stops the reply at those words, about a second after
/// it was said. Fails today: the words are taken for echo and the reply goes on.
#[test]
fn a_stop_merged_into_echo_stops_the_reply() {
    let dir = scratch("echo-lone-stop");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (5000, speech(5000)),
                (6000, said_words(6000, "R1 one.")),
                (7000, said_words(7000, "R1 one. R1 two. Stop.")),
            ],
            25_000,
        ),
        Run::default(),
    );
    assert_eq!(
        out.mouth.stops.first().map(|s| s.0),
        Some(ms(7000)),
        "the stop said over the reply did not stop it: {:?}",
        out.mouth.stops
    );
}

/// Task 442, R3c: while iter talks every `Words` is judged, also those of a gate turn that opened
/// before iter began talking (on the live mic the gate opened on the room 0.4 s before the reply,
/// its speech came only with iter's voice, so the loop saw no `Speech` while iter talked). Its
/// "Stop." stops the reply at those words, and its turn, cut of iter's voice by the ears, adds no
/// text. Fails today: the words are "ignored: no echo turn open" and the reply goes on.
#[test]
fn words_of_a_turn_opened_before_iter_talked_still_stop_it() {
    let dir = scratch("echo-turn-before-talk");
    let out = go(
        &dir,
        script(
            vec![
                (1500, turn(0, FIRST)),
                (4500, said_words(4500, "R1 one.")),
                (5500, said_words(5500, "R1 one. Stop.")),
                (7500, turn(3100, "")),
            ],
            25_000,
        ),
        Run::default(),
    );
    assert_eq!(
        out.mouth.stops.first().map(|s| s.0),
        Some(ms(5500)),
        "the stop said over the reply did not stop it: {:?}",
        out.mouth.stops
    );
    assert_eq!(out.mouth.spoken.len(), 1, "{:?}", out.mouth.spoken);
    assert_eq!(out.brain.messages(), [FIRST]);
    assert_eq!(turn_lines(&out.closed[0]), ["- 14:05:00 List my tasks."]);
}

// ---- R7: recorded echo through the real ears and whisper ----

/// The models `iter listen` uses (`~/.config/iter/models`).
fn models_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".config/iter/models")
}

/// `text` said by macOS `say` into a mono 16 kHz WAV, read back as samples.
fn said_by_say(dir: &Path, name: &str, text: &str) -> Vec<f32> {
    said_by_voice(dir, name, None, text)
}

/// [`said_by_say`] in `say`'s `voice` (`-v`) when given, as a second person would say it.
fn said_by_voice(dir: &Path, name: &str, voice: Option<&str>, text: &str) -> Vec<f32> {
    std::fs::create_dir_all(dir).expect("scratch folder");
    let file = dir.join(format!("{name}.wav"));
    let mut say = std::process::Command::new("say");
    if let Some(voice) = voice {
        say.args(["-v", voice]);
    }
    let status = say
        .args(["-r", "190", "-o"])
        .arg(&file)
        .args(["--data-format=LEI16@16000", text])
        .status()
        .expect("say runs");
    assert!(status.success(), "say failed");
    crate::audio::read_wav(&std::fs::read(&file).expect("the WAV")).expect("a WAV")
}

const RECORDED_REPLY: &str = "You have two tasks waiting. The first one fixes the build. \
     The second one writes the docs. Which one should I start?";

/// Runs the loop with a typed FIRST at 0 s, a fake brain whose reply is [`RECORDED_REPLY`]
/// (spoken from about 2 s to 10 s by the fake mouth), and the real ears with whisper over
/// `heard` played at 2.5 s (at half the level `say` wrote it, as a mic hears a speaker), with the
/// `talking` flag shared between the loop and the ears.
fn run_recorded(dir: &Path, heard: Vec<f32>) -> Outcome {
    // never cut: the echo test wants all of it heard, the other words are the user's
    run_recorded_over(dir, Vec::new(), heard)
}

/// [`run_recorded`] with iter's own voice `echo` and another voice `other` both played from
/// 2.5 s, mixed. The echo is cut once the fake mouth is stopped, as the real `say` is killed
/// (round 4): only `other` goes on.
fn run_recorded_over(dir: &Path, echo: Vec<f32>, other: Vec<f32>) -> Outcome {
    use crate::audio::SAMPLE_RATE;
    use crate::ears::Whisper;
    let rate = SAMPLE_RATE as usize;
    let len = echo.len().max(other.len());
    assert!(
        len <= 7 * rate,
        "the recording ({} s) must end within the fake reply",
        len / rate
    );
    let models = models_dir();
    let mut whisper = Whisper::load(
        &models.join(crate::models::WHISPER.file),
        &models.join(crate::models::VAD.file),
    )
    .expect("the models in ~/.config/iter/models");
    let total = rate * 5 / 2 + len + rate * 8;
    let track = |voice: Vec<f32>| {
        let mut audio = vec![0.0f32; rate * 5 / 2];
        audio.extend(voice.iter().map(|s| s * 0.5));
        audio.resize(total, 0.0);
        audio
    };
    let (echo, other) = (track(echo), track(other));
    let run = Run::default();
    let playing = run.playing.clone();
    let mut played = false;
    let mut at = 0;
    let next = move |_| {
        if at >= total {
            return None;
        }
        played |= playing.get();
        // the fake mouth stopped (or done): `say` is killed, its voice ends
        let cut = played && !playing.get();
        let end = (at + rate / 10).min(total);
        let chunk = (at..end)
            .map(|i| {
                let echo = if cut { 0.0 } else { echo[i] };
                (echo + other[i]).clamp(-1.0, 1.0)
            })
            .collect();
        at = end;
        Some(chunk)
    };
    run_on_ears(
        dir,
        RECORDED_REPLY,
        next,
        Box::new(move |turn: &[f32]| whisper.transcribe(turn)),
        None,
        // whisper's real words over the reply, for choosing the barge-in rule (task 442, R3d)
        run.observe(|h| {
            if let Heard::Words { at, text } = h {
                eprintln!(
                    "(words at {:.1} s: {text:?})",
                    (*at - t0()).num_milliseconds() as f64 / 1000.0
                );
            }
        }),
    )
}

/// Runs the loop with a typed FIRST at 0 s, a fake brain whose first reply is `reply` (spoken by
/// the fake mouth from about 2 s, a sentence every 2 s), and the real ears over the audio `next`
/// gives (called with the samples fed so far, it gives the next ones; `None` ends the input),
/// transcribed by `transcribe` and drafted by `draft` when given; the ears' clock is the audio
/// fed, and `run`'s `talking` flag is shared between the loop and the ears.
fn run_on_ears(
    dir: &Path,
    reply: &str,
    mut next: impl FnMut(usize) -> Option<Vec<f32>> + 'static,
    transcribe: crate::ears::Transcribe,
    draft: Option<crate::ears::Transcribe>,
    run: Run<'static>,
) -> Outcome {
    use crate::audio::SAMPLE_RATE;
    use crate::ears::{Chunk, Ears, THRESHOLD};
    let rate = SAMPLE_RATE as usize;
    let fed = Rc::new(Cell::new(0usize));
    let counter = fed.clone();
    let source = move || match next(counter.get()) {
        Some(chunk) => {
            counter.set(counter.get() + chunk.len());
            Chunk::Samples(chunk)
        }
        None => Chunk::End,
    };
    let clock = move || t0() + Span::milliseconds((fed.get() * 1000 / rate) as i64);
    let run = run.brain(Some(FakeBrain {
        replies: vec![reply.into()],
        ..FakeBrain::default()
    }));
    let mut ears = Ears::new(source, THRESHOLD, transcribe, clock, run.talking.clone());
    if let Some(mut draft) = draft {
        ears = ears.with_drafts(move |open: &[f32]| draft(open));
    }
    let heard = std::iter::once(Heard::Typed {
        at: t0(),
        text: FIRST.into(),
    })
    .chain(ears);
    go(dir, heard, run)
}

/// R7: iter's own reply, recorded with `say` and fed to the real ears while the fake mouth
/// speaks it, neither interrupts it nor becomes a turn. Needs `say` and the models: run with
/// `cargo test -p iter-voice -- --ignored recorded`.
#[test]
#[ignore]
fn recorded_echo_of_the_reply_does_not_interrupt() {
    let dir = scratch("echo-recorded");
    let echo = said_by_say(&dir.join("audio"), "reply", RECORDED_REPLY);
    let out = run_recorded(&dir.join("transcripts"), echo);
    assert!(
        out.mouth.stops.is_empty(),
        "iter's own voice stopped it: {:?}\n{}",
        out.mouth.stops,
        out.printed
    );
    assert_eq!(out.brain.messages(), [FIRST], "{}", out.printed);
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:00 List my tasks."],
        "{}",
        out.printed
    );
}

/// R7: other words, recorded the same way and fed at the same time, interrupt the reply and
/// reach the agent.
#[test]
#[ignore]
fn recorded_other_words_interrupt() {
    let dir = scratch("echo-recorded-other");
    let other = said_by_say(
        &dir.join("audio"),
        "other",
        "Wait, cancel that, and open my calendar for tomorrow morning instead.",
    );
    let out = run_recorded(&dir.join("transcripts"), other);
    let stop = out.mouth.stops.first().map(|s| s.0);
    assert!(
        stop.is_some_and(|at| at >= ms(2500) && at <= ms(9000)),
        "the other words did not stop the reply while it was spoken: {:?}\n{}",
        out.mouth.stops,
        out.printed
    );
    let messages = out.brain.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[1].to_lowercase().contains("calendar"),
        "{:?}",
        messages[1]
    );
}

/// Task 442, R3d (#418): a second voice (`say -v Daniel`) saying "Stop." mid-sentence, 2 s into
/// the reply's recorded echo and mixed into it at the same level, as the live mic heard it.
/// Through the real ears and whisper it stops the reply within about 2.5 s (fed at 2.5 s, the
/// stop at 4.5 s), iter stays stopped, and nothing is written or sent as the user's (the stop was
/// said over iter: it cuts, never becomes text). The reply's echo ends when the fake mouth is
/// stopped, as the killed `say` does (round 4). The Words whisper heard are printed. Fails today
/// (seen live): whisper merges the stop into the echo as "so", "still" or "Store", one foreign
/// word in a long echo, and the reply goes on.
#[test]
#[ignore]
fn recorded_stop_over_the_reply_interrupts() {
    let rate = crate::audio::SAMPLE_RATE as usize;
    let dir = scratch("echo-recorded-stop");
    let echo = said_by_say(&dir.join("audio"), "reply", RECORDED_REPLY);
    let stop = said_by_voice(&dir.join("audio"), "stop", Some("Daniel"), "Stop.");
    let mut other = vec![0.0f32; 2 * rate];
    other.extend(stop);
    let out = run_recorded_over(&dir.join("transcripts"), echo, other);
    let stopped = out.mouth.stops.first().map(|s| s.0);
    assert!(
        stopped.is_some_and(|at| at >= ms(4500) && at <= ms(7000)),
        "the stop said over the reply did not stop it in time: {:?}\n{}",
        out.mouth.stops,
        out.printed
    );
    assert_eq!(
        out.mouth.spoken.len(),
        1,
        "the reply was said again: {:?}",
        out.mouth.spoken
    );
    assert_eq!(out.brain.messages(), [FIRST], "{}", out.printed);
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:00 List my tasks."],
        "{}",
        out.printed
    );
}

// ---- Task 442: what the mic hears of iter's own voice never becomes text ----
//
// The ears cut the audio heard while iter talks (and its tail) out of every turn and draft; while
// iter talks their `Words` only decide a barge-in. These tests run the loop over the real ears
// (fake transcribers) and a fake microphone that hears the fake mouth's voice while it plays.

/// The reply of the user's screenshot (task 442), four sentences: about 8 s of the fake mouth.
const BROWSER_REPLY: &str = "Correct, I have no access to your browser. I cannot open web pages \
     for you. I can look at your tasks and projects. Ask me about one of those.";

/// The speakers as a fake microphone hears them, 0.1 s at a time for `seconds`: a loud tone (0.3)
/// while `playing` (the fake mouth's voice), else the room (a 0.001 hush).
fn the_speakers(playing: Rc<Cell<bool>>, seconds: usize) -> impl FnMut(usize) -> Option<Vec<f32>> {
    let rate = crate::audio::SAMPLE_RATE as usize;
    move |fed| {
        (fed < seconds * rate).then(|| {
            let loud = playing.get();
            (0..rate / 10)
                .map(|i| match loud {
                    true => {
                        0.3 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin()
                    }
                    false if i % 2 == 0 => 0.001,
                    false => -0.001,
                })
                .collect()
        })
    }
}

/// whisper mishearing iter's voice as it did on the user's speakers: any loud audio is
/// "Correct I have no axe sess to your browsing" (three words iter never said), silence nothing.
fn misheard() -> crate::ears::Transcribe {
    Box::new(|audio: &[f32]| {
        Ok(match crate::gate::rms(audio) > 0.05 {
            true => "Correct I have no axe sess to your browsing".to_string(),
            false => String::new(),
        })
    })
}

/// R2: the reply heard back through the speakers and misheard (two foreign words and more) is
/// never the user's: nothing more is written to the transcript, printed as `you:`, drafted or
/// sent to the agent. (Its words may still stop iter as a barge-in: that cuts the voice, never
/// adds a turn.) Fails today: the turn is transcribed from the echo, its foreign words make it
/// the user's, and it is written and sent.
#[test]
fn a_misheard_echo_of_the_reply_writes_and_sends_nothing() {
    let dir = scratch("echo-misheard");
    let drafts = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen = drafts.clone();
    let run = Run::default().observe(move |h| {
        if let Heard::Draft { text, .. } = h
            && !text.is_empty()
        {
            seen.borrow_mut().push(text.clone());
        }
    });
    let speakers = the_speakers(run.playing.clone(), 20);
    let out = run_on_ears(
        &dir,
        BROWSER_REPLY,
        speakers,
        misheard(),
        Some(misheard()),
        run,
    );
    assert_eq!(out.mouth.talks()[0], sentences(BROWSER_REPLY));
    assert_eq!(out.brain.messages(), [FIRST], "{}", out.printed);
    assert_eq!(
        turn_lines(&out.closed[0]),
        ["- 14:05:00 List my tasks."],
        "iter's echo was written as the user's"
    );
    assert_eq!(
        out.printed.matches("you:").count(),
        1,
        "iter's echo was printed as the user's: {}",
        out.printed
    );
    assert!(
        drafts.borrow().is_empty(),
        "iter's echo was drafted: {:?}",
        drafts.borrow()
    );
}

// ---- Task 442, R7: live, on this Mac's microphone and speakers, without headphones ----
//
// Run by hand with `cargo test -p iter-voice --lib -- --ignored live --test-threads 1`, in a quiet
// room, headphones off, the volume up: the real `say` speaks the reply through the speakers and
// the real microphone (cpal) hears it, with whisper and the models of `~/.config/iter/models`.

/// The real `say`, recording when (seconds since `start`) it was asked to speak and was stopped.
struct LiveMouth {
    say: crate::mouth::Say,
    start: std::time::Instant,
    speaks: Vec<f64>,
    stops: Vec<f64>,
}

impl Mouth for LiveMouth {
    fn speak(&mut self, sentences: &[String]) {
        self.speaks.push(self.start.elapsed().as_secs_f64());
        self.say.speak(sentences);
    }

    fn poll(&mut self) -> usize {
        self.say.poll()
    }

    fn stop(&mut self) -> usize {
        self.stops.push(self.start.elapsed().as_secs_f64());
        self.say.stop()
    }
}

/// Runs the loop for `seconds` on the real microphone with the real `say`: FIRST typed at once,
/// the fake brain's reply [`BROWSER_REPLY`] spoken from about 2 s. When `other` is given
/// (`(after, voice, words)`), another `say -v <voice>` says `words` through the speakers `after`
/// seconds in, as a second person would.
fn live_run(
    dir: &Path,
    seconds: u64,
    other: Option<(f64, &'static str, &'static str)>,
) -> (Outcome, LiveMouth) {
    use crate::ears::{Whisper, from_microphone};
    let models = models_dir();
    let load = |model: &str| {
        Whisper::load(&models.join(model), &models.join(crate::models::VAD.file))
            .expect("the models in ~/.config/iter/models")
    };
    let (whisper, draft) = (
        load(crate::models::WHISPER.file),
        load(crate::models::DRAFT.file),
    );
    let stop = Arc::new(AtomicBool::new(false));
    let run = Run::default().brain(Some(FakeBrain {
        replies: vec![BROWSER_REPLY.into()],
        ..FakeBrain::default()
    }));
    let (_stream, ears) =
        from_microphone(whisper, draft, stop.clone(), run.talking.clone()).expect("the microphone");
    let mut mouth = LiveMouth {
        say: crate::mouth::Say::new(PathBuf::from("say")),
        start: std::time::Instant::now(),
        speaks: Vec::new(),
        stops: Vec::new(),
    };
    let ender = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        stop.store(true, Ordering::SeqCst);
    });
    let speaker = other.map(|(after, voice, words)| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(after));
            let status = std::process::Command::new("say")
                .args(["-v", voice, words])
                .status()
                .expect("say runs");
            assert!(status.success(), "say -v {voice} failed");
        })
    });
    let heard = std::iter::once(Heard::Typed {
        at: chrono::Local::now().naive_local(),
        text: FIRST.into(),
    })
    .chain(ears);
    let out = go(
        dir,
        heard,
        Run {
            mouth: Some(&mut mouth),
            ..run
        },
    );
    ender.join().expect("the timer");
    if let Some(speaker) = speaker {
        speaker.join().expect("the other voice");
    }
    eprintln!(
        "spoken at {:?} s, stopped at {:?} s\n{}",
        mouth.speaks, mouth.stops, out.printed
    );
    (out, mouth)
}

/// R7 (a): a whole reply spoken by `say` through the speakers and heard by the microphone gives
/// no text: nothing written but FIRST, nothing printed as `you:`, nothing sent; and iter never
/// stops itself on its own voice (check run 11 saw it stop on "I cannot open webp-").
#[test]
#[ignore]
fn live_a_reply_through_the_speakers_becomes_no_text() {
    let dir = scratch("live-echo");
    let (out, mouth) = live_run(&dir, 20, None);
    assert!(
        mouth.stops.is_empty(),
        "iter stopped itself on its own voice at {:?} s",
        mouth.stops
    );
    assert_eq!(out.brain.messages(), [FIRST], "{}", out.printed);
    assert_eq!(
        turn_lines(&out.closed[0]).len(),
        1,
        "{}",
        read(&out.closed[0])
    );
    assert_eq!(out.printed.matches("you:").count(), 1, "{}", out.printed);
}

/// R7 (b), #418: a second voice saying "Stop." through the speakers mid-reply stops it; iter
/// stays stopped (the reply is not said again) and nothing is sent. Task 442, R7b: the stop is
/// asked for at 6.5 s, when iter's voice has been heard for about 1.5 s (the live log of check
/// run 8: `say` asked at 2.0 s, its first words heard at 5.5-6.6 s), so it lands mid-sentence,
/// not on the first word as at 4 s. `say -v` starts its sound late too (seen: up to 3 s), so the
/// stop must come within 4.5 s of being asked, while the reply (about 8 s) still plays.
#[test]
#[ignore]
fn live_a_second_voice_saying_stop_stops_the_reply() {
    let dir = scratch("live-stop");
    let (out, mouth) = live_run(&dir, 20, Some((6.5, "Daniel", "Stop.")));
    let stop = mouth.stops.first().copied();
    assert!(
        stop.is_some_and(|at| (6.5..=11.0).contains(&at)),
        "the stop did not stop the reply in time: {:?}",
        mouth.stops
    );
    assert_eq!(
        mouth.speaks.len(),
        1,
        "the reply was said again: {:?}",
        mouth.speaks
    );
    assert_eq!(out.brain.messages(), [FIRST], "{}", out.printed);
}

// ---- task 357, R3: the draft of what the user says, for the web ----------------------------------
//
// The API these tests expect: `Heard::Draft { at, text }` (the ears' words heard so far); the loop
// writes its text whole to `<transcripts>/listen.heard` (write then rename, as listen.state), and
// removes the file when a Turn is handled, when the loop pauses and when it ends. Drafts are
// ignored while paused.

fn draft(at: i64, text: &str) -> Heard {
    Heard::Draft {
        at: ms(at),
        text: text.into(),
    }
}

/// Runs the loop (no agent) over `heard`, the pause flag created at the ms of `pause_at` if given;
/// before each item reaches the loop, what `listen.heard` holds (`None`: no file), each change
/// with the ms it was seen at.
fn heard_seen(dir: &Path, heard: Vec<Heard>, pause_at: Option<i64>) -> Vec<(i64, Option<String>)> {
    std::fs::create_dir_all(dir).unwrap();
    let file = dir.join("listen.heard");
    let flag = paused_flag(dir);
    let mut seen: Vec<(i64, Option<String>)> = Vec::new();
    let observe = |h: &Heard| {
        let at = (at_of(h) - t0()).num_milliseconds();
        let text = std::fs::read_to_string(&file)
            .ok()
            .map(|t| t.trim().to_string());
        if seen.last().is_none_or(|(_, t)| *t != text) {
            seen.push((at, text));
        }
        if pause_at.is_some_and(|p| at >= p) && !flag.exists() {
            std::fs::write(&flag, "").unwrap();
        }
    };
    go(dir, heard, Run::default().observe(observe));
    seen
}

/// R3: each Draft replaces the text of `listen.heard`; the turn's arrival removes it (its own
/// line in the transcript takes over); a Draft with no turn after it is gone when the loop ends.
/// Fails today: no `Heard::Draft`, nothing writes the file.
#[test]
fn the_draft_is_in_listen_heard_until_its_turn_comes_or_the_loop_ends() {
    let dir = scratch("heard-turn");
    let seen = heard_seen(
        &dir,
        script(
            vec![
                (1000, draft(1000, "what are")),
                (2000, draft(2000, "what are my tasks")),
                (3000, turn(0, "What are my tasks?")),
                (5000, draft(5000, "and the")),
            ],
            6000,
        ),
        None,
    );
    let texts: Vec<Option<&str>> = seen.iter().map(|(_, t)| t.as_deref()).collect();
    assert_eq!(
        texts,
        [
            None,
            Some("what are"),
            Some("what are my tasks"),
            None,
            Some("and the")
        ],
        "{seen:?}"
    );
    let gone = seen[3].0;
    assert!(
        (3000..=3100).contains(&gone),
        "the draft went when its turn came (3 s), not at {gone} ms: {seen:?}"
    );
    assert!(
        !dir.join("listen.heard").exists(),
        "the draft outlived the loop"
    );
    let written = transcripts_text(&dir);
    assert!(
        written.contains("What are my tasks?") && !written.contains("and the"),
        "only the turn is written, not the drafts: {written}"
    );
}

/// R3: a pause removes the draft, and a Draft while paused writes nothing.
#[test]
fn a_pause_clears_the_draft_and_drafts_while_paused_are_ignored() {
    let dir = scratch("heard-paused");
    let seen = heard_seen(
        &dir,
        script(
            vec![
                (1000, draft(1000, "what are")),
                (3000, draft(3000, "what are my tasks")),
            ],
            5000,
        ),
        Some(2000),
    );
    let texts: Vec<Option<&str>> = seen.iter().map(|(_, t)| t.as_deref()).collect();
    assert_eq!(texts, [None, Some("what are"), None], "{seen:?}");
    assert!(
        seen[2].0 <= 2200,
        "the pause (2 s) removed the draft only at {} ms: {seen:?}",
        seen[2].0
    );
}
