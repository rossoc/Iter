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
