//! Task 358, round 3 (R27): what the chat's mic mode shows of `iter listen`: while the closing
//! wiki ingest of a conversation runs, the loop says `ingesting` in `<transcripts>/listen.state`,
//! an activity like the others (`Activity::Ingesting`). (R28's level file was withdrawn in round
//! 5, R34, with its tests.)
//!
//! An integration test of its own, so its missing API fails only this file and leaves the crate's
//! other tests running. Expected API in `iter_core::voice::listen_state`: `Activity::Ingesting`
//! (word `ingesting`).

use iter_core::voice::listen_state::{self, Activity};
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("iter-core-ingesting-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// R27: `ingesting` is an activity of the state file: written as the word `ingesting` and read
/// back while the listen runs. Fails today: no `Activity::Ingesting`.
#[test]
fn ingesting_is_an_activity_of_the_state_file() {
    let dir = scratch("ingesting");
    let held = listen_state::claim(&dir).expect("the listen starts");
    assert_eq!(Activity::Ingesting.word(), "ingesting");
    listen_state::write_activity(&dir, Activity::Ingesting).expect("written");
    assert_eq!(
        std::fs::read_to_string(dir.join("listen.state"))
            .unwrap()
            .trim(),
        "ingesting"
    );
    assert_eq!(listen_state::activity(&dir), Some(Activity::Ingesting));
    drop(held);
}
