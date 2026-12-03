//! How `ui/toast.js` shows, or only says, a toast (R1-R4 of task 333), run under node against the
//! hand-made DOM, clock and cookie jar of `tests/toast_js/harness.js` (which borrows
//! `tests/live_js/harness.js`'s DOM). Each test is one scenario of the harness; it is skipped (and
//! says so) when `node` is not installed.
//!
//! The rule (the plan's decision, also #359's): `notifications.enabled: false` silences the success
//! toasts only, visually. An ok toast is still said to a screen reader (its text in a `.sr` node of
//! the live region); an error toast is always shown. The region says which with `data-enabled`, and
//! a success the server hands over in the page (a board move) is its `data-say`.

use crate::testutil::NodeHarness;

/// `src/ui/toast.js` under `tests/toast_js/harness.js`.
const NODE: NodeHarness = NodeHarness {
    harness: "tests/toast_js/harness.js",
    script: "src/ui/toast.js",
};

fn scenario(name: &str) {
    NODE.scenario(name);
}

/// The harness has exactly the scenarios below, so none is left without a test.
#[test]
fn every_scenario_of_the_toast_harness_has_a_test() {
    NODE.lists(&SCENARIOS);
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
