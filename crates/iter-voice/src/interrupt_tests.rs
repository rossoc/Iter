//! `iter listen` stops cleanly at any time (R13 of task 347, round 2). The web's Stop is a SIGINT;
//! one sent while whisper loads used to kill `listen` before its Ctrl-C handler existed, leaving
//! `listen.pid` behind (the panel then said "Not listening" beside "loading whisper...").
//!
//! The API these tests expect, in `lib.rs`:
//!
//! - `interrupts(transcripts: &Path) -> Interrupts`: installs the Ctrl-C handler, called right
//!   after `listen_state::claim`, before the instruction and the models. Until `loaded`, a SIGINT
//!   leaves at once: it removes the pid file (when it holds this process's pid) and exits 130.
//! - `Interrupts::loaded(&self) -> Arc<AtomicBool>`: the models are loaded and the loop starts;
//!   from then on a first SIGINT sets the returned flag (the ears stop, the conversation closes
//!   politely) and a second leaves at once, removing the pid file, exit 130.
//!
//! Each test runs again in a child process of this test binary (a SIGINT handler is once per
//! process); the parent signals it and watches it exit.

use iter_core::voice::listen_state;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Set in the child to the scratch transcripts folder: the test body runs there.
const CHILD: &str = "ITER_VOICE_INTERRUPT_CHILD";

/// In the parent: starts test `name` again in a child with a scratch transcripts folder and
/// returns it with the folder. In the child: `None`, and the caller runs its body.
fn child(name: &str) -> Option<(Child, PathBuf)> {
    if std::env::var_os(CHILD).is_some() {
        return None;
    }
    let dir = iter_core::fixtures::scratch(&format!("voice-interrupt-{name}"));
    std::fs::create_dir_all(&dir).expect("scratch folder");
    let test = format!("interrupt_tests::{name}");
    let child = Command::new(std::env::current_exe().expect("the test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, &dir)
        .spawn()
        .expect("the test binary runs");
    Some((child, dir))
}

/// The child's scratch transcripts folder.
fn scratch() -> PathBuf {
    PathBuf::from(std::env::var_os(CHILD).expect("in the child"))
}

/// Waits up to `limit` for `done`, every 20 ms.
fn wait_for(what: &str, limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > limit {
            eprintln!("waited {limit:?} for {what}");
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

fn sigint(child: &Child) {
    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill runs");
    assert!(status.success(), "SIGINT sent");
}

/// The child's exit code if it exits within `limit`; the child is killed otherwise.
fn exits_within(child: &mut Child, limit: Duration) -> Option<i32> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("the child") {
            return Some(status.code().unwrap_or(-1));
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn mark(dir: &Path, name: &str) {
    std::fs::write(dir.join(name), "").expect("marker written");
}

/// R13: a Stop (SIGINT) while the models load leaves at once with 130 and removes the pid file,
/// so the next Talk can start. Fails today: `interrupts` does not exist (the handler is set only
/// once whisper is loaded, and a SIGINT before kills `listen` with its pid file left behind).
#[test]
fn a_stop_while_the_models_load_leaves_at_once_and_frees_the_pid_file() {
    let Some((mut child, dir)) =
        child("a_stop_while_the_models_load_leaves_at_once_and_frees_the_pid_file")
    else {
        let dir = scratch();
        let _claim = listen_state::claim(&dir).expect("the pid file");
        let _interrupts = crate::interrupts(&dir);
        mark(&dir, "ready");
        // the models loading: 30 s that a stop must cut short
        std::thread::sleep(Duration::from_secs(30));
        mark(&dir, "loaded");
        return;
    };
    let ready = wait_for(
        "the child to claim and arm",
        Duration::from_secs(20),
        || dir.join("ready").exists(),
    );
    if !ready {
        let _ = child.kill();
    }
    assert!(ready, "the child never got ready");
    assert!(
        listen_state::pid_file(&dir).exists(),
        "the claim wrote the pid file"
    );
    sigint(&child);
    let code = exits_within(&mut child, Duration::from_secs(2));
    let pid_left = listen_state::pid_file(&dir).exists();
    let loaded = dir.join("loaded").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        code,
        Some(130),
        "a stop during the load leaves at once with 130"
    );
    assert!(!loaded, "the load went on after the stop");
    assert!(!pid_left, "the pid file is left behind");
}

/// R13: once loaded, a first SIGINT asks the loop to close politely (the flag turns true, the
/// process goes on) and a second leaves at once with 130, the pid file removed. Fails today:
/// `interrupts` does not exist.
#[test]
fn once_loaded_a_first_stop_closes_and_a_second_leaves() {
    let Some((mut child, dir)) = child("once_loaded_a_first_stop_closes_and_a_second_leaves")
    else {
        let dir = scratch();
        let _claim = listen_state::claim(&dir).expect("the pid file");
        let interrupts = crate::interrupts(&dir);
        let stop = interrupts.loaded();
        mark(&dir, "ready");
        let start = Instant::now();
        while !stop.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        if stop.load(Ordering::SeqCst) {
            mark(&dir, "closing");
        }
        // closing the conversation: slow enough for the second Ctrl-C
        std::thread::sleep(Duration::from_secs(30));
        return;
    };
    let ready = wait_for(
        "the child to claim and arm",
        Duration::from_secs(20),
        || dir.join("ready").exists(),
    );
    if !ready {
        let _ = child.kill();
    }
    assert!(ready, "the child never got ready");
    sigint(&child);
    let closing = wait_for("the stop flag", Duration::from_secs(3), || {
        dir.join("closing").exists()
    });
    let alive = child.try_wait().expect("the child").is_none();
    if closing && alive {
        sigint(&child);
    }
    let code = exits_within(&mut child, Duration::from_secs(2));
    let pid_left = listen_state::pid_file(&dir).exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(closing, "a first stop after the load sets the stop flag");
    assert!(alive, "a first stop after the load does not leave at once");
    assert_eq!(code, Some(130), "a second stop leaves at once with 130");
    assert!(!pid_left, "the pid file is left behind");
}
