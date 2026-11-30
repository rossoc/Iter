//! Whether `iter listen` runs: it holds `<transcripts>/listen.pid` (its process id) while it runs,
//! and writes what it prints to `<transcripts>/listen.log` when the web started it. A pid file
//! whose process is gone, or that holds no number, is no running listen.

use crate::error::{IterError, Result};
use std::path::{Path, PathBuf};

/// The pid file of a running listen.
pub fn pid_file(transcripts: &Path) -> PathBuf {
    transcripts.join("listen.pid")
}

/// Where a listen the web started writes its output.
pub fn log_file(transcripts: &Path) -> PathBuf {
    transcripts.join("listen.log")
}

/// What a running listen is doing, in `<transcripts>/listen.state` (task 351): the web's button
/// shows it.
pub fn state_file(transcripts: &Path) -> PathBuf {
    transcripts.join("listen.state")
}

/// The flag that pauses the whole loop (task 351, R30): the web's pause writes it, its resume
/// removes it; while it is there the loop hears nothing and says nothing.
pub fn paused_file(transcripts: &Path) -> PathBuf {
    transcripts.join("listen.paused")
}

/// Whether the loop is asked to pause.
pub fn is_paused(transcripts: &Path) -> bool {
    paused_file(transcripts).exists()
}

/// Asks the loop to pause.
pub fn pause(transcripts: &Path) -> Result<()> {
    std::fs::create_dir_all(transcripts)?;
    std::fs::write(paused_file(transcripts), "")?;
    Ok(())
}

/// Asks the loop to go on (no flag is no error).
pub fn resume(transcripts: &Path) {
    let _ = std::fs::remove_file(paused_file(transcripts));
}

/// What a running listen is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Waiting for the user to speak.
    Listening,
    /// A turn is with the brain.
    Thinking,
    /// The mouth speaks (a reply or an announcement).
    Talking,
    /// Paused (R30): nothing heard, nothing said until the resume.
    Paused,
    /// The closing wiki ingest of a conversation runs (task 358, R27).
    Ingesting,
}

impl Activity {
    /// The word in the state file (and in `/voice/now`).
    pub fn word(self) -> &'static str {
        match self {
            Activity::Listening => "listening",
            Activity::Thinking => "thinking",
            Activity::Talking => "talking",
            Activity::Paused => "paused",
            Activity::Ingesting => "ingesting",
        }
    }

    fn parse(word: &str) -> Option<Activity> {
        [
            Activity::Listening,
            Activity::Thinking,
            Activity::Talking,
            Activity::Paused,
            Activity::Ingesting,
        ]
        .into_iter()
        .find(|a| a.word() == word)
    }
}

/// Writes what the listen is doing (written whole, then renamed, so a reader never sees half a
/// word).
pub fn write_activity(transcripts: &Path, activity: Activity) -> Result<()> {
    std::fs::create_dir_all(transcripts)?;
    let tmp = transcripts.join(".listen.state");
    std::fs::write(&tmp, format!("{}\n", activity.word()))?;
    std::fs::rename(&tmp, state_file(transcripts))?;
    Ok(())
}

/// What the running listen is doing; `None` when none runs, or its state file is missing or
/// holds no known word.
pub fn activity(transcripts: &Path) -> Option<Activity> {
    running(transcripts)?;
    let text = std::fs::read_to_string(state_file(transcripts)).ok()?;
    Activity::parse(text.trim())
}

/// The microphone's input level a running listen writes a few times a second (task 358, R28):
/// one decimal number from 0 to 1, as the state file holds one word.
pub fn level_file(transcripts: &Path) -> PathBuf {
    transcripts.join("listen.level")
}

/// Writes the microphone's level, kept within 0 and 1 (written whole, then renamed, so a reader
/// never sees half a number).
pub fn write_level(transcripts: &Path, level: f32) -> Result<()> {
    let level = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    };
    std::fs::create_dir_all(transcripts)?;
    let tmp = transcripts.join(".listen.level");
    std::fs::write(&tmp, format!("{level:.3}\n"))?;
    std::fs::rename(&tmp, level_file(transcripts))?;
    Ok(())
}

/// The microphone's last level, 0 to 1; 0 (silence) with no file or no number in it.
pub fn level(transcripts: &Path) -> f32 {
    std::fs::read_to_string(level_file(transcripts))
        .ok()
        .and_then(|t| t.trim().parse::<f32>().ok())
        .filter(|l| l.is_finite())
        .map_or(0.0, |l| l.clamp(0.0, 1.0))
}

/// Removes the state file, the level file and the pause flag (a listen ending: the next one does
/// not start paused, and no meter shows an old level).
pub fn clear_activity(transcripts: &Path) {
    let _ = std::fs::remove_file(state_file(transcripts));
    let _ = std::fs::remove_file(level_file(transcripts));
    resume(transcripts);
}

/// The marker of the closing wiki ingests (task 358, R32): one process id per line, each line
/// held by a detached `iter wiki ingest --transcript` for its run. It is not the listen's: the
/// ingest outlives the listen that handed it the conversation, and a listen ending leaves it.
pub fn ingest_file(transcripts: &Path) -> PathBuf {
    transcripts.join("ingest.pid")
}

/// Whether a closing ingest runs: a line of the marker names a live process (a dead pid, as of
/// an ingest killed, or a line without a number does not count).
pub fn ingesting(transcripts: &Path) -> bool {
    std::fs::read_to_string(ingest_file(transcripts)).is_ok_and(|text| {
        text.lines()
            .filter_map(|l| l.trim().parse::<u32>().ok())
            .any(alive)
    })
}

/// A line of the ingest marker held by this process; dropped, that one line goes (and the file
/// with its last line).
#[derive(Debug)]
pub struct IngestHold {
    dir: PathBuf,
}

impl Drop for IngestHold {
    fn drop(&mut self) {
        let path = ingest_file(&self.dir);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let me = std::process::id().to_string();
        let mut gone = false;
        let kept: Vec<&str> = text
            .lines()
            .filter(|l| {
                let l = l.trim();
                if l.is_empty() {
                    return false;
                }
                if !gone && l == me {
                    gone = true;
                    return false;
                }
                true
            })
            .collect();
        if kept.is_empty() {
            let _ = std::fs::remove_file(&path);
            return;
        }
        let tmp = self.dir.join(format!(".ingest.pid.{me}"));
        let body: String = kept.iter().map(|l| format!("{l}\n")).collect();
        if std::fs::write(&tmp, body).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Adds this process's id as a line of the ingest marker, for as long as the hold lives.
pub fn hold_ingest(transcripts: &Path) -> Result<IngestHold> {
    use std::io::Write;
    std::fs::create_dir_all(transcripts)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ingest_file(transcripts))?;
    writeln!(file, "{}", std::process::id())?;
    Ok(IngestHold {
        dir: transcripts.to_path_buf(),
    })
}

/// Whether process `pid` is alive (`kill(pid, 0)`: it exists, ours to signal or not).
fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 sends nothing; it only checks that the process exists.
    let found = unsafe { libc::kill(pid, 0) } == 0;
    found || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The pid of the running listen, if one runs.
pub fn running(transcripts: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(pid_file(transcripts)).ok()?;
    let pid = text.trim().parse::<u32>().ok()?;
    alive(pid).then_some(pid)
}

/// The pid file held by this process; dropped, the file goes.
#[derive(Debug)]
pub struct Claim {
    path: PathBuf,
}

impl Drop for Claim {
    fn drop(&mut self) {
        release_file(&self.path);
    }
}

/// Removes the pid file if it holds this process's pid: what a listen leaving at once (a Ctrl-C
/// while it loads, or a second one) does instead of dropping its [`Claim`].
pub fn release(transcripts: &Path) {
    release_file(&pid_file(transcripts));
}

fn release_file(path: &Path) {
    let ours =
        std::fs::read_to_string(path).is_ok_and(|t| t.trim() == std::process::id().to_string());
    if ours {
        let _ = std::fs::remove_file(path);
        if let Some(dir) = path.parent() {
            clear_activity(dir);
        }
    }
}

/// Writes this process's pid as the running listen's; refused while another one runs. A stale
/// file is taken over.
pub fn claim(transcripts: &Path) -> Result<Claim> {
    if let Some(pid) = running(transcripts) {
        return Err(IterError::CommandFailed(format!(
            "`iter listen` already runs (pid {pid}, {})",
            pid_file(transcripts).display()
        )));
    }
    std::fs::create_dir_all(transcripts)?;
    let path = pid_file(transcripts);
    std::fs::write(&path, format!("{}\n", std::process::id()))?;
    Ok(Claim { path })
}

/// Asks the running listen to close its conversation and stop (SIGINT, its Ctrl-C); `false`
/// when none runs.
pub fn stop(transcripts: &Path) -> bool {
    running(transcripts).is_some_and(interrupt)
}

/// Sends SIGINT (Ctrl-C) to process `pid`; `false` when it could not.
pub fn interrupt(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: sends SIGINT to one process; touches no memory.
    unsafe { libc::kill(pid, libc::SIGINT) == 0 }
}

/// Removes a pid file that names a process that is gone (a listen killed before it could remove
/// it); `true` when it did. An empty or unreadable file is left alone: a listen may be writing it.
pub fn clear_stale(transcripts: &Path) -> bool {
    let path = pid_file(transcripts);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return false;
    };
    !alive(pid) && std::fs::remove_file(&path).is_ok()
}
