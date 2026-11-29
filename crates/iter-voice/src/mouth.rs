//! The mouth: macOS `say`, or nothing (`--quiet`). While it speaks, the shared flag is up and the
//! ears drop what the microphone hears, so the assistant does not answer itself.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub trait Mouth {
    fn say(&mut self, text: &str);
}

/// `say`, the text on standard input (a text starting with `-` is no flag).
pub struct Say {
    program: PathBuf,
    speaking: Arc<AtomicBool>,
}

impl Say {
    pub fn new(program: PathBuf, speaking: Arc<AtomicBool>) -> Self {
        Say { program, speaking }
    }
}

impl Mouth for Say {
    fn say(&mut self, text: &str) {
        self.speaking.store(true, Ordering::SeqCst);
        let spoken = Command::new(&self.program)
            .stdin(Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                if let Some(mut stdin) = child.stdin.take() {
                    stdin.write_all(text.as_bytes())?;
                }
                child.wait()
            });
        self.speaking.store(false, Ordering::SeqCst);
        if let Err(e) = spoken {
            eprintln!("warning: could not run {}: {e}", self.program.display());
        }
    }
}

/// `--quiet`: the replies are only printed.
pub struct Silent;

impl Mouth for Silent {
    fn say(&mut self, _: &str) {}
}
