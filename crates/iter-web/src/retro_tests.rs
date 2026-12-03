//! Task 152, step 2: the board's Retrospective tab (`/board/{id}/retrospective?from=`), read
//! through the real router: the period's rows and their verdicts, the period links, the comment
//! form, and the grace chosen on the board's Settings form. Core's own tests
//! (`iter-core/tests/retro.rs`) hold the period math and the verdict boundaries.
//!
//! Like every router test, a test runs again in a child process with a scratch config folder and
//! database (`testutil::isolated_in`).

use super::testutil::{Html, board_with_a_project, db, get, isolated_in, ok, post};
use crate::url::board_retro_url;
use iter_core::{
    fixtures::{self, day},
    models::{Duration, Task, TaskStatus},
};
use topcoat::router::StatusCode;

/// Board `Week` with project `app`. In the period 2026-09-21 to 2026-10-05: `write docs` (Tue
/// 29 09:00 for 1h, done 11:10), `fix login` (Wed 30 14:00 for 30m, still queued),
/// `answer mail` (no schedule, done Thu 1 Oct 08:00); `next sprint` outside it. The board's id.
fn world() -> i64 {
    let (board, project) = board_with_a_project("Week", "app", None);
    let db = db();
    // (name, scheduled start, minutes, done at); "" or 0: none; done when it has a done_at
    for (name, start, minutes, done_at) in [
        ("write docs", "2026-09-29 09:00", 60, "2026-09-29 11:10"),
        ("fix login", "2026-09-30 14:00", 30, ""),
        ("answer mail", "", 0, "2026-10-01 08:00"),
        ("next sprint", "2026-10-05 09:00", 60, "2026-10-05 10:00"),
    ] {
        let id = db
            .insert(&Task {
                status: match done_at {
                    "" => TaskStatus::Queue,
                    _ => TaskStatus::Done,
                },
                start_time: (!start.is_empty()).then(|| fixtures::dt(start)),
                duration: (minutes > 0).then_some(Duration(minutes)),
                ..fixtures::task(project, name)
            })
            .expect("task");
        if !done_at.is_empty() {
            db.set_done_at(id, done_at);
        }
    }
    board
}

/// The `<tr>` of the page holding `title`.
fn row<'a>(page: &'a str, title: &str) -> &'a str {
    let html = Html(page);
    html.tags("tr")
        .into_iter()
        .map(|(at, _)| html.element(at, "tr"))
        .find(|tr| tr.contains(title))
        .unwrap_or_else(|| panic!("no row for {title:?}"))
}

/// R6, R8, R9, R10: the tab lists the period's rows (scheduled or done in it), each with its
/// schedule or "Not scheduled", its completion or "Not done", the offset from the scheduled end
/// and the verdict under the default grace (`day`); a task of another period is left out; the
/// period links go back and forth by two weeks from the snapped start; the frame is sound.
/// Fails today: there is no such page.
#[test]
fn the_retrospective_compares_the_period_with_what_was_done() {
    if isolated_in(
        module_path!(),
        "the_retrospective_compares_the_period_with_what_was_done",
        None,
    ) {
        return;
    }
    let board = world();
    let page = ok(&board_retro_url(board, Some(day("2026-09-29"))));
    let problems = Html(&page).problems();
    assert!(problems.is_empty(), "{problems:?}");
    assert!(
        !page.contains("next sprint"),
        "another period's task is left out"
    );

    let done = row(&page, "write docs");
    assert!(done.contains("01:10 late"), "{done}");
    assert!(done.contains("On time"), "within the day's grace: {done}");
    let open = row(&page, "fix login");
    assert!(open.contains("Not done"), "{open}");
    let unplanned = row(&page, "answer mail");
    assert!(unplanned.contains("Not scheduled"), "{unplanned}");
    assert!(unplanned.contains("Unplanned"), "{unplanned}");

    for from in ["2026-09-07", "2026-10-05"] {
        let link = format!("href=\"/board/{}/retrospective?from={from}", board);
        assert!(page.contains(&link), "a period link {link}");
    }
}

/// The comment form of a retrospective page: (its action, the body a browser sends with
/// `comment` set to `text`).
fn comment_form(page: &str, text: &str) -> (String, String) {
    let html = Html(page);
    let (_, form) = html
        .tags("form")
        .into_iter()
        .find(|(at, _)| html.element(*at, "form").contains("name=\"comment\""))
        .expect("a form with a comment field");
    let action = Html::attr(form, "action").expect("an action");
    assert_eq!(
        Html::attr(form, "method"),
        Some("post"),
        "the comment is posted"
    );
    (
        action.replace("&amp;", "&"),
        html.filled_with(action, "comment", text),
    )
}

/// R11: the period's comment is saved by its form and lands back on the same period; saved
/// again empty, its row is deleted. Fails today: there is no such page.
#[test]
fn a_retrospective_comment_round_trips_and_empty_deletes() {
    if isolated_in(
        module_path!(),
        "a_retrospective_comment_round_trips_and_empty_deletes",
        None,
    ) {
        return;
    }
    let board = world();
    let path = board_retro_url(board, Some(day("2026-09-29")));
    let (action, body) = comment_form(&ok(&path), "Too many meetings.");
    let saved = post(&action, &body, "navigate", Some(&path));
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    let back = saved.header("location").unwrap_or_default().to_string();
    assert!(
        back.contains(&format!("/board/{board}/retrospective")) && back.contains("2026-09-21"),
        "lands on the same period: {back}"
    );
    let page = ok(&back);
    assert!(page.contains("Too many meetings."), "the comment is shown");
    // R20: the comment is optional, so the form says nothing is required
    assert!(!page.contains("required-note"), "no \"* Required\" note");
    // another period has no comment
    assert!(!ok(&board_retro_url(board, Some(day("2026-10-05")))).contains("Too many meetings."));

    let (action, body) = comment_form(&page, "");
    let cleared = post(&action, &body, "navigate", Some(&back));
    assert_eq!(cleared.status, StatusCode::SEE_OTHER, "{}", cleared.body);
    assert!(!ok(&back).contains("Too many meetings."));
    assert_eq!(
        db().retro_comment(board, day("2026-09-21")).expect("reads"),
        None,
        "an empty comment deletes its row"
    );
}

/// The options of the `retro_grace` select of `page`: (value, selected).
fn grace_options(page: &str) -> Vec<(String, bool)> {
    let html = Html(page);
    let (at, _) = html
        .tags("select")
        .into_iter()
        .find(|(_, tag)| Html::attr(tag, "name") == Some("retro_grace"))
        .expect("a retro_grace select");
    let select = html.element(at, "select");
    Html(select)
        .tags("option")
        .into_iter()
        .map(|(_, tag)| {
            (
                Html::attr(tag, "value").unwrap_or("").to_string(),
                Html::attr(tag, "selected").is_some(),
            )
        })
        .collect()
}

/// R9: the board's Settings form chooses the grace (`day` by default); saved as `1h`, it is kept
/// and the retrospective judges with it: done 01:10 after its end is late.
/// Fails today: the form has no such field.
#[test]
fn the_board_settings_choose_the_grace() {
    if isolated_in(module_path!(), "the_board_settings_choose_the_grace", None) {
        return;
    }
    let board = world();
    let edit = format!("/board/{board}/edit");
    let form = ok(&edit);
    let options = grace_options(&form);
    let values: Vec<&str> = options.iter().map(|(v, _)| v.as_str()).collect();
    assert_eq!(values, ["none", "15m", "1h", "day"]);
    let chosen: Vec<&str> = options
        .iter()
        .filter(|(_, on)| *on)
        .map(|(v, _)| v.as_str())
        .collect();
    assert_eq!(chosen, ["day"], "day unless set");

    let body = Html(&form).filled_with(&edit, "retro_grace", "1h");
    let saved = post(&edit, &body, "navigate", Some(&edit));
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    let chosen: Vec<String> = grace_options(&ok(&edit))
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(v, _)| v)
        .collect();
    assert_eq!(chosen, ["1h"]);

    let page = ok(&board_retro_url(board, Some(day("2026-09-29"))));
    let done = row(&page, "write docs");
    assert!(done.contains("Late"), "{done}");
    assert!(!done.contains("On time"), "{done}");
}

/// R6: a bad or missing `from` is this period, not an error.
#[test]
fn a_bad_from_is_this_period() {
    if isolated_in(module_path!(), "a_bad_from_is_this_period", None) {
        return;
    }
    let board = world();
    for path in [
        format!("/board/{board}/retrospective"),
        format!("/board/{board}/retrospective?from=nonsense"),
    ] {
        assert_eq!(get(&path).status, StatusCode::OK, "{path}");
    }
}
