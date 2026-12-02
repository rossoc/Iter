//! Gathering the numbers an `info` report is made of: the days covered and the per-task and
//! per-project breakdowns, free of any command line.

use super::{
    DateRange, ProjectReport, TaskReport, Total, merged_total_minutes, non_empty, session_rows,
};
use crate::config::config;
use crate::db::{Db, Table};
use crate::error::{IterError, Result};
use crate::models::{Project, Session, Task};
use chrono::{NaiveDate, NaiveDateTime};
use std::collections::HashMap;

/// Total minutes across `sessions`, with the pause threshold from the config; [`merged_total_minutes`] takes an explicit gap.
pub fn total_minutes(sessions: &[Session], now: NaiveDateTime) -> i64 {
    merged_total_minutes(sessions, now, config().pause_gap_minutes)
}

pub fn parse_day(value: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| IterError::InvalidDate(value.to_string()))
}

impl DateRange {
    /// The days an `info` report covers: `date` (or nothing) is one day; `from`/`to` an interval
    /// (`to` defaults to `today`, `from` to unbounded). The caller keeps `date` apart from the rest.
    pub fn resolve(
        date: Option<&str>,
        from: Option<&str>,
        to: Option<&str>,
        today: NaiveDate,
    ) -> Result<DateRange> {
        let day = |value: Option<&str>| value.map(parse_day).transpose();
        if from.is_none() && to.is_none() {
            return Ok(DateRange::day(day(date)?.unwrap_or(today)));
        }
        let from = day(from)?;
        let to = day(to)?.unwrap_or(today);
        if let Some(from) = from
            && from > to
        {
            return Err(IterError::InvalidDateRange {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
        Ok(DateRange { from, to })
    }
}

/// One `TaskReport` per task of `tasks` with sessions in `by_task` (consumed), plus the union of
/// the sessions used. `dated` shows each session's date.
fn build_task_reports(
    tasks: Vec<Task>,
    by_task: &mut HashMap<i64, Vec<Session>>,
    now: NaiveDateTime,
    dated: bool,
) -> (Vec<TaskReport>, Vec<Session>) {
    let mut reports = Vec::new();
    let mut all = Vec::new();
    for task in tasks {
        let Some(sessions) = by_task.remove(&task.id()) else {
            continue; // nothing in the period -- left out of the report
        };
        let total_minutes = total_minutes(&sessions, now);
        reports.push(TaskReport::new(
            task.id(),
            task.name,
            task.status,
            total_minutes,
            non_empty(&task.description),
            session_rows(&sessions, now, dated),
        ));
        all.extend(sessions);
    }
    (reports, all)
}

/// `items` grouped by `key`, each group in the order given.
fn grouped<T>(items: Vec<T>, key: impl Fn(&T) -> i64) -> HashMap<i64, Vec<T>> {
    let mut groups: HashMap<i64, Vec<T>> = HashMap::new();
    for item in items {
        groups.entry(key(&item)).or_default().push(item);
    }
    groups
}

fn sessions_by_task(sessions: Vec<Session>) -> HashMap<i64, Vec<Session>> {
    grouped(sessions, |s| s.task_id)
}

/// One `TaskReport` per task of `project_id` with a session in `range`; two queries in all.
pub fn task_reports(
    db: &Db,
    project_id: i64,
    range: DateRange,
    now: NaiveDateTime,
) -> Result<(Vec<TaskReport>, Vec<Session>)> {
    let mut by_task =
        sessions_by_task(db.sessions_for_projects_in_range(&[project_id], range.from, range.to)?);
    let tasks = db.tasks_with_sessions_in_range(&[project_id], range.from, range.to)?;
    Ok(build_task_reports(
        tasks,
        &mut by_task,
        now,
        range.single_day().is_none(),
    ))
}

/// [`task_reports`] one level up: one `ProjectReport` per project with a session in `range`, plus
/// the union of all sessions; one sessions query and one query of the tasks with a session in
/// `range` in all.
pub fn project_reports(
    db: &Db,
    projects: &[Project],
    range: DateRange,
    now: NaiveDateTime,
) -> Result<(Vec<ProjectReport>, Vec<Session>)> {
    let ids: Vec<i64> = projects.iter().map(Project::id).collect();
    let mut by_task =
        sessions_by_task(db.sessions_for_projects_in_range(&ids, range.from, range.to)?);
    let mut tasks_of = grouped(
        db.tasks_with_sessions_in_range(&ids, range.from, range.to)?,
        |t| t.project_id,
    );
    let dated = range.single_day().is_none();

    let mut reports = Vec::new();
    let mut all = Vec::new();
    for project in projects {
        let tasks = tasks_of.remove(&project.id()).unwrap_or_default();
        let (tasks, sessions) = build_task_reports(tasks, &mut by_task, now, dated);
        if tasks.is_empty() {
            continue;
        }
        reports.push(ProjectReport {
            id: project.id(),
            name: project.name.clone(),
            total: Total::new(total_minutes(&sessions, now)),
            description: non_empty(&project.description),
            tasks,
        });
        all.extend(sessions);
    }
    Ok((reports, all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{self, dt};
    use crate::models::TaskStatus;

    /// The per-project loop, as the reference for the batch.
    fn per_project(
        db: &Db,
        projects: &[Project],
        range: DateRange,
        now: NaiveDateTime,
    ) -> (Vec<ProjectReport>, Vec<Session>) {
        let mut reports = Vec::new();
        let mut all = Vec::new();
        for project in projects {
            let (tasks, sessions) = task_reports(db, project.id(), range, now).expect("tasks");
            if tasks.is_empty() {
                continue;
            }
            reports.push(ProjectReport {
                id: project.id(),
                name: project.name.clone(),
                total: Total::new(total_minutes(&sessions, now)),
                description: non_empty(&project.description),
                tasks,
            });
            all.extend(sessions);
        }
        (reports, all)
    }

    fn project(db: &Db, name: &str) -> Project {
        let mut p = fixtures::project(name);
        p.description = format!("about {name}");
        let id = db.insert(&p).expect("project");
        db.get::<Project>(id).expect("read").expect("row")
    }

    fn task(db: &Db, project: &Project, name: &str) -> i64 {
        let mut t = Task::template(project.id(), String::new(), TaskStatus::Wip);
        t.name = name.into();
        t.status = TaskStatus::Wip;
        db.insert(&t).expect("task")
    }

    fn session(db: &Db, task_id: i64, start: &str, end: Option<&str>) {
        let session = Session {
            message: Some("note".into()),
            ..fixtures::session(task_id, dt(start), end.map(dt))
        };
        db.insert(&session).expect("session");
    }

    #[test]
    fn the_batched_report_equals_the_per_project_one() {
        let db = fixtures::db();
        // Three projects (the middle one is idle), tasks created out of
        // alphabetical order, and overlapping sessions across projects.
        let (a, b, c) = (
            project(&db, "alpha"),
            project(&db, "beta"),
            project(&db, "gamma"),
        );
        let (a2, a1) = (task(&db, &a, "zed"), task(&db, &a, "amp"));
        let b1 = task(&db, &b, "idle");
        let c1 = task(&db, &c, "solo");
        let c2 = task(&db, &c, "empty");
        session(&db, a1, "2026-09-28 09:00", Some("2026-09-28 10:00"));
        session(&db, a2, "2026-09-28 09:30", Some("2026-09-28 11:00"));
        session(&db, a2, "2026-09-29 08:00", Some("2026-09-29 08:45"));
        session(&db, c1, "2026-09-28 09:15", Some("2026-09-28 09:45"));
        session(&db, c1, "2026-09-29 13:00", None);
        session(&db, b1, "2026-01-05 09:00", Some("2026-01-05 10:00"));
        let _ = c2;
        let now = dt("2026-09-29 15:00");
        let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").expect("day");
        let projects = [a, b, c];
        for range in [
            DateRange::day(day("2026-09-28")),
            DateRange {
                from: Some(day("2026-09-27")),
                to: day("2026-09-29"),
            },
            DateRange {
                from: None,
                to: day("2026-09-29"),
            },
        ] {
            let batched = project_reports(&db, &projects, range, now).expect("batch");
            let looped = per_project(&db, &projects, range, now);
            assert_eq!(format!("{batched:?}"), format!("{looped:?}"));
        }
        let all_time = DateRange {
            from: None,
            to: day("2026-09-29"),
        };
        let (reports, _) = project_reports(&db, &projects, all_time, now).expect("batch");
        // Report order follows the projects; tasks come by name.
        let names: Vec<_> = reports.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["alpha", "beta", "gamma"]);
        let tasks: Vec<_> = reports[0].tasks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(tasks, ["amp", "zed"]);
    }

    /// [`project_reports`] as it was before task 171: every task of the projects read
    /// (`tasks_for_projects`), the ones without a session in range dropped in Rust.
    fn read_every_task(
        db: &Db,
        projects: &[Project],
        range: DateRange,
        now: NaiveDateTime,
    ) -> (Vec<ProjectReport>, Vec<Session>) {
        let ids: Vec<i64> = projects.iter().map(Project::id).collect();
        let mut by_task = sessions_by_task(
            db.sessions_for_projects_in_range(&ids, range.from, range.to)
                .expect("sessions"),
        );
        let mut tasks_of = grouped(db.tasks_for_projects(&ids).expect("tasks"), |t| {
            t.project_id
        });
        let dated = range.single_day().is_none();
        let mut reports = Vec::new();
        let mut all = Vec::new();
        for project in projects {
            let tasks = tasks_of.remove(&project.id()).unwrap_or_default();
            let (tasks, sessions) = build_task_reports(tasks, &mut by_task, now, dated);
            if tasks.is_empty() {
                continue;
            }
            reports.push(ProjectReport {
                id: project.id(),
                name: project.name.clone(),
                total: Total::new(total_minutes(&sessions, now)),
                description: non_empty(&project.description),
                tasks,
            });
            all.extend(sessions);
        }
        (reports, all)
    }

    /// Projects `alpha`, `beta`, `gamma` with tasks done and open, described or not, without
    /// sessions, with sessions only outside 2026-09-28..29, and with sessions straddling its
    /// edges; the projects in order and the ids of `alpha`'s tasks `zed`, `amp`, `quiet`.
    fn report_world(db: &Db) -> ([Project; 3], [i64; 3]) {
        let (a, b, c) = (
            project(db, "alpha"),
            project(db, "beta"),
            project(db, "gamma"),
        );
        let zed = task(db, &a, "zed");
        let amp = task(db, &a, "amp");
        let quiet = task(db, &a, "quiet");
        let mut finished = db.get::<Task>(amp).expect("read").expect("row");
        finished.status = TaskStatus::Done;
        finished.description = "the amp, done".into();
        db.update(amp, &finished).expect("done");
        let old = task(db, &b, "old");
        let solo = task(db, &c, "solo");
        let edge = task(db, &c, "edge");
        // in range, two of the same task
        session(db, zed, "2026-09-28 09:30", Some("2026-09-28 11:00"));
        session(db, zed, "2026-09-29 08:00", Some("2026-09-29 08:45"));
        session(db, amp, "2026-09-28 09:00", Some("2026-09-28 10:00"));
        // outside the range only
        session(db, old, "2026-01-05 09:00", Some("2026-01-05 10:00"));
        // starts the day before, ends inside; starts on the last day, ends the day after
        session(db, edge, "2026-09-27 23:00", Some("2026-09-28 01:00"));
        session(db, solo, "2026-09-29 23:30", Some("2026-09-30 00:30"));
        session(db, solo, "2026-09-30 13:00", None);
        ([a, b, c], [zed, amp, quiet])
    }

    /// Task 171 R4 (characterisation): reading only the tasks with a session in range gives the
    /// same report as reading every task, for a day, an interval and all time.
    #[test]
    fn the_report_is_the_same_as_when_every_task_was_read() {
        let db = fixtures::db();
        let (projects, _) = report_world(&db);
        let now = dt("2026-09-30 15:00");
        for range in [
            DateRange::day(fixtures::day("2026-09-28")),
            DateRange::day(fixtures::day("2026-09-30")),
            DateRange {
                from: Some(fixtures::day("2026-09-28")),
                to: fixtures::day("2026-09-29"),
            },
            DateRange {
                from: None,
                to: fixtures::day("2026-09-30"),
            },
        ] {
            let now_read = project_reports(&db, &projects, range, now).expect("report");
            let before = read_every_task(&db, &projects, range, now);
            assert_eq!(format!("{now_read:?}"), format!("{before:?}"), "{range:?}");
        }
    }

    /// Task 171 R4: one query hands the tasks of the projects with a session starting in the
    /// range, each once however many sessions it has, by project then name, description read.
    #[test]
    fn the_tasks_with_a_session_in_range_come_once_each() {
        let db = fixtures::db();
        let (projects, [zed, amp, _quiet]) = report_world(&db);
        let ids: Vec<i64> = projects.iter().map(Project::id).collect();
        let names = |from: Option<&str>, to: &str| -> Vec<String> {
            db.tasks_with_sessions_in_range(&ids, from.map(fixtures::day), fixtures::day(to))
                .expect("tasks")
                .into_iter()
                .map(|t| t.name)
                .collect()
        };
        assert_eq!(
            names(Some("2026-09-28"), "2026-09-29"),
            ["amp", "zed", "solo"]
        );
        assert_eq!(names(Some("2026-09-27"), "2026-09-27"), ["edge"]);
        assert_eq!(names(Some("2026-09-30"), "2026-09-30"), ["solo"]);
        assert!(names(Some("2026-10-01"), "2026-10-09").is_empty());
        assert_eq!(
            names(None, "2026-09-30"),
            ["amp", "zed", "old", "edge", "solo"]
        );
        // only the projects asked for
        let alpha = db
            .tasks_with_sessions_in_range(&ids[..1], None, fixtures::day("2026-09-30"))
            .expect("tasks");
        let mut got: Vec<i64> = alpha.iter().map(Task::id).collect();
        got.sort();
        let mut want = vec![zed, amp];
        want.sort();
        assert_eq!(got, want);
        let amp_row = alpha.iter().find(|t| t.id() == amp).expect("amp");
        assert_eq!(amp_row.description, "the amp, done");
        assert_eq!(amp_row.status, TaskStatus::Done);
    }
}
