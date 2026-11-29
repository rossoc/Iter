//! The mouth: macOS `say`, or nothing (`--quiet`). It speaks a sentence per `say`, so what the
//! user heard is known to the sentence, and it never blocks: `speak` starts, `poll` moves on to
//! the next sentence, `stop` cuts it. The microphone stays open meanwhile (headphones assumed).

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

/// `text` cut after each `.`, `?` or `!` that white space follows, trimmed, empty pieces dropped.
pub fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let ends = matches!(c, '.' | '?' | '!')
            && chars.peek().is_some_and(|(_, next)| next.is_whitespace());
        if ends {
            out.push(text[start..i + c.len_utf8()].trim().to_string());
            start = i + c.len_utf8();
        }
    }
    out.push(text[start..].trim().to_string());
    out.retain(|s| !s.is_empty());
    out
}

pub trait Mouth {
    /// Starts speaking `sentences` (replacing what was being spoken) and returns at once.
    fn speak(&mut self, sentences: &[String]);
    /// Starts the next sentence when the last one ended; how many are fully spoken.
    fn poll(&mut self) -> usize;
    /// Cuts the sentence being spoken and starts no other; how many were fully spoken.
    fn stop(&mut self) -> usize;
}

/// `say`, one run per sentence, the text on standard input (a sentence starting with `-` is no
/// flag).
pub struct Say {
    program: PathBuf,
    sentences: Vec<String>,
    done: usize,
    running: Option<Child>,
}

impl Say {
    pub fn new(program: PathBuf) -> Self {
        Say {
            program,
            sentences: Vec::new(),
            done: 0,
            running: None,
        }
    }

    /// Starts the next sentence if none runs and one is left. One that cannot be spoken is
    /// warned about and counted as spoken, so a reply never hangs on a broken `say`.
    fn next(&mut self) {
        while self.running.is_none() && self.done < self.sentences.len() {
            let text = &self.sentences[self.done];
            let started = Command::new(&self.program)
                .stdin(Stdio::piped())
                .spawn()
                .and_then(|mut child| {
                    if let Some(mut stdin) = child.stdin.take() {
                        stdin.write_all(text.as_bytes())?;
                    }
                    Ok(child)
                });
            match started {
                Ok(child) => self.running = Some(child),
                Err(e) => {
                    eprintln!("warning: could not run {}: {e}", self.program.display());
                    self.done += 1;
                }
            }
        }
    }

    /// Counts the running sentence when its `say` exited.
    fn reap(&mut self) {
        if let Some(child) = &mut self.running
            && !matches!(child.try_wait(), Ok(None))
        {
            self.running = None;
            self.done += 1;
        }
    }
}

impl Mouth for Say {
    fn speak(&mut self, sentences: &[String]) {
        self.stop();
        self.sentences = sentences.to_vec();
        self.done = 0;
        self.next();
    }

    fn poll(&mut self) -> usize {
        self.reap();
        self.next();
        self.done
    }

    fn stop(&mut self) -> usize {
        self.reap();
        if let Some(mut child) = self.running.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.sentences.truncate(self.done);
        self.done
    }
}

impl Drop for Say {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `--quiet`: the replies are only printed, and done at once. It remembers how many sentences
/// it was given, so it is a struct with a field; the constant of the same name lets it be written
/// `Silent` like a unit struct.
pub struct Silent {
    count: usize,
}

/// A `Silent` mouth that was given nothing yet.
#[allow(non_upper_case_globals)]
pub const Silent: Silent = Silent { count: 0 };

impl Mouth for Silent {
    fn speak(&mut self, sentences: &[String]) {
        self.count = sentences.len();
    }

    fn poll(&mut self) -> usize {
        self.count
    }

    fn stop(&mut self) -> usize {
        self.count
    }
}
