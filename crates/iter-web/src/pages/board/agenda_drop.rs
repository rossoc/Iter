//! The agenda's POST route (`POST /board/{id}/schedule`); the form and transaction are in `pages/board/drop.rs`.

use crate::{
    pages::board::{
        agenda_cards::links,
        drop::{Drop, back_or, drop_on},
    },
    prelude::*,
};
use iter_core::{
    models::{DEFAULT_DURATION, Task, TaskStatus, parse_start_time, start_time_error},
    reporting::parse_day,
};
use topcoat::router::content::Json;

const DONE_STAYS: &str = "A done task stays in the hour it was planned for.";

/// A task with no duration gets the default duration ([`DEFAULT_DURATION`]), so it has a length on the agenda. A done task is
/// history (task 152): its hour is when it was planned, and it is not moved.
fn schedule(task: &mut Task, target: &str) -> std::result::Result<(), String> {
    if task.status == TaskStatus::Done {
        return Err(DONE_STAYS.to_string());
    }
    let target = target.trim();
    if target.is_empty() {
        task.start_time = None;
        return Ok(());
    }
    let start = parse_start_time(target).ok_or_else(|| start_time_error(target))?;
    task.start_time = Some(start);
    task.duration.get_or_insert(DEFAULT_DURATION);
    Ok(())
}

/// The URL is rebuilt from the parsed day, never taken from the request text.
fn schedule_back(id: i64, date: Option<&str>, task: i64) -> Option<String> {
    let day = parse_day(date?).ok()?;
    Some(links(id, day).moved(task))
}

#[route(POST "/board/{id}/schedule")]
pub(super) async fn schedule_task(cx: &Cx, Form(drop): Form<Drop>) -> Result<Json<bool>> {
    let id = path_id(cx)?;
    let done = drop_on(id, &drop, |task, target| {
        schedule(task, target).map(|()| None)
    })?;
    back_or(done, schedule_back(id, drop.date.as_deref(), drop.task_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::models::Duration;

    fn task() -> Task {
        iter_core::fixtures::task(1, "")
    }

    #[test]
    fn a_pick_form_lands_back_on_the_day_and_the_card() {
        assert_eq!(
            schedule_back(2, Some("2026-09-29"), 7).as_deref(),
            Some("/board/2?date=2026-09-29&moved=7#card-7")
        );
        // no day, or a bad one: no redirect (and no text of the request in a URL)
        assert_eq!(schedule_back(2, None, 7), None);
        assert_eq!(schedule_back(2, Some("//evil.example"), 7), None);
    }

    #[test]
    fn dropping_on_an_hour_schedules_with_a_default_hour() {
        let mut t = task();
        schedule(&mut t, "2026-09-28 09:00").expect("valid slot");
        assert_eq!(t.start_time, parse_start_time("2026-09-28 09:00"));
        assert_eq!(t.duration, Some(Duration(60)));
    }

    #[test]
    fn scheduling_keeps_an_existing_duration() {
        let mut t = task();
        t.duration = Some(Duration(90));
        schedule(&mut t, "2026-09-28 09:00").expect("valid slot");
        assert_eq!(t.duration, Some(Duration(90)));
    }

    #[test]
    fn dropping_on_a_list_unschedules() {
        let mut t = task();
        schedule(&mut t, "2026-09-28 09:00").expect("valid slot");
        schedule(&mut t, "").expect("empty target unschedules");
        assert_eq!(t.start_time, None);
        assert!(schedule(&mut t, "later").is_err());
    }

    /// Task 152 R16: a done task is neither moved nor unscheduled.
    #[test]
    fn a_done_task_is_not_moved() {
        let mut t = task();
        t.status = TaskStatus::Done;
        t.start_time = parse_start_time("2026-09-28 09:00");
        for target in ["2026-09-29 10:00", ""] {
            assert_eq!(schedule(&mut t, target), Err(DONE_STAYS.to_string()));
            assert_eq!(t.start_time, parse_start_time("2026-09-28 09:00"));
        }
    }

    /// Task 174 R6: a drop on a slot that does not parse says the shared start-time error, with
    /// its example.
    #[test]
    fn a_bad_slot_is_refused_in_the_shared_wording() {
        let refused = schedule(&mut task(), " later ").expect_err("refused");
        assert_eq!(refused, iter_core::models::start_time_error("later"));
    }
}
