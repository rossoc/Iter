//! Task 333: a board move (a pick form on the Agenda or the Matrix, or a drag-and-drop) says so
//! only through the toasts. The page reloaded with `?moved=<task>` has no inline banner (no
//! `.board-notes`, no `<p class="notice">`) and hands its "Moved <task> to <place>" to the toast
//! region; the flash layer adds no "Task moved." of its own, and `board.js` neither leaves one
//! for the next page nor builds an inline error note for a failed drop.
//!
//! Like `matrix_view_tests`, each server test runs again in a child process whose config folder
//! and database are a scratch folder.

use super::{
    matrix_view_tests::board_with_a_placed_task,
    toast_tests::{Answer, get, isolated_in, post},
};
use iter_core::models::TaskLabel;
use topcoat::router::StatusCode;

fn ok(path: &str) -> Answer {
    let page = get(path);
    assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    page
}

/// What the move message says for the fixture's task (`pick::moved_note` of its card's label).
fn moved(task: i64, to: &str) -> String {
    let label = TaskLabel {
        id: task,
        project: "app".into(),
        title: "Placed task".into(),
    };
    format!("Moved {label} to {to}")
}

/// The toast region, from its opening tag to the first `</div>` after it: its own attributes and
/// a toast the server rendered in it.
fn toast_region(page: &Answer) -> String {
    let frame = page.outside_main();
    let at = frame
        .find("id=\"toasts\"")
        .unwrap_or_else(|| panic!("the toast region in the frame: {frame}"));
    let open = frame[..at].rfind('<').expect("inside a tag");
    let close = at + frame[at..].find("</div>").expect("the region closes");
    frame[open..close].to_string()
}

/// Up to 200 bytes of `body` from where `marker` is, for a failure message.
fn near<'a>(body: &'a str, marker: &str) -> &'a str {
    let at = body.find(marker).unwrap_or(0);
    let end = (at + 200).min(body.len());
    let end = (end..=body.len())
        .find(|&i| body.is_char_boundary(i))
        .unwrap_or(body.len());
    &body[at..end]
}

/// R1: no inline banner on a board page, and the move is in the toast region, once.
fn assert_moved_by_toast_only(page: &Answer, message: &str) {
    assert!(
        !page.body.contains("board-notes"),
        "no inline notes region on the board: {}",
        near(&page.body, "board-notes")
    );
    assert!(
        !page.body.contains("class=\"notice"),
        "no inline notice banner on the board: {}",
        near(&page.body, "class=\"notice")
    );
    let region = toast_region(page);
    assert!(
        region.contains(message),
        "the toast region carries {message:?}: {region}"
    );
    assert_eq!(
        page.body.matches(message).count(),
        1,
        "the move is said once, by the toast: {}",
        near(&page.body, message)
    );
}

/// R1: the matrix after a move (`?moved=<task>`) has no `.board-notes` and no `<p class="notice">`
/// and its toast region carries "Moved app/Placed task #N to Important, urgent". Fails today: the
/// note is an inline `<p class="notice">` in `.board-notes`, and nothing goes to the toasts.
#[test]
fn a_move_on_the_matrix_is_a_toast_not_a_banner() {
    if isolated_in(
        module_path!(),
        "a_move_on_the_matrix_is_a_toast_not_a_banner",
        None,
    ) {
        return;
    }
    let (board, task) = board_with_a_placed_task();
    let page = ok(&format!("/board/{board}/matrix?moved={task}"));
    assert_moved_by_toast_only(&page, &moved(task, "Important, urgent"));
}

/// R1: the same on the agenda: "Moved app/Placed task #N to Unscheduled" in the toast region, no
/// inline banner. Fails today, as on the matrix.
#[test]
fn a_move_on_the_agenda_is_a_toast_not_a_banner() {
    if isolated_in(
        module_path!(),
        "a_move_on_the_agenda_is_a_toast_not_a_banner",
        None,
    ) {
        return;
    }
    let (board, task) = board_with_a_placed_task();
    let page = ok(&format!("/board/{board}?date=2026-09-29&moved={task}"));
    assert_moved_by_toast_only(&page, &moved(task, "Unscheduled"));
}

/// R1/R4: with the toasts off the board still has no banner: the move goes to the region (which
/// is always rendered), and toast.js says it to a screen reader without showing it. Fails today:
/// the banner is there and the region is not.
#[test]
fn turned_off_a_move_still_goes_to_the_toast_region() {
    if isolated_in(
        module_path!(),
        "turned_off_a_move_still_goes_to_the_toast_region",
        Some("notifications:\n  enabled: false\n  seconds: 5\n"),
    ) {
        return;
    }
    let (board, task) = board_with_a_placed_task();
    let page = ok(&format!("/board/{board}/matrix?moved={task}"));
    assert_moved_by_toast_only(&page, &moved(task, "Important, urgent"));
    assert!(
        toast_region(&page).contains("data-enabled=\"false\""),
        "the region says the toasts are off: {}",
        toast_region(&page)
    );
}

/// Without `?moved` the region carries no move (a reload does not say it again). Passes today.
#[test]
fn a_board_without_a_move_says_none() {
    if isolated_in(module_path!(), "a_board_without_a_move_says_none", None) {
        return;
    }
    let (board, _) = board_with_a_placed_task();
    let page = ok(&format!("/board/{board}/matrix"));
    assert!(
        !page.body.contains("Moved "),
        "no move said: {}",
        near(&page.body, "Moved ")
    );
}

/// R1: a pick form's move (a 303 back to `?moved=`) sets no flash cookie: the reloaded page's
/// own "Moved X to Y" is the one toast, not a second "Task moved.". Fails today: the flash layer
/// gives `/board/{}/matrix` and `/board/{}/schedule` "Task moved.".
#[test]
fn a_pick_form_move_sets_no_flash_cookie() {
    if isolated_in(
        module_path!(),
        "a_pick_form_move_sets_no_flash_cookie",
        None,
    ) {
        return;
    }
    let (board, task) = board_with_a_placed_task();
    let from = format!("http://127.0.0.1:3000/board/{board}/matrix?pick={task}");
    let placed = post(
        &format!("/board/{board}/matrix"),
        &format!("task_id={task}&target=important&form=1"),
        "navigate",
        Some(&from),
    );
    assert_eq!(placed.status, StatusCode::SEE_OTHER, "{}", placed.body);
    assert!(
        placed
            .cookies()
            .iter()
            .all(|c| !c.starts_with("iter_flash=")),
        "no flash for a matrix move: {:?}",
        placed.cookies()
    );

    let from = format!("http://127.0.0.1:3000/board/{board}?date=2026-09-29&pick={task}");
    let scheduled = post(
        &format!("/board/{board}/schedule"),
        &format!("task_id={task}&target=2026-09-29+10%3A00&date=2026-09-29"),
        "navigate",
        Some(&from),
    );
    assert_eq!(
        scheduled.status,
        StatusCode::SEE_OTHER,
        "{}",
        scheduled.body
    );
    assert!(
        scheduled
            .cookies()
            .iter()
            .all(|c| !c.starts_with("iter_flash=")),
        "no flash for an agenda move: {:?}",
        scheduled.cookies()
    );
}

fn board_js() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages/site/board.js");
    std::fs::read_to_string(&path).expect("board.js reads")
}

/// R1: `board.js` leaves no "Task moved." for the next page (the reload with `?moved` has the
/// server's own message) and rewrites no `.board-notes`. Fails today.
#[test]
fn board_js_leaves_no_second_toast_and_no_notes() {
    let script = board_js();
    assert!(
        !script.contains("Task moved."),
        "board.js leaves no \"Task moved.\" with iterToast.next"
    );
    assert!(
        !script.contains("board-notes"),
        "board.js knows no inline notes region"
    );
}

/// R2: a failed drop is a red toast whatever the setting: `board.js` builds no inline
/// `.notice.error` note and still raises the error toast. Fails today: the toasts-off branch
/// writes a `<p class="notice error" role="alert">` into the board.
#[test]
fn board_js_says_a_failed_drop_only_with_a_red_toast() {
    let script = board_js();
    assert!(
        !script.contains("notice error"),
        "board.js builds no inline error note"
    );
    assert!(
        script.contains("iterToast(\"error\"") || script.contains("iterToast('error'"),
        "a failed drop raises a red toast"
    );
}
