//! How `ui/voice.js` drives the AI button, its pie and its chat (R1-R3, R5, R6, R10, R12 of task
//! 351; task 347's scenarios kept, adapted or replaced, as the harness notes above each), run
//! under node against the hand-made DOM, fake routes, sessionStorage and clock of
//! `tests/voice_js/harness.js` (which borrows `tests/live_js/harness.js`'s DOM). Each test is one
//! scenario of the harness; it is skipped (and says so) when `node` is not installed. Every
//! scenario fails today: 347's `voice.js` looks for `#voice-panel`, which the chat replaced.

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

const SCENARIOS: [&str; 83] = [
    "a_click_shows_the_dots_and_does_not_leave_the_page",
    "a_click_on_chat_opens_the_chat",
    "a_release_picks_the_nearest_dot",
    "a_release_on_the_button_leaves_the_dots_open",
    "escape_closes_the_dots",
    "escape_folds_the_dots_wherever_the_focus_is",
    "the_dots_are_reached_with_the_keyboard",
    "a_drag_from_the_button_is_not_a_native_link_drag",
    "a_cancelled_press_picks_nothing",
    "holding_q_opens_the_pie_at_the_mouse_and_release_picks",
    "a_tap_on_q_leaves_the_pie_open",
    "q_in_a_field_types_normally",
    "the_button_moves_into_the_open_chat_and_back",
    "the_chat_shows_only_the_latest_two_lines_as_bubbles",
    "chat_posts_the_typed_line_and_stays",
    "talk_starts_listen_and_talk_or_close_stops_it",
    "talk_shows_why_the_loop_did_not_start",
    "the_chat_shows_the_reply_and_no_thinking_row",
    "scrolling_back_expands_the_chat_and_loads_older_conversations",
    "a_touch_drag_down_expands_the_chat",
    "an_expanded_chat_fills_itself_when_it_does_not_overflow",
    "escape_collapses_then_closes_the_chat",
    "the_badge_counts_the_agents_waiting",
    "now_is_polled_every_5s_closed_and_1_5s_open_or_listening",
    "the_button_follows_the_activity",
    "the_chat_survives_a_live_swap",
    "the_chat_comes_back_after_a_navigation",
    "talk_comes_back_after_a_navigation_without_a_new_listen",
    "close_clears_the_saved_chat",
    "a_wheel_on_the_chats_core_expands_it",
    "the_voice_page_lands_on_the_newest_message",
    "a_new_reply_on_the_voice_page_comes_into_view",
    "q_puts_the_button_in_the_middle_of_the_pie",
    "a_press_outside_collapses_the_history",
    "the_expanded_history_scrolls_natively_and_keeps_its_place",
    "the_chat_hides_under_a_pop_up_and_comes_back",
    "the_button_icon_follows_the_draft_and_the_pause",
    "in_the_open_chat_the_button_sends_the_draft",
    "in_the_open_chat_the_button_pauses_and_resumes",
    "a_refused_pause_is_said_in_a_toast",
    "typing_while_listening_pauses_once_and_sending_resumes",
    "clearing_the_draft_resumes_the_loop",
    "maximize_opens_the_chat_page_with_the_draft",
    "a_list_that_does_not_grow_stops_the_fill",
    "on_the_voice_page_the_button_acts_and_never_opens_the_pie",
    "the_tools_sit_on_the_row_of_the_latest_user_message",
    "the_script_paints_no_halo",
    "a_restore_after_a_navigation_does_not_slide",
    "opening_the_chat_by_a_click_still_slides",
    "the_palette_hides_the_chat_and_keeps_it",
    "the_early_restore_marks_the_page_before_voice_js",
    "the_script_never_moves_the_open_button",
    "the_button_rests_in_the_bar_and_flips_only_for_the_user",
    "no_status_line_and_errors_come_as_toasts",
    "closing_the_chat_stops_listening",
    "a_day_page_loads_no_older_conversations",
    "an_older_day_does_not_take_the_open_conversation",
    "the_slot_says_open_while_the_button_is_out_of_the_bar",
    "the_button_toggles_mic_and_text_on_an_empty_composer",
    "on_the_chat_page_the_button_toggles_mic_and_text",
    "a_paused_mic_shows_the_composer",
    "mic_mode_says_the_agents_state_in_one_word",
    "no_thinking_row_on_the_chat_page",
    "a_new_session_on_the_day_page_shows_only_its_time",
    "ingesting_shows_until_the_ingest_ends_after_listen_stopped",
    "the_day_render_tells_the_chat_index",
    "the_button_says_what_a_click_does_by_mode",
    "the_closing_ingest_alone_offers_start_not_stop",
    "in_mic_mode_the_state_is_a_status_not_a_field",
    "a_later_days_conversation_is_not_drawn_and_the_page_reloads_once",
    "the_empty_home_reloads_once_for_the_first_conversation",
    "a_conversation_reloads_the_page_only_once",
    "a_conversation_of_the_pages_day_is_drawn_and_never_reloads",
    "a_reload_keeps_the_draft_and_the_focus_of_the_chat_page",
    "the_chat_page_sends_by_fetch_after_a_live_swap",
    "the_chat_page_draws_into_the_fresh_log_after_a_live_swap",
    "the_chat_page_composer_follows_the_mic_and_the_draft_after_a_live_swap",
    "a_reload_of_the_chat_page_does_not_toast_the_same_error_again",
    "the_chat_page_keeps_the_rest_of_the_saved_state",
    "the_chat_page_clears_the_error_toasted_when_it_is_gone",
    "an_error_toasted_on_one_page_is_not_toasted_on_the_other",
    "in_mic_mode_the_users_words_show_as_they_speak",
    "the_users_words_are_polled_only_while_listening_in_mic_mode",
];

/// R1 (347 R2, kept): a click on the resting button shows the three dots (chat, talk, open) round
/// it, placed "top", and does not follow its /voice link.
#[test]
fn a_click_shows_the_dots_and_does_not_leave_the_page() {
    scenario("a_click_shows_the_dots_and_does_not_leave_the_page");
}

/// R1, R3, R5 (replaces 347's a_click_on_a_dot_opens_its_feature): the chat dot opens the chat
/// in chat mode with the composer focused; #voice says data-open; the dots fold.
#[test]
fn a_click_on_chat_opens_the_chat() {
    scenario("a_click_on_chat_opens_the_chat");
}

/// R1 (347 R2, kept with the new dots): press on the button, drag, release: the dot nearest the
/// release point is picked, even off the dot. Left is Chat; down is Open, which goes to the chat
/// page, `/` (task 358, R13; fails at fe77535, where it goes to /voice).
#[test]
fn a_release_picks_the_nearest_dot() {
    scenario("a_release_picks_the_nearest_dot");
}

/// R1 (347 R2, kept): a press dragged back onto the button and released there leaves the dots
/// open, nothing picked.
#[test]
fn a_release_on_the_button_leaves_the_dots_open() {
    scenario("a_release_on_the_button_leaves_the_dots_open");
}

/// R1 (347 R2, kept): Esc on a dot folds the dots and gives focus back to the button.
#[test]
fn escape_closes_the_dots() {
    scenario("escape_closes_the_dots");
}

/// R1 (new, #352): Esc folds the dots wherever the focus is: on the button after a click, and on
/// the page after Q opened them. Fails with 347's script: only the pie hears Esc.
#[test]
fn escape_folds_the_dots_wherever_the_focus_is() {
    scenario("escape_folds_the_dots_wherever_the_focus_is");
}

/// R1 (347 R2, kept with the new dots): Enter on the button opens the dots with focus on the
/// first; the arrows move between them; Enter picks the focused one. Round 3 (R29): it ends in
/// talk mode, which now keeps the composer (fails today: talk mode hides it).
#[test]
fn the_dots_are_reached_with_the_keyboard() {
    scenario("the_dots_are_reached_with_the_keyboard");
}

/// R1 (347 R12 round 2, kept): the dragstart a browser fires on the button's link or icon is
/// prevented, so a press dragged towards a dot reaches its release and picks the nearest dot.
#[test]
fn a_drag_from_the_button_is_not_a_native_link_drag() {
    scenario("a_drag_from_the_button_is_not_a_native_link_drag");
}

/// R1 (347 R12 round 2, kept): a press the browser cancels picks no dot, even when a stray
/// pointerup comes later; a click on a dot still works after it.
#[test]
fn a_cancelled_press_picks_nothing() {
    scenario("a_cancelled_press_picks_nothing");
}

/// R2 (new): Q held on the page opens the pie at the mouse (data-place "cursor", placed at the
/// mouse); moving up and letting Q go picks Talk, the dot nearest the mouse. Round 3 (R29): talk
/// mode keeps the composer (fails today: it hides it).
#[test]
fn holding_q_opens_the_pie_at_the_mouse_and_release_picks() {
    scenario("holding_q_opens_the_pie_at_the_mouse_and_release_picks");
}

/// R2 (new): a quick tap on Q, without moving, leaves the pie open at the mouse for a click.
#[test]
fn a_tap_on_q_leaves_the_pie_open() {
    scenario("a_tap_on_q_leaves_the_pie_open");
}

/// R2 (new): Q inside a text field, a textarea (the page's and the chat's own composer) or a
/// contenteditable types a q: no pie, the key not prevented.
#[test]
fn q_in_a_field_types_normally() {
    scenario("q_in_a_field_types_normally");
}

/// R3 (new): data-open moves the button into the chat; Close closes the chat, takes data-open off
/// and gives focus back to the button. Round 3 (R29) adapted it: a click on the idle button in the
/// open chat focuses the composer and opens no pie (it was placed bottom); Q opens it at the mouse.
/// Fails today: the click opens the pie. Task 358, round 3 (R25): that click starts the mic now,
/// instead of focusing the composer (fails at round 2: it posts nothing).
#[test]
fn the_button_moves_into_the_open_chat_and_back() {
    scenario("the_button_moves_into_the_open_chat_and_back");
}

/// R4 (new): the chat shows only the latest agent line and the latest user line, as bubbles
/// (.voice-bubble.iter, .voice-bubble.user).
#[test]
fn the_chat_shows_only_the_latest_two_lines_as_bubbles() {
    scenario("the_chat_shows_only_the_latest_two_lines_as_bubbles");
}

/// R5 (replaces 347's send_posts_the_text_and_stays): the composer posts the typed line to
/// /voice/send without leaving the page, empties itself, and the chat stays open.
#[test]
fn chat_posts_the_typed_line_and_stays() {
    scenario("chat_posts_the_typed_line_and_stays");
}

/// R5 (replaces 347's talk_starts_and_stops_the_loop): Talk starts iter listen and shows its
/// status; Talk again stops it; Talk, then Close, stops it too. Round 3 (R29) adapted it: the
/// composer stays in talk mode, and Talk again is picked from Q's pie (a click on the button in the
/// open chat pauses). Fails today: talk mode hides the composer. Round 8 (R61): `#voice`'s
/// `data-activity` says it listens, and no status line shows.
#[test]
fn talk_starts_listen_and_talk_or_close_stops_it() {
    scenario("talk_starts_listen_and_talk_or_close_stops_it");
}

/// R5 (347 R10, kept): when the loop cannot run (an iter built without `voice`), the talk status
/// shows the log's last line. Round 8 (R61) adapted it: no status line and no error line in the
/// chat; the log's last line comes as an error toast. Fails today: it is a `.voice-error` line.
#[test]
fn talk_shows_why_the_loop_did_not_start() {
    scenario("talk_shows_why_the_loop_did_not_start");
}

/// R4, R5 (347 R10, adapted to bubbles): while a reply is due the chat says thinking; then the
/// reply shows as the agent's bubble and thinking goes. Task 358, round 3 (R29) rewrote it (it was
/// `the_chat_shows_thinking_then_the_reply`): no thinking row in the list while the reply is due,
/// then the reply. Fails today: the list shows "thinking…".
#[test]
fn the_chat_shows_the_reply_and_no_thinking_row() {
    scenario("the_chat_shows_the_reply_and_no_thinking_row");
}

/// R6 (new; replaces 347's history_is_newest_first_and_loads_older_pages_on_scroll): a wheel up
/// on the compact chat expands it (data-expanded) and shows the open conversation's older lines;
/// scrolled to the top it loads /voice/history and then ?before=c1, once each, older above
/// newer, the open conversation not twice; past the last page it asks for nothing.
#[test]
fn scrolling_back_expands_the_chat_and_loads_older_conversations() {
    scenario("scrolling_back_expands_the_chat_and_loads_older_conversations");
}

/// R6 (new): a touch drag down on the compact chat expands it too.
#[test]
fn a_touch_drag_down_expands_the_chat() {
    scenario("a_touch_drag_down_expands_the_chat");
}

/// R6 (new; replaces 347's history_fills_a_panel_that_does_not_overflow): expanded, a list that
/// does not fill the half page loads the older pages without a scroll, and stops at the last.
/// Round 4 (R35) adapted it: the list's height grows with what is put in it, as a browser
/// measures it (it was a fixed 250px).
#[test]
fn an_expanded_chat_fills_itself_when_it_does_not_overflow() {
    scenario("an_expanded_chat_fills_itself_when_it_does_not_overflow");
}

/// R6 (new): Esc in the expanded chat brings it back to compact (still open); Esc in the compact
/// chat closes it. Round 3 (R23) adapted its end: a press outside the chat collapses it, in place
/// of the collapse control (gone). Fails today: a press outside does not collapse.
#[test]
fn escape_collapses_then_closes_the_chat() {
    scenario("escape_collapses_then_closes_the_chat");
}

/// R10 (new): while the chat is closed the button shows /voice/now's `waiting` in its badge, with
/// an aria-label that says it; at 0 the badge hides; while the chat is open it hides. Round 4
/// (R43) adapted it: the badge is a dot with no number, the count is in the button's aria-label.
/// Fails today: the badge shows the number.
#[test]
fn the_badge_counts_the_agents_waiting() {
    scenario("the_badge_counts_the_agents_waiting");
}

/// R10 (replaces 347's now_is_polled_only_while_send_or_talk_is_open): /voice/now is polled
/// always: about every 5 s while the chat is closed, about every 1.5 s while it is open or iter
/// listen runs.
#[test]
fn now_is_polled_every_5s_closed_and_1_5s_open_or_listening() {
    scenario("now_is_polled_every_5s_closed_and_1_5s_open_or_listening");
}

/// R9, R10 (new): #voice carries /voice/now's activity in data-activity, as it changes.
#[test]
fn the_button_follows_the_activity() {
    scenario("the_button_follows_the_activity");
}

/// R11 (347 R3, adapted): a live swap (live.js replaces <main> and fires iter:live) leaves the
/// chat open in its mode, and the poll goes on. Round 3 (R29): talk mode keeps the composer
/// (fails today: it hides it).
#[test]
fn the_chat_survives_a_live_swap() {
    scenario("the_chat_survives_a_live_swap");
}

/// R12 (new): the chat's state is saved in sessionStorage `iter.voice` as it changes; after a
/// navigation the next page shows the chat open, expanded, with the unsent draft and the focus in
/// the composer (it had it), before any timer runs (the first paint), and without starting listen.
#[test]
fn the_chat_comes_back_after_a_navigation() {
    scenario("the_chat_comes_back_after_a_navigation");
}

/// R12 (new): talk mode comes back after a navigation without starting listen again (it is its
/// own process), and the focus is not taken (the composer did not have it). Round 3 (R29): talk
/// mode keeps the composer (fails today: it hides it). Round 8 (R61): `#voice[data-activity]`
/// says it listens, not a status line.
#[test]
fn talk_comes_back_after_a_navigation_without_a_new_listen() {
    scenario("talk_comes_back_after_a_navigation_without_a_new_listen");
}

/// R12 (new): Close clears the saved state: the next page shows the chat closed.
#[test]
fn close_clears_the_saved_chat() {
    scenario("close_clears_the_saved_chat");
}

/// R16 (round 2): a wheel up on the chat's opaque core itself (`.voice-core`, between the
/// bubbles) expands it, and so does a touch drag down on it. Round 3 (R23) adapted it: between the
/// two it collapses with a press outside the chat, not the collapse control (gone). Fails today:
/// a press outside does not collapse.
#[test]
fn a_wheel_on_the_chats_core_expands_it() {
    scenario("a_wheel_on_the_chats_core_expands_it");
}

/// R14 (round 2): the `/voice` page lands on the newest message: its last bubble is scrolled into
/// view, not the window to the end of the document (the site footer). Fails today: the script
/// calls `window.scrollTo(0, scrollHeight)`.
#[test]
fn the_voice_page_lands_on_the_newest_message() {
    scenario("the_voice_page_lands_on_the_newest_message");
}

/// R14 (round 2): on `/voice` a reply that arrives while the newest message shows is scrolled into
/// view itself. Fails today: the script only scrolls when the window is at the document's end, and
/// then to that end.
#[test]
fn a_new_reply_on_the_voice_page_comes_into_view() {
    scenario("a_new_reply_on_the_voice_page_comes_into_view");
}

/// R20 (round 3): Q opens the pie with the AI button itself in its middle: `#voice` says
/// `data-place="cursor"` while Q's pie is open (the CSS puts the button at the mouse) and goes back
/// when the pie folds or a dot is picked; a click on the resting button never moves it. Fails
/// today: `#voice` has no `data-place`.
#[test]
fn q_puts_the_button_in_the_middle_of_the_pie() {
    scenario("q_puts_the_button_in_the_middle_of_the_pie");
}

/// R23 (round 3): a press on the page outside the chat collapses the expanded history at once,
/// back to the latest two messages, the chat still open; a press on a bubble does not; a press
/// outside the compact chat does not close it. Fails today: nothing collapses on a press.
#[test]
fn a_press_outside_collapses_the_history() {
    scenario("a_press_outside_collapses_the_history");
}

/// R22 (round 3): the expanded history scrolls natively (wheel and touch not prevented), loads
/// older conversations before the top is reached (within one list height of it), and keeps the
/// same message in view when they are put above it or a poll redraws. Fails today: older pages
/// load only 80px from the top, so the scroll stops at the top while they load.
#[test]
fn the_expanded_history_scrolls_natively_and_keeps_its_place() {
    scenario("the_expanded_history_scrolls_natively_and_keeps_its_place");
}

/// R25 (round 3): under a pop-up form (`#voice` inert) the saved chat is not shown (hidden, no
/// `data-open`, the pie folded) and is kept, even through the pop-up page's `pagehide`; listen is
/// left alone; the next page without the pop-up shows the chat as it was. Fails today: the chat
/// opens under the pop-up.
#[test]
fn the_chat_hides_under_a_pop_up_and_comes_back() {
    scenario("the_chat_hides_under_a_pop_up_and_comes_back");
}

/// R28, R31 (round 3): `#voice[data-draft]` while the composer holds text (the button shows send),
/// gone once cleared; with listen off typing posts nothing; data-activity follows /voice/now to
/// "paused", and typing while paused posts no pause. Fails today: no data-draft.
#[test]
fn the_button_icon_follows_the_draft_and_the_pause() {
    scenario("the_button_icon_follows_the_draft_and_the_pause");
}

/// R29 (round 3): in the open chat a click on the button with a draft sends it to /voice/send,
/// empties the composer, opens no pie. Fails today: the click opens the pie.
#[test]
fn in_the_open_chat_the_button_sends_the_draft() {
    scenario("in_the_open_chat_the_button_sends_the_draft");
}

/// R29, R30 (round 3): in the open chat a click on the button pauses while listening or talking
/// (POST /voice/listen/pause) and resumes while paused (POST /voice/listen/resume); never the
/// pie, never a stop. Fails today: the click opens the pie.
#[test]
fn in_the_open_chat_the_button_pauses_and_resumes() {
    scenario("in_the_open_chat_the_button_pauses_and_resumes");
}

/// R30 (round 3): a pause the server refuses (409, listen off) shows an error toast. Fails today:
/// the button posts no pause.
#[test]
fn a_refused_pause_is_said_in_a_toast() {
    scenario("a_refused_pause_is_said_in_a_toast");
}

/// R31 (round 3): the first input into the composer while listen listens posts one pause;
/// sending posts the text, then a resume. Fails today: typing posts nothing.
#[test]
fn typing_while_listening_pauses_once_and_sending_resumes() {
    scenario("typing_while_listening_pauses_once_and_sending_resumes");
}

/// R31 (round 3): clearing the draft without sending posts a resume; typing again pauses again.
/// Fails today: typing posts nothing.
#[test]
fn clearing_the_draft_resumes_the_loop() {
    scenario("clearing_the_draft_resumes_the_loop");
}

/// R32 (round 3): the maximize link goes to the chat page (`/` since task 358, R13) and saves the
/// chat open with the draft as it is at the click. Fails today: nothing saves the draft on that click.
#[test]
fn maximize_opens_the_chat_page_with_the_draft() {
    scenario("maximize_opens_the_chat_page_with_the_draft");
}

/// R35 (round 4): a list whose height does not grow when a page is put in it (run 10's
/// `align-content:end` defect) does not make the script fetch every page, and a scroll on a list
/// that does not overflow asks for nothing. Fails today: both pages are fetched at once.
#[test]
fn a_list_that_does_not_grow_stops_the_fill() {
    scenario("a_list_that_does_not_grow_stops_the_fill");
}

/// R36 (round 4): on /voice a click on the AI button never opens the pie: idle it focuses the
/// page's composer, with a draft it sends it, while listening it pauses; Q still opens the pie at
/// the mouse. Fails today: the click opens the pie (off-screen, round the top place). Task 358,
/// round 3 (R25): idle with an empty composer the click starts the mic instead of focusing the
/// composer (fails at round 2).
#[test]
fn on_the_voice_page_the_button_acts_and_never_opens_the_pie() {
    scenario("on_the_voice_page_the_button_acts_and_never_opens_the_pie");
}

/// R41 (round 4): the chat's × and maximize sit on the row of the latest user message (in it, or
/// placed level with its top), on the first row when there is none. Fails today: they sit at the
/// chat's top.
#[test]
fn the_tools_sit_on_the_row_of_the_latest_user_message() {
    scenario("the_tools_sit_on_the_row_of_the_latest_user_message");
}

/// R45 (round 4): voice.js sets no `--halo` (R33's sampling is dropped for the sheet's frost).
/// Passes today; a guard.
#[test]
fn the_script_paints_no_halo() {
    scenario("the_script_paints_no_halo");
}

/// R48 (round 5): a navigation with the chat open never replays the slide: the restore sets
/// `data-jump` on `#voice` before `data-open`, keeps it for the first paint and drops it after
/// two animation frames. Fails today: the restore sets `data-open` alone, so the button slides
/// down from the bar on every page.
#[test]
fn a_restore_after_a_navigation_does_not_slide() {
    scenario("a_restore_after_a_navigation_does_not_slide");
}

/// R48 (round 5): opening the chat by a click still slides (R21): no `data-jump` on the way.
/// Passes today; a guard for the restore's fix.
#[test]
fn opening_the_chat_by_a_click_still_slides() {
    scenario("opening_the_chat_by_a_click_still_slides");
}

/// R52 (round 6): the search palette (the real `search.js`, opened with `/`) folds the pie, Q
/// opens nothing while it is open, the saved chat is untouched, and Esc brings the chat back as it
/// was (the sheet hides the chat meanwhile). Fails today: `/` leaves Q's pie open over the palette.
#[test]
fn the_palette_hides_the_chat_and_keeps_it() {
    scenario("the_palette_hides_the_chat_and_keeps_it");
}

/// R53 (round 6): a script next to `voice.js` that reads `iter.voice`, run synchronously before
/// `#voice` is parsed, puts `voice-open` on `<html>` when the chat was open (nothing otherwise, no
/// throw on a broken value); a click open never sets it; Close and a pop-up drop it. Fails today:
/// there is no such script.
#[test]
fn the_early_restore_marks_the_page_before_voice_js() {
    scenario("the_early_restore_marks_the_page_before_voice_js");
}

/// R53 (round 6): with the chat open the script writes no place on `#voice` or the button through
/// a three-line draft, a scroll back, a new message and the talk status. Passes today; a guard.
#[test]
fn the_script_never_moves_the_open_button() {
    scenario("the_script_never_moves_the_open_button");
}

/// R58 (round 6): at rest the button sits in `header.bar [data-voice-slot]` after Search; the open
/// chat takes it to `#voice`; the move is a FLIP (animate or transform) only on the user's open or
/// close, never on a restore, never under reduced motion. Fails today: the button never leaves
/// `#voice`.
#[test]
fn the_button_rests_in_the_bar_and_flips_only_for_the_user() {
    scenario("the_button_rests_in_the_bar_and_flips_only_for_the_user");
}

/// R61 (round 8; replaces R57's `the_status_says_one_short_word`): no status line, no state word
/// in the chat; an error from /voice/now (listen's `error:` log line, a failed typed turn) is one
/// error toast per distinct error, never a `.voice-error` line; the closing ingest raises none.
/// Fails today: the error is a `.voice-error` line and no toast.
#[test]
fn no_status_line_and_errors_come_as_toasts() {
    scenario("no_status_line_and_errors_come_as_toasts");
}

/// R66 (round 8; replaces round 1's "Close stops listen only in talk mode"): × and Esc with listen
/// on post one `/voice/listen/stop`, in chat mode too; with listen off nothing; a restore, a pop-up
/// and the palette stop nothing. Fails today: in chat mode closing leaves listen running.
#[test]
fn closing_the_chat_stops_listening() {
    scenario("closing_the_chat_stops_listening");
}

/// Task 358, R11: a day's page holds the whole day, so voice.js loads no older conversations into
/// it at the top; on the newest day the open conversation still goes on live. Passes at fe77535
/// with the day page's markup (no Older link); it guards the days against 351's paging.
#[test]
fn a_day_page_loads_no_older_conversations() {
    scenario("a_day_page_loads_no_older_conversations");
}

/// Task 358, R11: an older day's page (`data-voice-before`) does not take the open conversation's
/// new lines. Passes at fe77535; it guards the older day's mark.
#[test]
fn an_older_day_does_not_take_the_open_conversation() {
    scenario("an_older_day_does_not_take_the_open_conversation");
}

// ---- task 358, round 3 ----------------------------------------------------------------------------

/// Task 358, R17: the bar's slot says `data-open` while the button is out of it (the open chat,
/// and the chat page from its load), so the sheet collapses it and Search takes its place. Fails
/// today: the slot is never marked.
#[test]
fn the_slot_says_open_while_the_button_is_out_of_the_bar() {
    scenario("the_slot_says_open_while_the_button_is_out_of_the_bar");
}

/// Task 358, R25: with an empty composer the button toggles text mode → mic mode (start, or
/// resume when paused) → text mode (pause); never the pie, never a send. Fails today: the idle
/// click focuses the composer.
#[test]
fn the_button_toggles_mic_and_text_on_an_empty_composer() {
    scenario("the_button_toggles_mic_and_text_on_an_empty_composer");
}

/// Task 358, R25: the same toggle on the chat page's composer. Fails today: the idle click
/// focuses the composer.
#[test]
fn on_the_chat_page_the_button_toggles_mic_and_text() {
    scenario("on_the_chat_page_the_button_toggles_mic_and_text");
}

/// Task 358, R26: a mic paused from elsewhere puts the chat in text mode (the field shows); a
/// resume puts it back in mic mode; in the bottom chat and on the chat page. Fails today: no mic
/// mode.
#[test]
fn a_paused_mic_shows_the_composer() {
    scenario("a_paused_mic_shows_the_composer");
}

/// Task 358, R27: mic mode says the agent's state in one word: Listening, Thinking, Reading,
/// Ingesting. Fails today: no word shows. Task 403 (R7): with an ellipsis, talking is "Speaking":
/// "Listening…", "Thinking…", "Speaking…", "Ingesting…", the same in the bottom chat and on the
/// chat page. Fails at task 403's start: "Reading", no ellipsis.
#[test]
fn mic_mode_says_the_agents_state_in_one_word() {
    scenario("mic_mode_says_the_agents_state_in_one_word");
}

/// Task 358, R29: the chat page's log shows no thinking row while a reply is due. Fails today:
/// voice.js adds "thinking…".
#[test]
fn no_thinking_row_on_the_chat_page() {
    scenario("no_thinking_row_on_the_chat_page");
}

/// Task 358, R23: a new conversation joining the newest day's page is headed by its time alone.
/// Fails today: the heading says the date too.
#[test]
fn a_new_session_on_the_day_page_shows_only_its_time() {
    scenario("a_new_session_on_the_day_page_shows_only_its_time");
}

/// Task 358, R32 (round 4): the closing ingest outlives the listen; while `/voice/now` says
/// `ingesting` with the loop stopped, the chat shows mic mode's "Ingesting" in place of the field,
/// then text mode once the ingest ends; in the bottom chat and on the chat page. Fails today: mic
/// mode needs a running listen.
#[test]
fn ingesting_shows_until_the_ingest_ends_after_listen_stopped() {
    scenario("ingesting_shows_until_the_ingest_ends_after_listen_stopped");
}

/// Task 371, R1 and R5: drawing the open conversation on the newest day's page sends
/// `iter:voice-drawn` on document, after the log holds it, so chat.js can tick the new session;
/// the bottom chat and an older day send nothing. Fails at a9eb818: voice.js sends no event.
#[test]
fn the_day_render_tells_the_chat_index() {
    scenario("the_day_render_tells_the_chat_index");
}

// ---- task 403 -------------------------------------------------------------------------------------

/// Task 403, R4: `#voice[data-mode]` says the mode ("text" or "mic") and the button's label what a
/// click does by the mode alone: "Start listening" in text mode (listen off or paused), "Send the
/// message" with a draft, "Stop listening" in mic mode (listening, thinking, talking, ingesting);
/// in the bottom chat and on the chat page. Fails today: no data-mode, "Resume listening" and
/// "Pause listening".
#[test]
fn the_button_says_what_a_click_does_by_mode() {
    scenario("the_button_says_what_a_click_does_by_mode");
}

/// Task 422, R1-R3: while only listen's closing ingest runs (listening false, activity
/// "ingesting") the composer still says "Ingesting…", but #voice's data-mode is "ingest", the
/// button says "Start listening" and a click POSTs /voice/listen/start once (no pause, resume or
/// stop); in the bottom chat and on the chat page. Fails today: data-mode "mic", "Stop listening",
/// and the click posts nothing.
#[test]
fn the_closing_ingest_alone_offers_start_not_stop() {
    scenario("the_closing_ingest_alone_offers_start_not_stop");
}

/// Task 403, R6: in mic mode the composer's form says `data-mic`, the text field is hidden, the
/// state word is not an input (not focusable, not editable, no textbox role) and nothing in the
/// composer takes focus; text mode drops `data-mic`. In the bottom chat and on the chat page.
/// Fails today: the form is never marked.
#[test]
fn in_mic_mode_the_state_is_a_status_not_a_field() {
    scenario("in_mic_mode_the_state_is_a_status_not_a_field");
}

// ---- task 372 -------------------------------------------------------------------------------------

/// Task 372, R2 and R3: on the newest page of a day (`data-voice-day`), a conversation started on
/// a later day (today, while `/` still shows yesterday) is not drawn there (no heading, no bubble,
/// no `iter:voice-drawn`), and the page reloads itself once to show it under Today. Fails today:
/// voice.js draws it into yesterday's log and never reloads.
#[test]
fn a_later_days_conversation_is_not_drawn_and_the_page_reloads_once() {
    scenario("a_later_days_conversation_is_not_drawn_and_the_page_reloads_once");
}

/// Task 372, R3: the empty `/` (no `data-voice-day`) does not draw the first conversation ever
/// either: it reloads once. Fails today: voice.js draws it into the empty page.
#[test]
fn the_empty_home_reloads_once_for_the_first_conversation() {
    scenario("the_empty_home_reloads_once_for_the_first_conversation");
}

/// Task 372, R4: no reload loop: a page loaded after the reload that still does not show the
/// conversation's day draws nothing and does not reload again for the same conversation id;
/// another id does reload once. Fails today: the first page never reloads.
#[test]
fn a_conversation_reloads_the_page_only_once() {
    scenario("a_conversation_reloads_the_page_only_once");
}

/// Task 372, R5: a conversation of the page's own day (also yesterday's going on after midnight)
/// is drawn as before and never reloads; an older day and the bottom chat never reload. Passes
/// today; a guard for the day check.
#[test]
fn a_conversation_of_the_pages_day_is_drawn_and_never_reloads() {
    scenario("a_conversation_of_the_pages_day_is_drawn_and_never_reloads");
}

/// Task 372, R3 and R6: the reload keeps the chat page's composer: the next page has the unsent
/// draft in its composer and the focus there (the composer had it), and does not reload again.
/// Fails today: the page never reloads, and nothing saves the chat page's draft or focus.
#[test]
fn a_reload_keeps_the_draft_and_the_focus_of_the_chat_page() {
    scenario("a_reload_keeps_the_draft_and_the_focus_of_the_chat_page");
}

// ---- task 424 -------------------------------------------------------------------------------------

/// Task 424, R1: on the chat page, after a live swap of `<main>` (fresh section, log, form and
/// field), a typed turn is sent from the fresh composer by fetch (POST /voice/send) without leaving
/// the page and the field is emptied: by Enter, a submit and the AI button; each send once, also
/// after a second swap whose `iter:live` comes twice. Fails today: voice.js listens on the detached
/// form of the load, so Enter sends nothing and the fresh form's submit is a navigation.
#[test]
fn the_chat_page_sends_by_fetch_after_a_live_swap() {
    scenario("the_chat_page_sends_by_fetch_after_a_live_swap");
}

/// Task 424, R2: after a swap the open conversation's next line is drawn into the fresh log (once,
/// one heading), `iter:voice-drawn` comes, and the old detached log gets nothing. Fails today:
/// voice.js draws into the log of the load.
#[test]
fn the_chat_page_draws_into_the_fresh_log_after_a_live_swap() {
    scenario("the_chat_page_draws_into_the_fresh_log_after_a_live_swap");
}

/// Task 424, R3: after a swap typing in the fresh field marks `#voice[data-draft]`, and mic mode
/// marks the fresh form `data-mic` with its state word (at once when the swap comes in mic mode);
/// a pause puts it back in text mode. Fails today: the detached composer is marked.
#[test]
fn the_chat_page_composer_follows_the_mic_and_the_draft_after_a_live_swap() {
    scenario("the_chat_page_composer_follows_the_mic_and_the_draft_after_a_live_swap");
}

// ---- task 360 -------------------------------------------------------------------------------------

/// Task 360, R1: an error toasted on the chat page is kept as `toasted` in sessionStorage
/// `iter.voice` (never as an open bottom chat), and a reload of the chat page with the same error
/// raises no toast. Fails today: save() skips the chat page, so the reload toasts again.
#[test]
fn a_reload_of_the_chat_page_does_not_toast_the_same_error_again() {
    scenario("a_reload_of_the_chat_page_does_not_toast_the_same_error_again");
}

/// Task 360, R2: the chat page adds `toasted` to the saved state and leaves the rest (an open
/// bottom chat, its mode and draft) as it is, so the next task page shows it without the same
/// toast; with no saved state and no error it writes nothing. Fails today on `toasted`.
#[test]
fn the_chat_page_keeps_the_rest_of_the_saved_state() {
    scenario("the_chat_page_keeps_the_rest_of_the_saved_state");
}

/// Task 360, R3: with no error from /voice/now the chat page clears `toasted` (an empty entry is
/// removed), so the same error coming back is toasted again. Fails today: nothing is kept at all.
#[test]
fn the_chat_page_clears_the_error_toasted_when_it_is_gone() {
    scenario("the_chat_page_clears_the_error_toasted_when_it_is_gone");
}

/// Task 360, R4: an error toasted on the chat page is not toasted again on a task page, and the
/// other way round. Fails today on the first half.
#[test]
fn an_error_toasted_on_one_page_is_not_toasted_on_the_other() {
    scenario("an_error_toasted_on_one_page_is_not_toasted_on_the_other");
}

/// Task 357, R6: in mic mode while listening, the draft from `/voice/heard` (polled every 400 ms)
/// takes the place of "Listening…" in the state slot (`data-heard`), and "Listening…" comes back
/// when it is empty; in the bottom chat and on the chat page. Fails today: never polled.
#[test]
fn in_mic_mode_the_users_words_show_as_they_speak() {
    scenario("in_mic_mode_the_users_words_show_as_they_speak");
}

/// Task 357, R6: `/voice/heard` is not polled with the chat closed, while the agent thinks, or in
/// text mode, so the fast poll costs nothing outside listening.
#[test]
fn the_users_words_are_polled_only_while_listening_in_mic_mode() {
    scenario("the_users_words_are_polled_only_while_listening_in_mic_mode");
}
