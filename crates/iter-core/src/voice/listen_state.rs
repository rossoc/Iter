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
