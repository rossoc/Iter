//! Task 351, R30: pausing the whole `iter listen` loop. The web's pause writes
//! `<transcripts>/listen.paused` and its resume removes it; the loop reads it each item and says
//! `paused` in `listen.state`; a listen that ends (its claim dropped) takes the flag away, so the
//! next one does not start paused.
//!
//! An integration test of its own, so its missing API fails only this file and leaves
//! `tests/voice.rs` and the crate's unit tests running. Expected API in
//! `iter_core::voice::listen_state`: `Activity::Paused` (word `paused`), `paused_file(dir)`,
//! `is_paused(dir) -> bool`.

use iter_core::voice::listen_state::{self, Activity};
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-core-pause-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// R30: `paused` is an activity of the state file like the others: written as the word `paused`
/// and read back while the listen runs. Fails today: no `Activity::Paused`.
#[test]
fn paused_is_an_activity_of_the_state_file() {
    let dir = scratch("state");
    let held = listen_state::claim(&dir).expect("the listen starts");
    assert_eq!(Activity::Paused.word(), "paused");
    let _ = listen_state::write_activity(&dir, Activity::Paused);
    assert_eq!(
        std::fs::read_to_string(dir.join("listen.state"))
            .unwrap()
            .trim(),
        "paused"
    );
    assert_eq!(listen_state::activity(&dir), Some(Activity::Paused));
    drop(held);
}

/// R30: the flag is `<transcripts>/listen.paused`; `is_paused` says whether it is there; dropping
/// the listen's claim (the loop ending) removes it with the state file. Fails today: no flag.
#[test]
fn the_pause_flag_goes_with_the_listen() {
    let dir = scratch("flag");
    assert_eq!(listen_state::paused_file(&dir), dir.join("listen.paused"));
    let held = listen_state::claim(&dir).expect("the listen starts");
    assert!(!listen_state::is_paused(&dir), "paused before any pause");
    std::fs::write(dir.join("listen.paused"), "").unwrap();
    assert!(listen_state::is_paused(&dir), "the flag is not read");
    drop(held);
    assert!(
        !dir.join("listen.paused").exists(),
        "the pause flag outlived the listen"
    );
    assert!(!listen_state::is_paused(&dir));
}
