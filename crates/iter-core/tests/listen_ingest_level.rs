//! Task 358, round 3 (R27, R28): what the chat's mic mode shows of `iter listen`.
//!
//! - R27: while the closing wiki ingest of a conversation runs, the loop says `ingesting` in
//!   `<transcripts>/listen.state`, an activity like the others (`Activity::Ingesting`).
//! - R28: the loop writes the microphone's input level (0 to 1, smoothed) a few times a second to
//!   `<transcripts>/listen.level`, one decimal number in the file as `listen.state` holds one
//!   word; the web's `GET /voice/level` reads it back. A missing or unreadable file is 0, a level
//!   is kept within 0 and 1, and a listen that ends takes the file away with its state.
//!
//! An integration test of its own, so its missing API fails only this file and leaves the crate's
//! other tests running. Expected API in `iter_core::voice::listen_state`: `Activity::Ingesting`
//! (word `ingesting`), `level_file(dir) -> PathBuf`, `write_level(dir, level) -> Result<()>`,
//! `level(dir)` (an `f32` or an `f64`).

use iter_core::voice::listen_state::{self, Activity};
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-core-level-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The level of `dir` as an `f64`, whichever float `level` gives.
fn level_of(dir: &std::path::Path) -> f64 {
    listen_state::level(dir).into()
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

/// R28: the level is `<transcripts>/listen.level`, one decimal number; written, it reads back; a
/// level over 1 is 1 and under 0 is 0; a missing file, or one that holds no number, is 0. Fails
/// today: no level file.
#[test]
fn the_level_file_is_written_and_read() {
    let dir = scratch("level");
    assert_eq!(listen_state::level_file(&dir), dir.join("listen.level"));
    assert_eq!(level_of(&dir), 0.0, "no file is silence");
    listen_state::write_level(&dir, 0.42).expect("written");
    let text = std::fs::read_to_string(dir.join("listen.level")).expect("the level file");
    let number: f64 = text
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("listen.level holds one number, not {text:?}"));
    assert!((number - 0.42).abs() < 1e-3, "listen.level says {text:?}");
    assert!((level_of(&dir) - 0.42).abs() < 1e-3, "read back");
    listen_state::write_level(&dir, 1.7).expect("written");
    assert_eq!(level_of(&dir), 1.0, "over 1 is 1");
    listen_state::write_level(&dir, -0.2).expect("written");
    assert_eq!(level_of(&dir), 0.0, "under 0 is 0");
    std::fs::write(dir.join("listen.level"), "loud\n").unwrap();
    assert_eq!(level_of(&dir), 0.0, "no number is silence");
    std::fs::write(dir.join("listen.level"), "0.25\n").unwrap();
    assert!(
        (level_of(&dir) - 0.25).abs() < 1e-3,
        "a number written by hand is read"
    );
}

/// R28: a listen that ends (its claim dropped) takes its level file away with its state file, so
/// no meter shows an old level. Fails today: no level file.
#[test]
fn the_level_goes_with_the_listen() {
    let dir = scratch("level-end");
    let held = listen_state::claim(&dir).expect("the listen starts");
    listen_state::write_level(&dir, 0.6).expect("written");
    assert!(dir.join("listen.level").exists(), "the level file is there");
    drop(held);
    assert!(
        !dir.join("listen.level").exists(),
        "the level file outlived the listen"
    );
    assert_eq!(level_of(&dir), 0.0);
}
