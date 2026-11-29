//! How `ui/voice.js` drives the voice button, its pie and its panel (R2, R3, R5, R9, R10 of task
//! 347), run under node against the hand-made DOM, fake routes and clock of
//! `tests/voice_js/harness.js` (which borrows `tests/live_js/harness.js`'s DOM). Each test is one
//! scenario of the harness; it is skipped (and says so) when `node` is not installed. Every
//! scenario fails today: there is no `voice.js`.

use std::{io::ErrorKind, path::PathBuf, process::Command};

fn harness() -> (PathBuf, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    (
        dir.join("tests/voice_js/harness.js"),
        dir.join("src/ui/voice.js"),
    )
}

/// Runs one scenario of the harness against `src/ui/voice.js`; passes when it prints `ok`.
fn scenario(name: &str) {
    let (harness, script) = harness();
    assert!(
        script.exists(),
        "{} does not exist: the voice button has no script",
        script.display()
    );
    let out = match Command::new("node")
        .arg(&harness)
        .arg(&script)
        .arg(name)
        .output()
    {
        Ok(out) => out,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("node is not installed: the voice.js scenario {name} is skipped");
            return;
        }
        Err(e) => panic!("node runs: {e}"),
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.trim_end().ends_with("ok"),
        "voice.js, {name}:\n{stdout}{stderr}"
    );
}

/// The harness has exactly the scenarios below, so none is left without a test.
#[test]
fn every_scenario_of_the_voice_harness_has_a_test() {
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

const SCENARIOS: [&str; 17] = [
    "a_click_shows_the_dots_and_does_not_leave_the_page",
    "a_click_on_a_dot_opens_its_feature",
    "a_release_picks_the_nearest_dot",
    "a_release_on_the_button_leaves_the_dots_open",
    "escape_closes_the_dots",
    "the_dots_are_reached_with_the_keyboard",
    "the_panel_switches_and_closes",
    "the_panel_survives_a_live_swap",
    "history_is_newest_first_and_loads_older_pages_on_scroll",
    "now_is_polled_only_while_send_or_talk_is_open",
    "talk_shows_thinking_then_the_reply",
    "talk_starts_and_stops_the_loop",
    "talk_shows_why_the_loop_did_not_start",
    "send_posts_the_text_and_stays",
    "a_drag_from_the_button_is_not_a_native_link_drag",
    "a_cancelled_press_picks_nothing",
    "history_fills_a_panel_that_does_not_overflow",
];

/// R2: a click on the button shows the three dots and does not follow its `/voice` link.
#[test]
fn a_click_shows_the_dots_and_does_not_leave_the_page() {
    scenario("a_click_shows_the_dots_and_does_not_leave_the_page");
}

/// R2: a click on a dot opens its feature in the panel and folds the dots.
#[test]
fn a_click_on_a_dot_opens_its_feature() {
    scenario("a_click_on_a_dot_opens_its_feature");
}

/// R2: press on the button, drag, release: the dot nearest the release point opens.
#[test]
fn a_release_picks_the_nearest_dot() {
    scenario("a_release_picks_the_nearest_dot");
}

/// R2: a release on the button itself leaves the dots open and opens no feature.
#[test]
fn a_release_on_the_button_leaves_the_dots_open() {
    scenario("a_release_on_the_button_leaves_the_dots_open");
}

/// R2: Esc folds the dots and gives focus back to the button.
#[test]
fn escape_closes_the_dots() {
    scenario("escape_closes_the_dots");
}

/// R2: Enter opens the dots with focus on the first, the arrows move, Enter opens one.
#[test]
fn the_dots_are_reached_with_the_keyboard() {
    scenario("the_dots_are_reached_with_the_keyboard");
}

/// R3: the panel shows one feature at a time, switches and closes.
#[test]
fn the_panel_switches_and_closes() {
    scenario("the_panel_switches_and_closes");
}

/// R3: the panel stays open on its feature through a live swap, and Talk keeps polling.
#[test]
fn the_panel_survives_a_live_swap() {
    scenario("the_panel_survives_a_live_swap");
}

/// R5: History lists newest first, both sides, and loads the older page on a scroll to its end.
#[test]
fn history_is_newest_first_and_loads_older_pages_on_scroll() {
    scenario("history_is_newest_first_and_loads_older_pages_on_scroll");
}

/// R10: `/voice/now` is polled about every 1.5 s, only while Send or Talk is open.
#[test]
fn now_is_polled_only_while_send_or_talk_is_open() {
    scenario("now_is_polled_only_while_send_or_talk_is_open");
}

/// R10: Talk shows "thinking..." while a reply is due, then the reply.
#[test]
fn talk_shows_thinking_then_the_reply() {
    scenario("talk_shows_thinking_then_the_reply");
}

/// R10: the Talk button starts and stops the loop.
#[test]
fn talk_starts_and_stops_the_loop() {
    scenario("talk_starts_and_stops_the_loop");
}

/// R10: Talk shows the log's last line when the loop did not start.
#[test]
fn talk_shows_why_the_loop_did_not_start() {
    scenario("talk_shows_why_the_loop_did_not_start");
}

/// R9: Send posts the text without leaving the page and empties the field.
#[test]
fn send_posts_the_text_and_stays() {
    scenario("send_posts_the_text_and_stays");
}

/// R12 (round 2): the `dragstart` a browser fires on the button's link or icon is prevented, so a
/// press dragged towards a dot reaches its release and picks the nearest dot.
#[test]
fn a_drag_from_the_button_is_not_a_native_link_drag() {
    scenario("a_drag_from_the_button_is_not_a_native_link_drag");
}

/// R12 (round 2): a press the browser cancels picks no dot, and a later click still works.
#[test]
fn a_cancelled_press_picks_nothing() {
    scenario("a_cancelled_press_picks_nothing");
}

/// R16 (round 2): a first page that does not fill the panel loads the older pages without a
/// scroll, and stops at the last.
#[test]
fn history_fills_a_panel_that_does_not_overflow() {
    scenario("history_fills_a_panel_that_does_not_overflow");
}
