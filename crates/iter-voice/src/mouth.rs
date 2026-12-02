//! The mouth: macOS `say`, or nothing (`--quiet`). It speaks a reply with one `say
//! --interactive` (a new `say` per sentence put a ~0.7 s pause at every full stop, task 356) and
//! counts the line breaks it writes, one per sentence finished, so what the user heard is known to
//! the sentence. It never blocks: `speak` starts, `poll` counts, `stop` cuts. The microphone stays open meanwhile: on loudspeakers it
//! hears this voice, which the loop tells from the user by its words (task 402, `echo`).

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;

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
    /// How many are fully spoken so far.
    fn poll(&mut self) -> usize;
    /// Cuts what is being spoken, so nothing more is; how many were fully spoken.
    fn stop(&mut self) -> usize;
}

/// `say --interactive=bold`, one run per reply, the sentences on standard input one per line (a
/// sentence starting with `-` is no flag). Through a pipe `say --interactive` writes `\n` each
/// time it finishes a line, so a thread counting those line breaks tells how many sentences were
/// heard; the last one, which no line break follows, counts when `say` exits.
pub struct Say {
    program: PathBuf,
    /// The sentences of the reply being spoken.
    count: usize,
    /// How many are fully spoken, once the run ended (exited, killed or never started).
    done: usize,
    running: Option<Child>,
    heard: Arc<AtomicUsize>,
    reader: Option<JoinHandle<()>>,
}

impl Say {
    pub fn new(program: PathBuf) -> Self {
        Say {
            program,
            count: 0,
            done: 0,
            running: None,
            heard: Arc::new(AtomicUsize::new(0)),
            reader: None,
        }
    }

    /// The line breaks counted so far, never more than the sentences.
    fn heard(&self) -> usize {
        self.heard.load(Ordering::SeqCst).min(self.count)
    }

    /// Waits for the reader thread, which ends once `say` and its output are gone.
    fn join_reader(&mut self) {
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }

    /// Counts the whole reply as spoken when its `say` exited.
    fn reap(&mut self) {
        if let Some(child) = &mut self.running
            && !matches!(child.try_wait(), Ok(None))
        {
            self.running = None;
            self.join_reader();
            self.done = self.count;
        }
    }
}

/// One line per sentence: its own line breaks and runs of white space become single spaces.
fn lines(sentences: &[String]) -> String {
    let mut text = String::new();
    for sentence in sentences {
        text.push_str(&sentence.split_whitespace().collect::<Vec<_>>().join(" "));
        text.push('\n');
    }
    text
}

impl Mouth for Say {
    /// Starts one `say` for the whole reply. One that cannot start is warned about and the reply
    /// counts as spoken, so a reply never hangs on a broken `say`.
    fn speak(&mut self, sentences: &[String]) {
        self.stop();
        self.count = sentences.len();
        self.done = 0;
        self.heard = Arc::new(AtomicUsize::new(0));
        let started = Command::new(&self.program)
            .arg("--interactive=bold")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn();
        let mut child = match started {
            Ok(child) => child,
            Err(e) => {
                eprintln!("warning: could not run {}: {e}", self.program.display());
                self.done = self.count;
                return;
            }
        };
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let text = lines(sentences);
        let heard = Arc::clone(&self.heard);
        // off the caller's thread: writing a long reply and reading what `say` writes back both
        // wait on it; reading to the end also keeps `say` from blocking on a full pipe
        self.reader = Some(std::thread::spawn(move || {
            if let Some(mut stdin) = stdin {
                let _ = stdin.write_all(text.as_bytes());
            }
            let Some(mut stdout) = stdout else { return };
            let mut buf = [0u8; 4096];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let breaks = buf[..n].iter().filter(|&&b| b == b'\n').count();
                        heard.fetch_add(breaks, Ordering::SeqCst);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }));
        self.running = Some(child);
    }

    fn poll(&mut self) -> usize {
        self.reap();
        if self.running.is_some() {
            self.heard()
        } else {
            self.done
        }
    }

    fn stop(&mut self) -> usize {
        self.reap();
        if let Some(mut child) = self.running.take() {
            let _ = child.kill();
            let _ = child.wait();
            self.join_reader();
            self.done = self.heard();
        }
        self.done
    }
}

impl Drop for Say {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `--quiet`: the replies are only printed, and done at once. It remembers how many sentences
/// it was given (`Silent::default()` was given none).
#[derive(Default)]
pub struct Silent {
    count: usize,
}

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
