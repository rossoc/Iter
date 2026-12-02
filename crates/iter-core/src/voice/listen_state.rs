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

/// Removes the state file, the draft and the pause flag (a listen ending: the next one does not
/// start paused).
pub fn clear_activity(transcripts: &Path) {
    let _ = std::fs::remove_file(state_file(transcripts));
    clear_heard(transcripts);
    resume(transcripts);
}

/// The words heard so far of the user's turn to come, in `<transcripts>/listen.heard` (task 357):
/// written by the loop on each draft, removed when the turn comes, on a pause and at the end.
pub fn heard_file(transcripts: &Path) -> PathBuf {
    transcripts.join("listen.heard")
}

/// Writes the draft (written whole, then renamed, so a reader never sees half of it).
pub fn write_heard(transcripts: &Path, text: &str) -> Result<()> {
    std::fs::create_dir_all(transcripts)?;
    let tmp = transcripts.join(".listen.heard");
    std::fs::write(&tmp, format!("{text}\n"))?;
    std::fs::rename(&tmp, heard_file(transcripts))?;
    Ok(())
}

/// The draft of the running listen, trimmed; `""` when none runs, it is paused, or it has no
/// draft.
pub fn heard(transcripts: &Path) -> String {
    if running(transcripts).is_none() || is_paused(transcripts) {
        return String::new();
    }
    std::fs::read_to_string(heard_file(transcripts))
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

/// Removes the draft (none is no error).
pub fn clear_heard(transcripts: &Path) {
    let _ = std::fs::remove_file(heard_file(transcripts));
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
        let mut held = holds();
        if let Some(n) = held.get_mut(&self.dir) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                held.remove(&self.dir);
            }
        }
        let me = std::process::id();
        let mut pids = live_lines(&self.dir);
        if let Some(i) = pids.iter().position(|&p| p == me) {
            pids.remove(i);
        }
        let _ = write_lines(&self.dir, &pids);
    }
}

/// How many [`IngestHold`]s this process has on each transcripts folder: a line of its own pid
/// beyond those is one its parent handed it at spawn (task 373), which a new hold adopts. The
/// lock also keeps this process's writes of the marker one at a time.
fn holds() -> std::sync::MutexGuard<'static, std::collections::HashMap<PathBuf, usize>> {
    static HOLDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, usize>>> =
        std::sync::OnceLock::new();
    HOLDS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The pids of the marker whose process is alive (dead pids and lines without a number dropped:
/// task 373, R4).
fn live_lines(transcripts: &Path) -> Vec<u32> {
    std::fs::read_to_string(ingest_file(transcripts))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .filter(|&pid| alive(pid))
        .collect()
}

/// Writes the marker whole (to a file of this process's, then renamed, so a reader never sees
/// half of it); with no pid, the file goes.
fn write_lines(transcripts: &Path, pids: &[u32]) -> Result<()> {
    let path = ingest_file(transcripts);
    if pids.is_empty() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => return Ok(()),
        }
    }
    std::fs::create_dir_all(transcripts)?;
    let tmp = transcripts.join(format!(".ingest.pid.{}", std::process::id()));
    let body: String = pids.iter().map(|p| format!("{p}\n")).collect();
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Writes `pid`, a closing ingest just spawned, as a line of the ingest marker (task 373, R1): the
/// chat says Ingesting from the spawn on, not only once the child has started up and taken its
/// hold, which adopts this line. A pid already there is not written twice (the child may have
/// been quicker).
pub fn hand_ingest(transcripts: &Path, pid: u32) -> Result<()> {
    let _held = holds();
    let mut pids = live_lines(transcripts);
    if !pids.contains(&pid) {
        pids.push(pid);
    }
    write_lines(transcripts, &pids)
}

/// Adds this process's id as a line of the ingest marker, for as long as the hold lives; a line
/// its parent handed it at spawn ([`hand_ingest`]) is adopted instead of written again.
pub fn hold_ingest(transcripts: &Path) -> Result<IngestHold> {
    let mut held = holds();
    let me = std::process::id();
    let dir = transcripts.to_path_buf();
    let mut pids = live_lines(transcripts);
    let mine = pids.iter().filter(|&&p| p == me).count();
    if mine <= held.get(&dir).copied().unwrap_or(0) {
        pids.push(me);
    }
    write_lines(transcripts, &pids)?;
    *held.entry(dir.clone()).or_default() += 1;
    Ok(IngestHold { dir })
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
