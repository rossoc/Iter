//! The loop: take what was heard, append a turn to the transcript, ask the brain, print and speak
//! the reply; between turns, ask the watch every [`POLL_EVERY`] which tasks wait for the user and
//! close the conversation after [`CLOSE_AFTER`] without a turn. Everything it touches is a seam,
//! so the tests run it with fakes.

use crate::awaiting::Announcer;
use crate::brain::{Brain, inspect_line};
use crate::mouth::Mouth;
use crate::transcript::Transcript;
use chrono::NaiveDateTime;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// The silence that closes a conversation.
pub const CLOSE_AFTER: Duration = Duration::from_secs(600);

/// How often the awaiting tasks are asked for (a poll reaches tmux and the database).
pub const POLL_EVERY: Duration = Duration::from_secs(10);

/// The last turn of a conversation, the program's and not the user's: which projects it was
/// about, so that its transcript goes to their wikis. Never written to the transcript.
pub const PROJECTS_QUESTION: &str = "The conversation is closing. Which of iter's projects was \
     it about? Answer with only their names exactly as `iter project list` writes them, one per \
     line, and nothing else; if none, answer with nothing.";

/// What the ears give: a turn of speech, or word that time passed with none.
pub enum Heard {
    Turn { at: NaiveDateTime, text: String },
    Quiet { at: NaiveDateTime },
}

impl Heard {
    fn at(&self) -> NaiveDateTime {
        match self {
            Heard::Turn { at, .. } | Heard::Quiet { at } => *at,
        }
    }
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
}

struct Conversation {
    transcript: Transcript,
    last: NaiveDateTime,
    inspected: bool,
}

/// Runs until `heard` ends, then closes the conversation in progress.
pub fn run(heard: impl IntoIterator<Item = Heard>, mut parts: Parts) -> crate::Result<()> {
    let close_after = chrono::Duration::from_std(CLOSE_AFTER).expect("ten minutes");
    let poll_every = chrono::Duration::from_std(POLL_EVERY).expect("ten seconds");
    let mut conversation: Option<Conversation> = None;
    let mut polled: Option<NaiveDateTime> = None;
    let mut announcer = Announcer::default();
    for item in heard {
        let at = item.at();
        if conversation
            .as_ref()
            .is_some_and(|c| at - c.last >= close_after)
        {
            close(conversation.take(), &mut parts);
        }
        if polled.is_none_or(|p| at - p >= poll_every) {
            polled = Some(at);
            for label in announcer.update(&parts.watch.awaiting()) {
                let line = format!("{label} is waiting for you.");
                writeln!(parts.out, "{line}")?;
                parts.mouth.say(&line);
            }
        }
        let Heard::Turn { at, text } = item else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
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
        c.transcript.append(at, &text)?;
        c.last = at;
        writeln!(parts.out, "you: {}", text.trim())?;
        let Some(brain) = parts.brain.as_deref_mut() else {
            continue;
        };
        match brain.reply(text.trim()) {
            Ok(reply) => {
                if !c.inspected
                    && let Some(id) = brain.session()
                {
                    c.inspected = true;
                    writeln!(
                        parts.out,
                        "(open this conversation: {})",
                        inspect_line(parts.transcripts, &id)
                    )?;
                }
                writeln!(parts.out, "iter: {reply}")?;
                parts.mouth.say(&reply);
            }
            Err(e) => {
                writeln!(parts.out, "error: {e}")?;
                parts
                    .mouth
                    .say("Sorry, that did not work. The error is printed.");
            }
        }
    }
    close(conversation, &mut parts);
    Ok(())
}

/// Closes a conversation with turns in it: asks the agent, in the same session, which projects it
/// was about, then hands the transcript and the answer's lines to `on_close`. The answer is
/// neither written, printed nor spoken.
fn close(conversation: Option<Conversation>, parts: &mut Parts) {
    let Some(c) = conversation.filter(|c| c.transcript.turns() > 0) else {
        return;
    };
    let mut names = Vec::new();
    if let Some(brain) = parts.brain.as_deref_mut()
        && brain.session().is_some()
    {
        match brain.reply(PROJECTS_QUESTION) {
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
