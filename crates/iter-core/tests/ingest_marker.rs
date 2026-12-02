//! Task 358, round 4 (R32): "Ingesting" lasts until the wiki ingest has finished.
//!
//! The closing ingest of a conversation is a detached process (`ingest_transcript_in_background`):
//! `iter listen` hands it over and goes on (or stops), so its own `listen.state` cannot say how
//! long the ingest runs. The ingest holds a marker in the transcripts folder instead,
//! `<transcripts>/ingest.pid`, one process id per line (two projects' ingests may run at once),
//! and takes its line away when it ends; a line whose process is gone (an ingest killed) does not
//! count. The marker is not the listen's: a listen that ends leaves it.
//!
//! An integration test of its own, so its missing API fails only this file. Expected API in
//! `iter_core::voice::listen_state`: `ingest_file(dir) -> PathBuf` (`<dir>/ingest.pid`),
//! `ingesting(dir) -> bool`, and `hold_ingest(dir) -> Result<IngestHold>`, which writes this
//! process's id as a line of the marker and, dropped, takes that one line away (the file goes
//! with its last line).

use iter_core::voice::listen_state;
use std::path::{Path, PathBuf};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-core-ingest-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The id of a process that has ended.
fn dead_pid() -> u32 {
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let pid = gone.id();
    gone.wait().unwrap();
    pid
}

fn lines(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("ingest.pid"))
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// R32: the marker is `<transcripts>/ingest.pid`; with none, nothing is ingesting. Fails today:
/// no such API.
#[test]
fn no_marker_is_no_ingest() {
    let dir = scratch("none");
    assert_eq!(listen_state::ingest_file(&dir), dir.join("ingest.pid"));
    assert!(!listen_state::ingesting(&dir));
    assert!(!listen_state::ingesting(&dir.join("missing")));
}

/// R32: a held ingest writes this process's id in the marker, and is ingesting until it is
/// dropped; then its line, and with it the file, is gone. Fails today: no such API.
#[test]
fn an_ingest_is_ingesting_while_it_holds_the_marker() {
    let dir = scratch("held");
    let hold = listen_state::hold_ingest(&dir).expect("the marker is written");
    assert!(
        listen_state::ingesting(&dir),
        "a held ingest is not ingesting"
    );
    assert_eq!(lines(&dir), [std::process::id().to_string()]);
    drop(hold);
    assert!(
        !listen_state::ingesting(&dir),
        "a dropped ingest still ingests"
    );
    assert!(lines(&dir).is_empty(), "the line stays: {:?}", lines(&dir));
}

/// R32: two ingests at once (two projects' wikis): the first one ending leaves the other's line,
/// still ingesting; the second one ending, none. Fails today: no such API.
#[test]
fn two_ingests_end_one_at_a_time() {
    let dir = scratch("two");
    let first = listen_state::hold_ingest(&dir).expect("the first marker");
    let second = listen_state::hold_ingest(&dir).expect("the second marker");
    assert_eq!(lines(&dir).len(), 2, "{:?}", lines(&dir));
    drop(first);
    assert!(
        listen_state::ingesting(&dir),
        "the second ingest still runs"
    );
    assert_eq!(lines(&dir).len(), 1, "{:?}", lines(&dir));
    drop(second);
    assert!(!listen_state::ingesting(&dir));
}

/// R32: a stale marker (its ingest killed before it could take its line away) does not count; one
/// live line among dead ones does. Fails today: no such API.
#[test]
fn a_stale_marker_is_no_ingest() {
    let dir = scratch("stale");
    let dead = dead_pid();
    std::fs::write(dir.join("ingest.pid"), format!("{dead}\n")).unwrap();
    assert!(!listen_state::ingesting(&dir), "a dead ingest still counts");
    std::fs::write(dir.join("ingest.pid"), "not a pid\n").unwrap();
    assert!(
        !listen_state::ingesting(&dir),
        "a line without a pid counts"
    );
    std::fs::write(
        dir.join("ingest.pid"),
        format!("{dead}\n{}\n", std::process::id()),
    )
    .unwrap();
    assert!(listen_state::ingesting(&dir), "a live line does not count");
}

/// R32: the ingest outlives the listen that started it: a listen ending (its claim dropped, which
/// clears its state, level and pause) leaves the ingest's marker. Fails today: no such API.
#[test]
fn a_listen_ending_leaves_the_ingest_marker() {
    let dir = scratch("listen-ends");
    let claim = listen_state::claim(&dir).expect("the listen starts");
    let hold = listen_state::hold_ingest(&dir).expect("the marker");
    drop(claim);
    assert!(
        listen_state::ingesting(&dir),
        "the listen took the ingest's marker away"
    );
    drop(hold);
}

// Task 373: no `idle` poll between listen's closing hand-off and the ingest's own hold. The
// listen spawns the detached `iter wiki ingest --transcript` and writes the child's pid in the
// marker itself (`listen_state::hand_ingest(dir, pid)`), before the child has started up; the
// child's hold adopts that line instead of adding a second one; every write drops dead lines.

/// A process that lives until it is killed, as a stand-in for a spawned ingest.
struct Child(std::process::Child);

impl Child {
    fn spawn() -> Child {
        Child(
            std::process::Command::new("sleep")
                .arg("30")
                .spawn()
                .expect("sleep runs"),
        )
    }

    fn pid(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// R1 (task 373): a pid handed at spawn is ingesting at once, one line however often it is
/// handed (the child may have written it already). Fails today: no `hand_ingest`.
#[test]
fn a_pid_handed_at_spawn_is_ingesting_at_once() {
    let dir = scratch("handed");
    let child = Child::spawn();
    listen_state::hand_ingest(&dir, child.pid()).expect("the pid is handed");
    assert!(
        listen_state::ingesting(&dir),
        "a handed ingest is not ingesting"
    );
    assert_eq!(lines(&dir), [child.pid().to_string()]);
    listen_state::hand_ingest(&dir, child.pid()).expect("handed again");
    assert_eq!(
        lines(&dir),
        [child.pid().to_string()],
        "handed twice, two lines"
    );
}

/// R2 (task 373): the child's hold adopts the line its parent handed: still one line, and it
/// goes when the hold is dropped. Fails today: the hold appends a second line and the drop takes
/// only one away, so this process stays ingesting.
#[test]
fn a_hold_adopts_the_line_handed_for_it() {
    let dir = scratch("adopt");
    let me = std::process::id();
    listen_state::hand_ingest(&dir, me).expect("the parent hands this pid");
    let hold = listen_state::hold_ingest(&dir).expect("the hold");
    assert_eq!(lines(&dir), [me.to_string()], "the hold added a line");
    drop(hold);
    assert!(lines(&dir).is_empty(), "the line stays: {:?}", lines(&dir));
    assert!(
        !listen_state::ingesting(&dir),
        "a dropped ingest still ingests"
    );
}

/// R4 (task 373): writing the marker (handing a pid, holding, dropping) drops the lines of
/// ingests that are gone, so a killed ingest does not leave its line for good. Fails today: no
/// `hand_ingest`, and the hold and its drop keep dead lines.
#[test]
fn writing_the_marker_drops_dead_lines() {
    let dir = scratch("prune");
    let me = std::process::id().to_string();

    std::fs::write(dir.join("ingest.pid"), format!("{}\n", dead_pid())).unwrap();
    let child = Child::spawn();
    listen_state::hand_ingest(&dir, child.pid()).expect("the pid is handed");
    assert_eq!(
        lines(&dir),
        [child.pid().to_string()],
        "handing kept a dead line"
    );

    std::fs::write(dir.join("ingest.pid"), format!("{}\n", dead_pid())).unwrap();
    let hold = listen_state::hold_ingest(&dir).expect("the hold");
    assert_eq!(
        lines(&dir),
        std::slice::from_ref(&me),
        "holding kept a dead line"
    );

    std::fs::write(dir.join("ingest.pid"), format!("{}\n{me}\n", dead_pid())).unwrap();
    drop(hold);
    assert!(
        lines(&dir).is_empty(),
        "dropping kept a dead line: {:?}",
        lines(&dir)
    );
}

/// R1 (task 373): `spawn_transcript_ingest` starts its child through
/// `iter_core::voice::closing_ingest::spawn_handed(command, transcripts) -> Result<u32>`, which
/// starts it detached and writes its pid in the marker before it returns (a seam taking the
/// command and the folder: `process::host()` is the test binary here). The transcript's closing
/// ingest lives in `voice`, not `agent` (R5: `agent` names no `crate::voice`). Fails today: it
/// is `agent::ingest_job::spawn_handed`, and there is no `voice::closing_ingest`.
#[test]
fn a_spawned_ingest_is_in_the_marker_when_the_spawn_returns() {
    let dir = scratch("spawned");
    let mut command = std::process::Command::new("sleep");
    command.arg("30");
    let pid = iter_core::voice::closing_ingest::spawn_handed(&mut command, &dir)
        .expect("the child starts");
    let found = lines(&dir);
    let _ = std::process::Command::new("kill")
        .arg(pid.to_string())
        .status();
    assert_eq!(
        found,
        [pid.to_string()],
        "the spawned pid is not in the marker"
    );
}
