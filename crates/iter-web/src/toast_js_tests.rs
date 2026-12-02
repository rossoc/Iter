//! How `ui/toast.js` shows, or only says, a toast (R1-R4 of task 333), run under node against the
//! hand-made DOM, clock and cookie jar of `tests/toast_js/harness.js` (which borrows
//! `tests/live_js/harness.js`'s DOM). Each test is one scenario of the harness; it is skipped (and
//! says so) when `node` is not installed.
//!
//! The rule (the plan's decision, also #359's): `notifications.enabled: false` silences the success
//! toasts only, visually. An ok toast is still said to a screen reader (its text in a `.sr` node of
//! the live region); an error toast is always shown. The region says which with `data-enabled`, and
//! a success the server hands over in the page (a board move) is its `data-say`.

use std::{io::ErrorKind, path::PathBuf, process::Command};

fn harness() -> (PathBuf, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    (
        dir.join("tests/toast_js/harness.js"),
        dir.join("src/ui/toast.js"),
    )
}

/// Runs one scenario of the harness against `src/ui/toast.js`; passes when it prints `ok`.
fn scenario(name: &str) {
    let (harness, script) = harness();
    let out = match Command::new("node")
        .arg(&harness)
        .arg(&script)
        .arg(name)
        .output()
    {
        Ok(out) => out,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("node is not installed: the toast.js scenario {name} is skipped");
            return;
        }
        Err(e) => panic!("node runs: {e}"),
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.trim_end().ends_with("ok"),
        "toast.js, {name}:\n{stdout}{stderr}"
    );
}

/// The harness has exactly the scenarios below, so none is left without a test.
#[test]
fn every_scenario_of_the_toast_harness_has_a_test() {
    let (harness, script) = harness();
    let Ok(out) = Command::new("node")
        .arg(&harness)
        .arg(&script)
        .arg("--list")
        .output()
    else {
        eprintln!("node is not installed: skipped");
        return;
    };
    let mut listed: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    listed.sort();
    let mut tested = SCENARIOS.map(str::to_string).to_vec();
    tested.sort();
    assert_eq!(listed, tested);
}

const SCENARIOS: [&str; 7] = [
    "on_an_ok_toast_is_shown",
    "off_an_error_toast_is_still_shown",
    "off_an_ok_toast_is_said_not_shown",
    "off_a_flash_ok_cookie_is_said_not_shown",
    "off_a_flash_error_cookie_is_shown",
    "the_server_given_message_is_a_toast_after_load",
    "off_the_server_given_message_is_said_not_shown",
];

/// Guard: with the toasts on, `iterToast("ok", ...)` is one blue toast.
#[test]
fn on_an_ok_toast_is_shown() {
    scenario("on_an_ok_toast_is_shown");
}

/// R2/R4: with the toasts off an error is still a red toast with `role="alert"` (a failed drop
/// says so). Passes today on the script side: what is missing is the region, which the frame
/// leaves out when off (`toast_tests::turned_off_every_page_still_has_the_region_and_its_script`).
#[test]
fn off_an_error_toast_is_still_shown() {
    scenario("off_an_error_toast_is_still_shown");
}

/// R3/R4: with the toasts off an ok toast is not shown, and its text is in a `.sr` node of the
/// live region. Fails today: toast.js reads no `data-enabled` and shows a blue toast.
#[test]
fn off_an_ok_toast_is_said_not_shown() {
    scenario("off_an_ok_toast_is_said_not_shown");
}

/// R4: with the toasts off an `ok:` flash cookie is said after load, not shown, and deleted.
/// Fails today: shown as a blue toast.
#[test]
fn off_a_flash_ok_cookie_is_said_not_shown() {
    scenario("off_a_flash_ok_cookie_is_said_not_shown");
}

/// R2/R4: with the toasts off an `error:` flash cookie is a red toast. Passes today (a guard).
#[test]
fn off_a_flash_error_cookie_is_shown() {
    scenario("off_a_flash_error_cookie_is_shown");
}

/// R1/R3: the region's `data-say` (a board move's "Moved X to Y") is one blue toast after load,
/// so the live region reads it. Fails today: toast.js reads no `data-say`.
#[test]
fn the_server_given_message_is_a_toast_after_load() {
    scenario("the_server_given_message_is_a_toast_after_load");
}

/// R3/R4: with the toasts off the region's `data-say` is said, not shown. Fails today.
#[test]
fn off_the_server_given_message_is_said_not_shown() {
    scenario("off_the_server_given_message_is_said_not_shown");
}
