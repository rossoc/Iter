//! Task 181, round 2 (R9): the dates at their edges, on a clock the test sets. A day that daylight
//! saving makes 23 or 25 hours long, the now-line at 23:59 and at 00:00, and sessions that start
//! at midnight or cross it.
//!
//! The clock is `cx::set_now` (test-only, process-wide: the router runs the handlers on other
//! threads). Each test runs in a child process (`testutil::isolated_with`), so one test's clock
//! never reaches another, with `TZ` set to a zone that has the change on the days used.

use super::{
    cx::set_now,
    testutil::{Html, board_with_a_project, db, get, isolated_with},
};
use iter_core::{
    fixtures::{self, dt},
    models::{Task, parse_start_time},
};
use topcoat::router::StatusCode;

/// Copenhagen goes to summer time on 2026-03-29 (02:00 is skipped: 23 hours) and back on
/// 2026-10-25 (02:00-03:00 is lived twice: 25 hours).
const TZ: [(&str, &str); 1] = [("TZ", "Europe/Copenhagen")];

fn scheduled(project: i64, name: &str, at: &str) -> i64 {
    db().insert(&Task {
        start_time: parse_start_time(at),
        ..fixtures::task(project, name)
    })
    .expect("task inserts")
}

/// The hour rows of an agenda page: (label, the row's markup).
fn hours(html: &str) -> Vec<(String, &str)> {
    let starts: Vec<usize> = Html(html)
        .tags("li")
        .into_iter()
        .filter(|(_, tag)| Html::attr(tag, "class") == Some("hour"))
        .map(|(at, _)| at)
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(i, &at)| {
            let end = starts
                .get(i + 1)
                .copied()
                .unwrap_or_else(|| at + html[at..].find("</ol>").expect("the hours close"));
            let row = &html[at..end];
            let label = row
                .split_once("hour-label mono\">")
                .and_then(|(_, rest)| rest.split_once('<'))
                .map(|(label, _)| label.to_string())
                .expect("an hour label");
            (label, row)
        })
        .collect()
}

/// The labels of the hours that carry the now-line.
fn now_hours(html: &str) -> Vec<String> {
    hours(html)
        .into_iter()
        .filter(|(_, row)| row.contains("id=\"now\""))
        .map(|(label, _)| label)
        .collect()
}

fn agenda(board: i64, day: &str) -> String {
    let page = get(&format!("/board/{board}?date={day}"));
    assert_eq!(page.status, StatusCode::OK, "{day}: {}", page.body);
    page.body
}

/// A daylight-saving day lays out the 24 wall-clock hours once each, its cards in their hour
/// (02:30 does not exist on 2026-03-29 and happens twice on 2026-10-25), and the now-line in the
/// last hour at 23:59.
#[test]
fn a_daylight_saving_day_has_each_hour_once() {
    if isolated_with(
        module_path!(),
        "a_daylight_saving_day_has_each_hour_once",
        None,
        &TZ,
    ) {
        return;
    }
    let (board, project) = board_with_a_project("Week", "app", None);
    let wanted: Vec<String> = (0..24).map(|h| format!("{h:02}:00")).collect();
    for day in ["2026-03-29", "2026-10-25"] {
        scheduled(project, &format!("Night {day}"), &format!("{day} 02:30"));
        set_now(dt(&format!("{day} 23:59")));
        let html = agenda(board, day);
        let rows = hours(&html);
        let labels: Vec<String> = rows.iter().map(|(l, _)| l.clone()).collect();
        assert_eq!(labels, wanted, "{day}: one row per hour");
        assert!(
            rows[2].1.contains(&format!("Night {day}")),
            "{day}: the 02:30 card is in the 02:00 row"
        );
        assert_eq!(now_hours(&html), ["23:00"], "{day} at 23:59");
    }
}

/// The now-line is on today's page only: at 23:59 in the last hour, at 00:00 in the first hour
/// of the next day, and never on the other day.
#[test]
fn the_now_line_follows_midnight() {
    if isolated_with(module_path!(), "the_now_line_follows_midnight", None, &TZ) {
        return;
    }
    let (board, _) = board_with_a_project("Week", "app", None);
    set_now(dt("2026-09-28 23:59"));
    assert_eq!(now_hours(&agenda(board, "2026-09-28")), ["23:00"]);
    assert!(now_hours(&agenda(board, "2026-09-29")).is_empty());

    set_now(dt("2026-09-29 00:00"));
    assert!(now_hours(&agenda(board, "2026-09-28")).is_empty());
    let today = agenda(board, "2026-09-29");
    assert_eq!(now_hours(&today), ["00:00"]);
    assert!(
        today.contains("aria-current=\"date\""),
        "the Today button marks the new day"
    );
    // a page with no date is today's, by the clock set
    let page = get(&format!("/board/{board}"));
    assert_eq!(now_hours(&page.body), ["00:00"], "no date: the clock's day");
}

/// A session that starts at 00:00, one that crosses midnight and an open one started before it,
/// on the task's Sessions tab: the start in full, an end on the next day with its date, and the
/// open one counted to the clock across midnight.
#[test]
fn sessions_at_and_across_midnight() {
    if isolated_with(module_path!(), "sessions_at_and_across_midnight", None, &TZ) {
        return;
    }
    let (_, project) = board_with_a_project("Week", "app", None);
    let db = db();
    let task = fixtures::add_task(&db, project, "Night shift");
    fixtures::add_session(
        &db,
        task,
        dt("2026-09-27 00:00"),
        Some(dt("2026-09-27 00:30")),
    );
    fixtures::add_session(
        &db,
        task,
        dt("2026-09-27 23:00"),
        Some(dt("2026-09-28 00:30")),
    );
    fixtures::add_session(&db, task, dt("2026-09-28 23:30"), None);
    set_now(dt("2026-09-29 00:15"));
    let page = get(&format!("/task/{task}?tab=sessions"));
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    for wanted in [
        "datetime=\"2026-09-27T00:00\"",
        ">2026-09-27 00:00<",
        ">00:30<",
        ">2026-09-28 00:30<",
        ">01:30<",
        ">2026-09-28 23:30<",
        ">00:45<",
    ] {
        assert!(page.body.contains(wanted), "{wanted} in {}", page.body);
    }
}
