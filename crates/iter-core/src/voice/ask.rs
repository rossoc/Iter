//! A turn typed with no `iter listen` running: the same voice agent asked once, in the
//! conversation it was last in when that one is still open (its last line within
//! [`CLOSE_AFTER`](super::CLOSE_AFTER) and a session to resume), else in a new one. Both lines go
//! to the transcript. It blocks until the reply came: the web runs it on a thread of its own.

use super::CLOSE_AFTER;
use super::brain::{Session, args, first_message, new_session_id, parse_reply};
use super::transcript::{Transcript, latest};
use crate::error::{IterError, Result};
use chrono::NaiveDateTime;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

/// What a typed turn needs: where the transcripts are (and so where `claude` keeps the
/// sessions), the program (`claude`), the model and the `voice` instruction.
pub struct Ask<'a> {
    pub transcripts: &'a Path,
    pub program: &'a Path,
    pub model: &'a str,
    pub instruction: &'a str,
}

impl Ask<'_> {
    /// Writes `said` at `at`, asks the agent and writes its reply, stamped `at` plus the time it
    /// took, and the session; gives the transcript's path. A failing `claude` is an error, the
    /// user's line written all the same.
    pub fn turn(&self, at: NaiveDateTime, said: &str) -> Result<PathBuf> {
        let close_after = chrono::Duration::from_std(CLOSE_AFTER).expect("ten minutes");
        let open = latest(self.transcripts)?
            .filter(|c| c.session.is_some() && at - c.last_at() < close_after);
        let (mut transcript, id, prompt, resume) = match open {
            Some(c) => (
                Transcript::resume(&c),
                c.session.clone().unwrap_or_default(),
                said.to_string(),
                true,
            ),
            None => (
                Transcript::new(self.transcripts, at),
                new_session_id()?,
                first_message(self.instruction, said),
                false,
            ),
        };
        transcript.append(at, said)?;
        let session = match resume {
            true => Session::Resume(&id),
            false => Session::New(&id),
        };
        let began = Instant::now();
        let (reply, id) = self.run(session, &prompt)?;
        let took = chrono::Duration::from_std(began.elapsed()).unwrap_or_default();
        transcript.set_session(&id)?;
        transcript.reply(at + took, &reply)?;
        Ok(transcript.path().to_path_buf())
    }

    /// One run of `claude` in the transcripts folder, the prompt on standard input.
    fn run(&self, session: Session, prompt: &str) -> Result<(String, String)> {
        std::fs::create_dir_all(self.transcripts)?;
        let mut command = Command::new(self.program);
        command
            .args(args(self.model, session))
            .current_dir(self.transcripts)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // a process group of its own, as the listen brain's: the terminal's Ctrl-C to `iter serve`
        // must not reach claude, so the reply still comes and lands in the transcript (task 353)
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().map_err(|source| IterError::Spawn {
            tool: "claude",
            source,
        })?;
        if let Some(mut stdin) = child.stdin.take() {
            // a claude that exits early closes the pipe: its exit status says why
            let _ = stdin.write_all(prompt.as_bytes());
        }
        let out = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() && stdout.trim().is_empty() {
            return Err(IterError::CommandFailed(format!(
                "claude {}: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        parse_reply(&stdout)
    }
}
