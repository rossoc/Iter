//! How `ui/chat.js` drives the chat page (R5 of task 358; round 2: R12), run under node against the
//! hand-made DOM, fake IntersectionObserver, routes and clock of `tests/chat_js/harness.js`
//! (which borrows `tests/live_js/harness.js`'s DOM). Each test is one scenario of the harness; it
//! is skipped (and says so) when `node` is not installed. Round 2: chat.js keeps only the tick
//! index on 351's chat page; the band and the poll are voice.js's.

use crate::testutil::NodeHarness;

/// `src/ui/chat.js` under `tests/chat_js/harness.js`.
const NODE: NodeHarness = NodeHarness {
    harness: "tests/chat_js/harness.js",
    script: "src/ui/chat.js",
};

fn scenario(name: &str) {
    NODE.scenario(name);
}

/// The harness has exactly the scenarios below, so none is left without a test.
#[test]
fn every_scenario_of_the_chat_harness_has_a_test() {
    NODE.lists(&SCENARIOS);
}

const SCENARIOS: [&str; 6] = [
    "the_tick_of_the_session_in_view_is_marked",
    "the_ticks_follow_a_live_swap_without_double_binding",
    "chat_js_sends_and_polls_nothing",
    "a_session_drawn_by_voice_gets_its_tick",
    "a_drawn_tick_says_the_time_and_the_first_user_words",
    "an_empty_day_gets_its_index_with_the_first_session",
];

/// R5: an IntersectionObserver watches the sessions; the tick of the one in view says
/// `aria-current` (bold), only it, and follows the scroll; the ticks stay links.
#[test]
fn the_tick_of_the_session_in_view_is_marked() {
    scenario("the_tick_of_the_session_in_view_is_marked");
}

/// R5: on `iter:live` the fresh sessions are watched, each by one observer even after a second
/// `iter:live`.
#[test]
fn the_ticks_follow_a_live_swap_without_double_binding() {
    scenario("the_ticks_follow_a_live_swap_without_double_binding");
}

/// R12 (round 2; replaces round 1's R6 scenarios: no reply due, polling while thinking, the
/// composer sends): chat.js keeps only the ticks. It fetches nothing (no `/voice/now` poll, even
/// while a reply is due; no page refresh) and leaves the band's submit to voice.js. Fails at
/// fe77535: chat.js polls `/voice/now`.
#[test]
fn chat_js_sends_and_polls_nothing() {
    scenario("chat_js_sends_and_polls_nothing");
}

/// Task 371, R1 and R4: a conversation voice.js draws on the open newest day (`iter:voice-drawn`)
/// gets its tick at once, after the others and never twice; the server's ticks keep their labels;
/// one observer watches each session once and the new tick is marked in view. Fails at a9eb818:
/// chat.js hears only `iter:live`.
#[test]
fn a_session_drawn_by_voice_gets_its_tick() {
    scenario("a_session_drawn_by_voice_gets_its_tick");
}

/// Task 371, R2: the new tick says what chat.rs's `tick_label` would: the time alone, then the
/// time and the first user line (else the first line), cut at 80 characters with `…`, following
/// the lines as they arrive. Fails at a9eb818: no tick.
#[test]
fn a_drawn_tick_says_the_time_and_the_first_user_words() {
    scenario("a_drawn_tick_says_the_time_and_the_first_user_words");
}

/// Task 371, R3: on a day with no sessions (no index in the markup) the first drawn session gets a
/// `nav.chat-index[aria-label=Sessions][data-chat-index]` in `.chat` with its tick, and the empty
/// state goes. Fails at a9eb818: nothing makes the index.
#[test]
fn an_empty_day_gets_its_index_with_the_first_session() {
    scenario("an_empty_day_gets_its_index_with_the_first_session");
}
