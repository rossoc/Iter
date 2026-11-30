//! How `ui/chat.js` drives the chat page (R5, R6 of task 358), run under node against the
//! hand-made DOM, fake IntersectionObserver, routes and clock of `tests/chat_js/harness.js`
//! (which borrows `tests/live_js/harness.js`'s DOM). Each test is one scenario of the harness; it
//! is skipped (and says so) when `node` is not installed. Every scenario fails today: there is no
//! `chat.js`.

use std::{io::ErrorKind, path::PathBuf, process::Command};

fn harness() -> (PathBuf, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    (
        dir.join("tests/chat_js/harness.js"),
        dir.join("src/ui/chat.js"),
    )
}

/// Runs one scenario of the harness against `src/ui/chat.js`; passes when it prints `ok`.
fn scenario(name: &str) {
    let (harness, script) = harness();
    assert!(
        script.exists(),
        "{} does not exist: the chat page has no script",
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
            eprintln!("node is not installed: the chat.js scenario {name} is skipped");
            return;
        }
        Err(e) => panic!("node runs: {e}"),
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.trim_end().ends_with("ok"),
        "chat.js, {name}:\n{stdout}{stderr}"
    );
}

/// The harness has exactly the scenarios below, so none is left without a test.
#[test]
fn every_scenario_of_the_chat_harness_has_a_test() {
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

const SCENARIOS: [&str; 5] = [
    "the_tick_of_the_session_in_view_is_marked",
    "the_ticks_follow_a_live_swap_without_double_binding",
    "nothing_is_polled_while_no_reply_is_due",
    "a_page_loaded_while_thinking_polls_until_the_reply_lands",
    "the_composer_sends_without_leaving_and_waits_for_the_reply",
];

/// R5: an IntersectionObserver watches the sessions; the tick of the one in view says
/// `aria-current` (bold), only it, and follows the scroll; the ticks stay links.
#[test]
fn the_tick_of_the_session_in_view_is_marked() {
    scenario("the_tick_of_the_session_in_view_is_marked");
}

/// R5: on `iter:live` the fresh sessions are watched, each by one observer even after a second
/// `iter:live`, and the fresh composer sends once.
#[test]
fn the_ticks_follow_a_live_swap_without_double_binding() {
    scenario("the_ticks_follow_a_live_swap_without_double_binding");
}

/// R6: no reply due: `/voice/now` is asked at most once, the page is not fetched again.
#[test]
fn nothing_is_polled_while_no_reply_is_due() {
    scenario("nothing_is_polled_while_no_reply_is_due");
}

/// R6: a page loaded while a reply is thinking polls `/voice/now` about every 1.5 s, refreshes
/// `<main>` in place once the reply landed (then `iter:live`), and stops polling.
#[test]
fn a_page_loaded_while_thinking_polls_until_the_reply_lands() {
    scenario("a_page_loaded_while_thinking_polls_until_the_reply_lands");
}

/// R6: the composer posts `text` to `/voice/send` without leaving the page, empties the field,
/// polls until the reply lands and refreshes `<main>`; the voice panel's form is left alone.
#[test]
fn the_composer_sends_without_leaving_and_waits_for_the_reply() {
    scenario("the_composer_sends_without_leaving_and_waits_for_the_reply");
}
