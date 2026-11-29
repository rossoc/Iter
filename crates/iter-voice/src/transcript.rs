//! A conversation's transcript: `<transcripts dir>/YYYY-MM-DD/HHMM.md`, one timestamped line per
//! turn of the user's. Only the user's words: replies and announcements never come here.

use chrono::NaiveDateTime;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The file of a conversation that began at `start`.
pub fn path_for(dir: &Path, start: NaiveDateTime) -> PathBuf {
    dir.join(start.format("%Y-%m-%d").to_string())
        .join(format!("{}.md", start.format("%H%M")))
}

/// One turn: `- HH:MM:SS text`, the text on one line.
pub fn line(at: NaiveDateTime, text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("- {} {words}\n", at.format("%H:%M:%S"))
}

pub struct Transcript {
    path: PathBuf,
    start: NaiveDateTime,
    turns: usize,
}

impl Transcript {
    /// The transcript of a conversation that began at `start`; nothing is written yet.
    pub fn new(dir: &Path, start: NaiveDateTime) -> Self {
        Transcript {
            path: path_for(dir, start),
            start,
            turns: 0,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The turns this conversation wrote.
    pub fn turns(&self) -> usize {
        self.turns
    }

    /// Appends a turn; an empty one is not written. The first makes the folder and, if the file
    /// is new, its heading.
    pub fn append(&mut self, at: NaiveDateTime, text: &str) -> std::io::Result<()> {
        if text.trim().is_empty() {
            return Ok(());
        }
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let mut out = String::new();
        if file.metadata()?.len() == 0 {
            out.push_str(&format!("# {}\n\n", self.start.format("%Y-%m-%d %H:%M")));
        }
        out.push_str(&line(at, text));
        file.write_all(out.as_bytes())?;
        self.turns += 1;
        Ok(())
    }
}
