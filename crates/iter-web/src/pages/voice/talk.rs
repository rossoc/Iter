//! `POST /voice/listen/start` and `/voice/listen/stop`: Talk starts `iter listen` detached (its
//! output in `<transcripts>/listen.log`) and stops it with SIGINT, as Ctrl-C does, so it closes
//! the conversation politely. A start while one runs starts nothing; a stop while it still loads
//! (no pid file yet) signals the child this server started. `$ITER_LISTEN_PROGRAM` names a
//! program to start instead of `<this iter> listen` (the tests' stand-in).
//!
//! `POST /voice/listen/pause` and `/voice/listen/resume` (task 351, R30) pause the whole loop by
//! a flag, `<transcripts>/listen.paused`, which the loop reads each item; a pause with no loop
//! running is a 409 the chat says in a toast. A stop takes the flag away, since a loop killed
//! before its claim dropped cannot.

use super::{navigation, transcripts};
use crate::{assets::json, prelude::*};
use iter_core::voice::listen_state;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use topcoat::router::{StatusCode, response::IntoResponse};

/// The loop this server started and has not seen exit: it counts as running before it wrote
/// its pid file.
static STARTED: Mutex<Option<u32>> = Mutex::new(None);

/// A loop died without removing its pid file (found by `/voice/now`); cleared by the next start.
static EXITED: AtomicBool = AtomicBool::new(false);

/// The pid of the loop this server started, while it has not exited.
fn started() -> Option<u32> {
    STARTED.lock().ok().and_then(|s| *s)
}

/// Whether the loop this server started is still loading: alive, its pid file not written yet.
pub(super) fn starting(dir: &Path) -> bool {
    started().is_some() && listen_state::running(dir).is_none()
}

/// Removes a pid file whose loop is gone and remembers it until the next start; `true` while
/// remembered.
pub(super) fn exited(dir: &Path) -> bool {
    if listen_state::clear_stale(dir) {
        EXITED.store(true, Ordering::SeqCst);
    }
    EXITED.load(Ordering::SeqCst)
}

fn answer(cx: &Cx, listening: bool) -> Result<Response> {
    if navigation(cx) {
        return Err(see_other("/voice").into());
    }
    json(
        cx,
        serde_json::json!({ "listening": listening }).to_string(),
        false,
    )
}

/// `iter listen`, or the program `$ITER_LISTEN_PROGRAM` names.
fn program() -> std::io::Result<Command> {
    if let Some(program) = std::env::var_os("ITER_LISTEN_PROGRAM") {
        return Ok(Command::new(program));
    }
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("listen");
    Ok(command)
}

/// Starts the loop detached, its output to `listen.log` (emptied first: the last line is this
/// run's); a thread reaps it when it exits.
fn spawn(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let log = std::fs::File::create(listen_state::log_file(dir))?;
    let mut command = program()?;
    command
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // a process group of its own: the server's Ctrl-C does not reach it
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    let pid = child.id();
    if let Ok(mut started) = STARTED.lock() {
        *started = Some(pid);
    }
    std::thread::spawn(move || {
        let _ = child.wait();
        if let Ok(mut started) = STARTED.lock()
            && *started == Some(pid)
        {
            *started = None;
        }
    });
    Ok(())
}

#[route(POST "/voice/listen/start")]
pub(super) async fn start(cx: &Cx) -> Result<Response> {
    let dir = transcripts()?;
    if listen_state::running(&dir).is_none() && started().is_none() {
        EXITED.store(false, Ordering::SeqCst);
        spawn(&dir)?;
    }
    answer(cx, true)
}

/// SIGINT to the loop holding the pid file, and to the one this server started if that is
/// another process (still loading, no pid file yet): once each, since a second SIGINT to the
/// same loop makes it leave at once instead of closing the conversation.
#[route(POST "/voice/listen/stop")]
pub(super) async fn stop(cx: &Cx) -> Result<Response> {
    let running = listen_state::running(&transcripts()?);
    if let Some(pid) = running {
        listen_state::interrupt(pid);
    }
    if let Some(pid) = started().filter(|p| Some(*p) != running) {
        listen_state::interrupt(pid);
    }
    listen_state::resume(&transcripts()?);
    answer(cx, false)
}

fn paused(cx: &Cx, paused: bool) -> Result<Response> {
    if navigation(cx) {
        return Err(see_other("/voice").into());
    }
    json(
        cx,
        serde_json::json!({ "paused": paused }).to_string(),
        false,
    )
}

/// Pauses the running loop: it hears nothing and says nothing until the resume.
#[route(POST "/voice/listen/pause")]
pub(super) async fn pause(cx: &Cx) -> Result<Response> {
    let dir = transcripts()?;
    if listen_state::running(&dir).is_none() {
        return (StatusCode::CONFLICT, "iter listen is not running.").into_response(cx);
    }
    listen_state::pause(&dir)?;
    paused(cx, true)
}

/// Lets the loop go on: it says what the pause held back, then listens.
#[route(POST "/voice/listen/resume")]
pub(super) async fn resume(cx: &Cx) -> Result<Response> {
    listen_state::resume(&transcripts()?);
    paused(cx, false)
}
