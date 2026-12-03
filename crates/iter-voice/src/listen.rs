//! The loop: take what was heard, append a turn to the transcript, ask the brain, print, write and
//! speak the reply; when nothing is in flight, ask the watch every [`POLL_EVERY`] which tasks wait for
//! the user; close the conversation after [`CLOSE_AFTER`] without a turn. One thread that never
//! blocks: the brain and the mouth are started, polled at every item (at least every 0.1 s) and
//! stopped when the user speaks over them (barge-in, decision 3 of round 4). Everything it
//! touches is a seam, so the tests run it with fakes on the items' clock.
//!
//! The web can pause the whole loop (task 351, R30) with `<transcripts>/listen.paused`, read at
//! every item: while it is there what the ears give is dropped, the mouth is stopped with its
//! unspoken sentences kept, and a reply that comes is written but held; the resume speaks what
//! was held, then the loop listens again.
//!
//! No headphones needed (task 402): while iter talks and for [`ECHO_TAIL`] after, speech that
//! begins does not stop it at once, since it may be iter's own voice from the speakers. The loop
//! sets `Parts::talking` meanwhile, the ears then give the open turn's words every second, and
//! only words that are not what iter said, or hold a stop word ([`crate::echo::is_echo`]),
//! interrupt. Task 442: the ears never put the audio heard while `talking` is set into a turn or a
//! draft, so iter's voice never becomes the user's text; the words said over iter only stop it,
//! and what the user says after the stop is their turn ([`BARGE_TAIL`] after it). A turn of only
//! iter's words heard back is still dropped. Barge-in on a reply costs about a second more.

use crate::awaiting::Announcer;
use crate::echo::{BARGE_TAIL, ECHO_TAIL, is_echo};
use crate::mouth::{Mouth, sentences};
use chrono::NaiveDateTime;
use iter_core::voice::brain::{Brain, inspect_line};
use iter_core::voice::inbox;
use iter_core::voice::listen_state::{self, Activity};
use iter_core::voice::transcript::Transcript;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The silence that closes a conversation (shared with the web's typed turn).
pub use iter_core::voice::CLOSE_AFTER;

/// How often the awaiting tasks are asked for (a poll reaches tmux and the database).
pub const POLL_EVERY: Duration = Duration::from_secs(10);

/// The last turn of a conversation, the program's and not the user's: which projects it was
/// about, so that its transcript goes to their wikis. Never written to the transcript.
pub const PROJECTS_QUESTION: &str = "The conversation is closing. Which of iter's projects was \
     it about? Answer with only their names exactly as `iter project list` writes them, one per \
     line, and nothing else; if none, answer with nothing.";

/// The reply spoken for less than this when the user speaks over it is thrown away (they did
/// not let it start); later, it stands and the agent is told what was heard.
pub const HEARD_AFTER: Duration = Duration::from_secs(5);

/// The note before the user's words when a reply was thrown away or the run stopped. The words
/// below it may be re-sent ones from before the reply (a "yes" to an earlier question): the note
/// says that none of them answers it.
pub const THROWN_AWAY: &str = "[iter: the user went on speaking before hearing your reply, so a \
     question in it was never asked and nothing below answers it: ask it again. Below is \
     everything they said. What you already ran is done: do not run it again.]";

/// The note before the user's words when they interrupted a reply that stands.
pub fn heard_in_part(heard: &[String], unheard: &[String]) -> String {
    format!(
        "[iter: the user interrupted your reply. They heard: \"{}\". They did not hear: \"{}\". \
         Answer what they say now, then repeat what they did not hear if it still matters: a \
         question in it was never asked and nothing they said answers it.]",
        heard.join(" "),
        unheard.join(" ")
    )
}

/// What the ears give: speech began (once per turn of the gate, before its text), a turn of
/// speech (stamped when it was said), or word that time passed with none (at least every 0.1 s).
/// [`with_inbox`] adds the turns typed on the web.
pub enum Heard {
    Speech {
        at: NaiveDateTime,
    },
    /// While iter talks (task 402): the words of the turn still open, given about every second so
    /// the loop can tell iter's own echo from the user speaking over it.
    Words {
        at: NaiveDateTime,
        text: String,
    },
    Turn {
        at: NaiveDateTime,
        text: String,
    },
    /// While the user speaks (task 357): the words heard so far of the turn to come, rough for
    /// the stretch still open, the main model's for those closed; written to
    /// `<transcripts>/listen.heard` for the web until the turn comes.
    Draft {
        at: NaiveDateTime,
        text: String,
    },
    Quiet {
        at: NaiveDateTime,
    },
    /// A turn typed on the web (task 347): written at once, but it speaks over nobody: it is sent
    /// to the agent when the agent is done thinking and speaking.
    Typed {
        at: NaiveDateTime,
        text: String,
    },
}

impl Heard {
    fn at(&self) -> NaiveDateTime {
        match self {
            Heard::Turn { at, .. }
            | Heard::Typed { at, .. }
            | Heard::Words { at, .. }
            | Heard::Draft { at, .. }
            | Heard::Speech { at }
            | Heard::Quiet { at } => *at,
        }
    }
}

/// The ears' stream with the turns typed on the web merged in: before each item it takes the
/// inbox of `transcripts` and gives each text waiting as a typed turn at that item's time.
pub fn with_inbox(
    heard: impl IntoIterator<Item = Heard>,
    transcripts: &Path,
) -> impl Iterator<Item = Heard> {
    let transcripts: PathBuf = transcripts.to_path_buf();
    heard.into_iter().flat_map(move |item| {
        let at = item.at();
        inbox::take(&transcripts)
            .into_iter()
            .map(move |text| Heard::Typed { at, text })
            .chain(std::iter::once(item))
    })
}

/// The labels (`<project>/<task>`) of the tasks whose agent waits for the user.
pub trait Watch {
    fn awaiting(&mut self) -> Vec<String>;
}

pub struct Parts<'a> {
    pub transcripts: &'a Path,
    /// `None` with `--no-agent`: the turns are only written.
    pub brain: Option<&'a mut dyn Brain>,
    pub mouth: &'a mut dyn Mouth,
    pub watch: &'a mut dyn Watch,
    pub out: &'a mut dyn Write,
    /// Called with the transcript of each conversation that closes with turns in it, and the
    /// lines of the agent's answer to [`PROJECTS_QUESTION`] (none without an agent or when it
    /// failed).
    pub on_close: &'a mut dyn FnMut(&Path, &[String]),
    /// Shared with the ears (task 402): set while iter talks and for [`ECHO_TAIL`] after, so they
    /// give the open turn's words.
    pub talking: Arc<AtomicBool>,
}

struct Conversation {
    transcript: Transcript,
    last: NaiveDateTime,
    inspected: bool,
}

/// What the agent is doing for the user.
enum Flight {
    Idle,
    /// The brain thinks about `message`.
    Thinking {
        message: String,
    },
    /// The reply's `sentences` are spoken since `since`.
    Speaking {
        sentences: Vec<String>,
        since: NaiveDateTime,
    },
    /// `sentences` that are no reply are spoken (an announcement, a failure): speech that is not
    /// their echo just stops them.
    Announcing {
        sentences: Vec<String>,
    },
    /// The user spoke over the agent and their turn has not come yet.
    Interrupted(Cut),
    /// Paused (R30): the reply's `sentences` not spoken yet, said at the resume.
    Held {
        sentences: Vec<String>,
    },
}

/// What an interruption cut, and so what the user's next turn does.
enum Cut {
    /// The brain was stopped while it thought about `message`.
    Cancelled { message: String },
    /// The reply was stopped in its first [`HEARD_AFTER`]: thrown away.
    Thrown { sentences: Vec<String> },
    /// The reply was stopped later: it stands, part of it heard.
    Heard {
        heard: Vec<String>,
        unheard: Vec<String>,
    },
}

/// The state of the loop between items.
struct State {
    flight: Flight,
    /// The user's words the agent has not answered yet with a reply that stood.
    pending: Vec<String>,
    /// Speech began and its turn has not come yet.
    speaking: bool,
    /// Typed turns written and not sent yet: they wait for the agent to be idle.
    typed: Vec<String>,
    /// The web paused the loop (R30): nothing heard, nothing said.
    paused: bool,
    /// The time the items have reached.
    now: NaiveDateTime,
    /// When iter last stopped talking (a reply or an announcement ended or was stopped), and the
    /// tail its echo may still come in: set only by [`State::take_flight`], the tail shortened by
    /// [`State::interrupt`].
    hushed: Option<(NaiveDateTime, Duration)>,
    /// Task 442: the user's words over iter stopped it, and their turn has not come yet.
    barged: bool,
    /// Task 442: what the user's words over iter cut when they then said nothing more (only
    /// "stop"): iter stays stopped and the user's next turn carries its note.
    stopped: Option<Cut>,
    /// Task 402: the speech whose turn has not come yet began while iter talked (or within
    /// [`ECHO_TAIL`] after), so it may be iter's own voice heard back.
    echo_turn: bool,
    /// The sentences iter said in the talk that is going on or just ended, from its start: what
    /// an echo turn is compared with. Kept until that turn resolves.
    said: Vec<String>,
}

impl Flight {
    /// iter's voice is coming out of the speakers.
    fn talks(&self) -> bool {
        matches!(self, Flight::Speaking { .. } | Flight::Announcing { .. })
    }

    /// What the web's button shows for this flight (task 351): an interrupted reply listens to
    /// the user who spoke over it.
    fn activity(&self) -> Activity {
        match self {
            Flight::Idle | Flight::Interrupted(_) | Flight::Held { .. } => Activity::Listening,
            Flight::Thinking { .. } => Activity::Thinking,
            Flight::Speaking { .. } | Flight::Announcing { .. } => Activity::Talking,
        }
    }
}

/// Writes the loop's activity (`paused`, or the flight's) to `<transcripts>/listen.state` when it
/// changed since `shown`. Done once per item, after the item moved the flight on, so no change of
/// flight is missed. A failed write only leaves the button behind; it never stops the loop.
fn show(shown: &mut Option<Activity>, state: &State, transcripts: &Path) {
    let activity = if state.paused {
        Activity::Paused
    } else {
        state.flight.activity()
    };
    if *shown != Some(activity) {
        *shown = Some(activity);
        let _ = listen_state::write_activity(transcripts, activity);
    }
}

/// The message to the agent: the note, if one is owed, then the words.
fn message(note: Option<String>, words: &[String]) -> String {
    let words = words.join(" ");
    match note {
        Some(note) => format!("{note}\n\n{words}"),
        None => words,
    }
}

impl State {
    /// Takes the flight, leaving `Idle`; iter stops talking now if it talked.
    fn take_flight(&mut self) -> Flight {
        if self.flight.talks() {
            self.hushed = Some((self.now, ECHO_TAIL));
        }
        std::mem::replace(&mut self.flight, Flight::Idle)
    }

    /// The web paused the loop (R30): a reply being spoken stops and keeps its unspoken
    /// sentences for the resume (no interruption: the agent is told nothing); an announcement
    /// stops and is dropped (the tasks are announced again if they still wait); a turn begun is
    /// forgotten. A reply being thought goes on, and is held when it comes.
    fn pause(&mut self, parts: &mut Parts) {
        self.paused = true;
        self.speaking = false;
        self.echo_turn = false;
        self.barged = false;
        self.flight = match self.take_flight() {
            Flight::Speaking { sentences, .. } => {
                let done = parts.mouth.stop();
                if done >= sentences.len() {
                    self.pending.clear();
                    Flight::Idle
                } else {
                    Flight::Held {
                        sentences: sentences[done..].to_vec(),
                    }
                }
            }
            Flight::Announcing { .. } => {
                parts.mouth.stop();
                Flight::Idle
            }
            other => other,
        };
    }

    /// The web resumed the loop: what was held is spoken, then it listens.
    fn resume(&mut self, parts: &mut Parts) {
        self.paused = false;
        if matches!(self.flight, Flight::Held { .. })
            && let Flight::Held { sentences } = self.take_flight()
        {
            self.speak(sentences, self.now, parts);
        }
    }

    /// The user spoke over the agent (decision 3): stop what runs and keep what the next turn
    /// needs.
    fn interrupt(&mut self, at: NaiveDateTime, parts: &mut Parts) {
        let heard_after = chrono::Duration::from_std(HEARD_AFTER).expect("five seconds");
        let talked = self.flight.talks();
        let flight = self.take_flight();
        if talked {
            // `say` is stopped at once: a short tail, so the user's next words are kept (R6)
            self.hushed = Some((self.now, BARGE_TAIL));
        }
        self.flight = match flight {
            Flight::Thinking { message } => {
                if let Some(brain) = parts.brain.as_deref_mut() {
                    brain.cancel();
                }
                Flight::Interrupted(Cut::Cancelled { message })
            }
            Flight::Speaking { sentences, since } => {
                let done = parts.mouth.stop();
                if at - since < heard_after {
                    Flight::Interrupted(Cut::Thrown { sentences })
                } else {
                    self.pending.clear();
                    if done >= sentences.len() {
                        Flight::Idle
                    } else {
                        Flight::Interrupted(Cut::Heard {
                            heard: sentences[..done].to_vec(),
                            unheard: sentences[done..].to_vec(),
                        })
                    }
                }
            }
            Flight::Announcing { .. } => {
                parts.mouth.stop();
                Flight::Idle
            }
            other => other,
        };
    }

    /// Sends `message` to the brain; a failure to start is reported like a failed turn.
    fn ask(&mut self, message: String, parts: &mut Parts) -> crate::Result<()> {
        let Some(brain) = parts.brain.as_deref_mut() else {
            return Ok(());
        };
        match brain.ask(&message) {
            Ok(()) => self.flight = Flight::Thinking { message },
            Err(e) => self.failed(&e, parts)?,
        }
        Ok(())
    }

    /// A turn that failed: printed, said, and its words dropped (the user says them again).
    fn failed(&mut self, e: &dyn std::fmt::Display, parts: &mut Parts) -> crate::Result<()> {
        writeln!(parts.out, "error: {e}")?;
        self.pending.clear();
        self.announce(
            sentences("Sorry, that did not work. The error is printed."),
            parts,
        );
        Ok(())
    }

    fn announce(&mut self, sentences: Vec<String>, parts: &mut Parts) {
        parts.mouth.speak(&sentences);
        self.talk(&sentences);
        self.flight = Flight::Announcing { sentences };
    }

    /// iter talks now, or did less than [`ECHO_TAIL`] ago: speech heard may be its own voice.
    fn talking(&self) -> bool {
        self.flight.talks()
            || self.hushed.is_some_and(|(h, tail)| {
                self.now - h < chrono::Duration::from_std(tail).expect("a short tail")
            })
    }

    /// iter begins to say `sentences`: what is heard back is compared with them, and with what
    /// it said just before while that talk's echo may still come (its tail, or its echo turn not
    /// resolved yet).
    fn talk(&mut self, sentences: &[String]) {
        if !self.echo_turn && !self.talking() {
            self.said.clear();
        }
        self.said.extend_from_slice(sentences);
    }

    /// Speech began (task 402): while iter talks it may be its own voice, so nothing is stopped
    /// yet (its words decide); else the user speaks over the agent. The turn's first speech
    /// decides whether it is an echo turn.
    fn speech(&mut self, at: NaiveDateTime, parts: &mut Parts) {
        let talking = self.talking();
        if talking || !self.speaking {
            self.echo_turn = talking;
        }
        self.speaking = true;
        if !talking {
            self.interrupt(at, parts);
        }
    }

    /// The open turn's words while iter talks (task 402): words that are not what iter said are
    /// the user speaking over it, and interrupt; from then on the turn is the user's. The words
    /// themselves are never written nor sent (task 442): the ears keep only what follows the stop.
    /// Every Words while iter talks is judged, also those of a turn the gate opened just before
    /// iter began (task 442, R3c): the ears cut iter's voice out of that turn all the same.
    fn words(&mut self, at: NaiveDateTime, text: &str, parts: &mut Parts) {
        let echo = is_echo(text, &self.said);
        let over_iter = self.echo_turn || self.talking();
        if std::env::var_os("ITER_LISTEN_TIMING").is_some() {
            // task 442: why a stop said over iter stops it late, or not at all
            let verdict = match (over_iter, echo) {
                (false, _) => "ignored: iter is not talking",
                (true, true) => "echo",
                (true, false) => "the user: iter stops",
            };
            eprintln!("(words over iter {text:?}: {verdict})");
        }
        if over_iter && !echo && !self.barged {
            self.echo_turn = false;
            self.barged = true;
            self.interrupt(at, parts);
        }
    }

    /// The user's turn, written already: what it does depends on what it cut (decision 3).
    fn turn(&mut self, at: NaiveDateTime, text: &str, parts: &mut Parts) -> crate::Result<()> {
        if matches!(
            self.flight,
            Flight::Thinking { .. } | Flight::Speaking { .. } | Flight::Announcing { .. }
        ) {
            self.interrupt(at, parts);
        }
        let barged = std::mem::take(&mut self.barged);
        let stopped = self.stopped.take();
        let flown = match self.take_flight() {
            Flight::Interrupted(cut) => Some(cut),
            _ => None,
        };
        if text.is_empty() {
            if barged {
                // the user's words stopped iter and they said nothing more (task 442, R4): iter
                // stays stopped, and the next turn says what was cut
                self.stopped = flown.or(stopped);
                return Ok(());
            }
            // a lone "stop" stays (R4a): a cough after it neither takes its cut nor says the
            // reply again; the next turn with words carries its note
            self.stopped = stopped;
            // a sound with no words loses nothing: go on from where it cut
            match flown {
                Some(Cut::Cancelled { message }) => self.ask(message, parts)?,
                Some(Cut::Thrown { sentences }) => self.speak(sentences, at, parts),
                Some(Cut::Heard { unheard, .. }) => self.speak(unheard, at, parts),
                None => {}
            }
            return Ok(());
        }
        if parts.brain.is_none() {
            return Ok(());
        }
        let note = match flown.or(stopped) {
            Some(Cut::Cancelled { .. } | Cut::Thrown { .. }) => Some(THROWN_AWAY.to_string()),
            Some(Cut::Heard { heard, unheard }) => Some(heard_in_part(&heard, &unheard)),
            None => None,
        };
        self.pending.push(text.to_string());
        let message = message(note, &self.pending);
        self.ask(message, parts)
    }

    fn speak(&mut self, sentences: Vec<String>, at: NaiveDateTime, parts: &mut Parts) {
        parts.mouth.speak(&sentences);
        self.talk(&sentences);
        self.flight = Flight::Speaking {
            sentences,
            since: at,
        };
    }

    /// Moves what is in flight on: a reply that came is printed and spoken (held while paused), a
    /// reply fully spoken stands (its words are answered), an announcement that ended frees the
    /// loop.
    fn advance(
        &mut self,
        conversation: &mut Option<Conversation>,
        parts: &mut Parts,
    ) -> crate::Result<()> {
        let now = self.now;
        if let Flight::Thinking { .. } = self.flight
            && let Some(brain) = parts.brain.as_deref_mut()
            && let Some(answer) = brain.poll()
        {
            match answer {
                Ok(reply) => {
                    inspect(conversation, parts)?;
                    writeln!(parts.out, "iter: {reply}")?;
                    written(conversation, now, &reply, parts)?;
                    if self.paused {
                        self.flight = Flight::Held {
                            sentences: sentences(&reply),
                        };
                    } else {
                        self.speak(sentences(&reply), now, parts);
                    }
                }
                Err(e) => self.failed(&e, parts)?,
            }
        }
        if let Flight::Speaking { sentences, .. } | Flight::Announcing { sentences } = &self.flight
            && parts.mouth.poll() >= sentences.len()
        {
            let reply = matches!(self.take_flight(), Flight::Speaking { .. });
            if reply {
                self.pending.clear();
            }
        }
        Ok(())
    }
}

/// Prints once per conversation how to open the agent's session by hand.
fn inspect(conversation: &mut Option<Conversation>, parts: &mut Parts) -> crate::Result<()> {
    if let Some(c) = conversation.as_mut()
        && !c.inspected
        && let Some(id) = parts.brain.as_deref().and_then(|b| b.session())
    {
        c.inspected = true;
        writeln!(
            parts.out,
            "(open this conversation: {})",
            inspect_line(parts.transcripts, &id)
        )?;
    }
    Ok(())
}

/// Writes the user's words said (or typed) at `at`, opening a conversation if none is open.
fn said(
    conversation: &mut Option<Conversation>,
    at: NaiveDateTime,
    text: &str,
    parts: &mut Parts,
) -> crate::Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let c = conversation.get_or_insert_with(|| {
        if let Some(brain) = parts.brain.as_deref_mut()
            && brain.session().is_some()
        {
            brain.forget();
        }
        Conversation {
            transcript: Transcript::new(parts.transcripts, at),
            last: at,
            inspected: false,
        }
    });
    c.transcript.append(at, text)?;
    c.last = at;
    writeln!(parts.out, "you: {text}")?;
    Ok(())
}

/// Writes a reply that came at `at` to the conversation's transcript, and its session under the
/// heading (once).
fn written(
    conversation: &mut Option<Conversation>,
    at: NaiveDateTime,
    reply: &str,
    parts: &mut Parts,
) -> crate::Result<()> {
    let Some(c) = conversation.as_mut() else {
        return Ok(());
    };
    if let Some(id) = parts.brain.as_deref().and_then(|b| b.session()) {
        c.transcript.set_session(&id)?;
    }
    c.transcript.reply(at, reply)?;
    Ok(())
}

/// Runs until `heard` ends, then closes the conversation in progress.
pub fn run(heard: impl IntoIterator<Item = Heard>, mut parts: Parts) -> crate::Result<()> {
    let close_after = chrono::Duration::from_std(CLOSE_AFTER).expect("ten minutes");
    let poll_every = chrono::Duration::from_std(POLL_EVERY).expect("ten seconds");
    let mut conversation: Option<Conversation> = None;
    let mut polled: Option<NaiveDateTime> = None;
    let mut announcer = Announcer::default();
    let mut state = State {
        flight: Flight::Idle,
        pending: Vec::new(),
        speaking: false,
        typed: Vec::new(),
        paused: false,
        now: NaiveDateTime::default(),
        hushed: None,
        barged: false,
        stopped: None,
        echo_turn: false,
        said: Vec::new(),
    };
    let mut shown: Option<Activity> = None;
    show(&mut shown, &state, parts.transcripts);
    for item in heard {
        let at = item.at();
        // a turn is stamped when its words were said, before the items around it
        state.now = state.now.max(at);
        let current = state.now;
        if conversation
            .as_ref()
            .is_some_and(|c| at - c.last >= close_after)
        {
            close(conversation.take(), &mut parts);
            // the next conversation is a fresh agent session (R4b): a lone stop's note and the
            // words never answered belong to the one that closed
            state.stopped = None;
            state.pending.clear();
            // the close said `ingesting`: the next show says what the loop does again
            shown = None;
        }
        let paused = listen_state::is_paused(parts.transcripts);
        if paused && !state.paused {
            state.pause(&mut parts);
            // paused: the words heard so far are forgotten with the turn they began
            listen_state::clear_heard(parts.transcripts);
        } else if !paused && state.paused {
            state.resume(&mut parts);
        }
        // only when nothing is in flight and nobody speaks: an announcement never talks over
        // the user, and a task still waiting is found by the next poll
        if matches!(state.flight, Flight::Idle)
            && !state.speaking
            && !state.paused
            && polled.is_none_or(|p| current - p >= poll_every)
        {
            polled = Some(current);
            let lines: Vec<String> = announcer
                .update(&parts.watch.awaiting())
                .iter()
                .map(|label| format!("{label} is waiting for you."))
                .collect();
            if !lines.is_empty() {
                for line in &lines {
                    writeln!(parts.out, "{line}")?;
                }
                state.announce(lines, &mut parts);
            }
        }
        match item {
            Heard::Quiet { .. } => {}
            // paused: the ears' audio is dropped, the loop hears nothing
            Heard::Speech { .. }
            | Heard::Words { .. }
            | Heard::Draft { .. }
            | Heard::Turn { .. }
                if state.paused => {}
            Heard::Speech { at } => state.speech(at, &mut parts),
            Heard::Words { at, text } => state.words(at, &text, &mut parts),
            // a failed write only leaves the web's draft behind; it never stops the loop
            Heard::Draft { text, .. } => {
                let _ = listen_state::write_heard(parts.transcripts, &text);
            }
            Heard::Turn { at, text } => {
                state.speaking = false;
                // the turn's own line takes over from the draft (also when it is dropped)
                listen_state::clear_heard(parts.transcripts);
                let text = text.trim();
                // a turn begun while iter talked that is only its words heard back is dropped:
                // not written, not sent, nothing cut (the ears give such a turn no words, task
                // 442; this keeps it from cutting the reply that still plays)
                let echo = std::mem::take(&mut state.echo_turn) && is_echo(text, &state.said);
                if !echo {
                    said(&mut conversation, at, text, &mut parts)?;
                    state.turn(at, text, &mut parts)?;
                }
            }
            Heard::Typed { at, text } => {
                let text = text.trim();
                if !text.is_empty() {
                    said(&mut conversation, at, text, &mut parts)?;
                    state.typed.push(text.to_string());
                }
            }
        }
        state.advance(&mut conversation, &mut parts)?;
        if matches!(state.flight, Flight::Idle)
            && !state.speaking
            && !state.paused
            && !state.typed.is_empty()
        {
            let typed = std::mem::take(&mut state.typed).join(" ");
            state.turn(current, &typed, &mut parts)?;
            state.advance(&mut conversation, &mut parts)?;
        }
        parts.talking.store(state.talking(), Ordering::SeqCst);
        show(&mut shown, &state, parts.transcripts);
    }
    parts.talking.store(false, Ordering::SeqCst);
    // the end of the input: a reply being thought is waited for and printed, nothing more spoken
    match state.flight {
        Flight::Thinking { .. } => {
            if let Some(brain) = parts.brain.as_deref_mut() {
                match brain.wait() {
                    Ok(reply) => {
                        inspect(&mut conversation, &mut parts)?;
                        writeln!(parts.out, "iter: {reply}")?;
                        written(&mut conversation, state.now, &reply, &mut parts)?;
                    }
                    Err(e) => writeln!(parts.out, "error: {e}")?,
                }
            }
        }
        Flight::Speaking { .. } | Flight::Announcing { .. } => {
            parts.mouth.stop();
        }
        Flight::Idle | Flight::Interrupted(_) | Flight::Held { .. } => {}
    }
    close(conversation, &mut parts);
    listen_state::clear_activity(parts.transcripts);
    Ok(())
}

/// Closes a conversation with turns in it: asks the agent, in the same session, which projects it
/// was about, then hands the transcript and the answer's lines to `on_close`. The answer is
/// neither written, printed nor spoken.
fn close(conversation: Option<Conversation>, parts: &mut Parts) {
    let Some(c) = conversation.filter(|c| c.transcript.turns() > 0) else {
        return;
    };
    // the chat's mic mode says "Ingesting" while the conversation goes to the wiki (task 358,
    // R27); a failed write only leaves the button behind
    let _ = listen_state::write_activity(parts.transcripts, Activity::Ingesting);
    let mut names = Vec::new();
    if let Some(brain) = parts.brain.as_deref_mut()
        && brain.session().is_some()
    {
        brain.cancel();
        match brain.ask(PROJECTS_QUESTION).and_then(|()| brain.wait()) {
            Ok(answer) => {
                names = answer
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(String::from)
                    .collect()
            }
            Err(e) => eprintln!("warning: could not ask the agent which projects: {e}"),
        }
    }
    (parts.on_close)(c.transcript.path(), &names);
}
