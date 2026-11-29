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

/// What a running listen is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Waiting for the user to speak.
    Listening,
    /// A turn is with the brain.
    Thinking,
    /// The mouth speaks (a reply or an announcement).
    Talking,
}

impl Activity {
    /// The word in the state file (and in `/voice/now`).
    pub fn word(self) -> &'static str {
        match self {
            Activity::Listening => "listening",
            Activity::Thinking => "thinking",
            Activity::Talking => "talking",
        }
    }

    fn parse(word: &str) -> Option<Activity> {
        [Activity::Listening, Activity::Thinking, Activity::Talking]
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

/// Removes the state file (a listen ending).
pub fn clear_activity(transcripts: &Path) {
    let _ = std::fs::remove_file(state_file(transcripts));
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
