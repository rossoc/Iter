//! Lookups shared by several pages' `load` functions.

use crate::prelude::*;
use iter_core::{
    agent::state::task_states,
    db::{Db, Table},
    models::{Board, Card, Organization, Project, ProjectGroup, Task, TaskState},
    tmux::TmuxClient,
};
use std::collections::HashMap;

pub fn org_in<'a>(orgs: &'a [Organization], project: &Project) -> Option<&'a Organization> {
    let id = project.organization_id?;
    orgs.iter().find(|o| o.id() == id)
}

pub struct Grouped<G> {
    pub groups: Vec<(G, Vec<Project>)>,
    pub loose: Vec<Project>,
}

pub fn grouped<G: Table + ProjectGroup>(db: &Db) -> iter_core::error::Result<Grouped<G>> {
    let mut members: HashMap<Option<i64>, Vec<Project>> = HashMap::new();
    for project in db.list::<Project>()? {
        members
            .entry(G::group_of(&project))
            .or_default()
            .push(project);
    }
    let groups = db
        .list::<G>()?
        .into_iter()
        .map(|group| {
            let mine = members.remove(&Some(group.id())).unwrap_or_default();
            (group, mine)
        })
        .collect();
    Ok(Grouped {
        groups,
        loose: members.remove(&None).unwrap_or_default(),
    })
}

pub fn board_of(db: &Db, id: i64) -> topcoat::Result<Board> {
    Ok(db.get::<Board>(id)?.ok_or_not_found()?)
}

/// Unfinished cards, urgent first, then by label; finished tasks are left out in the SQL.
pub fn unfinished(db: &Db, board_id: i64) -> iter_core::error::Result<Vec<Card>> {
    let mut cards = db.cards_unfinished(board_id)?;
    cards.sort_by(|a, b| (b.priority.urgent, &a.label).cmp(&(a.priority.urgent, &b.label)));
    Ok(cards)
}

/// What each of `tasks` is doing now (task 340): one `list-sessions` asked of tmux per page,
/// whatever the number of tasks.
pub fn states_of<'a>(
    db: &Db,
    tasks: impl IntoIterator<Item = &'a Task>,
) -> iter_core::error::Result<HashMap<i64, TaskState>> {
    let tasks: Vec<Task> = tasks.into_iter().cloned().collect();
    task_states(db, &TmuxClient::system(), &tasks)
}

/// Rows only when `wanted`; on other tabs just a `COUNT` for the badge.
pub fn tasks_or_count<T>(
    wanted: bool,
    rows: impl FnOnce() -> iter_core::error::Result<Vec<T>>,
    count: impl FnOnce() -> iter_core::error::Result<usize>,
) -> iter_core::error::Result<(Vec<T>, usize)> {
    if wanted {
        let rows = rows()?;
        let n = rows.len();
        Ok((rows, n))
    } else {
        Ok((Vec::new(), count()?))
    }
}

pub struct Parents {
    pub project: Project,
    pub org: Option<Organization>,
}

pub fn project_of(db: &Db, id: i64) -> topcoat::Result<Project> {
    Ok(db.get::<Project>(id)?.ok_or_not_found()?)
}

pub fn task_with_project(db: &Db, id: i64) -> topcoat::Result<(Task, Project)> {
    let (project, task) = db.task_with_project(id)?.ok_or_not_found()?;
    Ok((task, project))
}

pub fn parents_of(db: &Db, id: i64) -> topcoat::Result<Parents> {
    let project = project_of(db, id)?;
    let org = db.org_of(&project)?;
    Ok(Parents { project, org })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::fixtures;

    #[test]
    fn parents_are_the_project_and_its_organization_only_when_it_has_one() {
        let db = fixtures::db();
        let org = Organization {
            name: "acme".into(),
            ..Organization::default()
        };
        let org_id = db.insert(&org).expect("org");
        let mut p = fixtures::project("in");
        p.organization_id = Some(org_id);
        let inside = db.insert(&p).expect("project");
        let outside = fixtures::add_project(&db, "out");
        let with = parents_of(&db, inside).expect("found");
        assert_eq!(with.org.map(|o| o.name), Some("acme".to_string()));
        let without = parents_of(&db, outside).expect("found");
        assert!(without.org.is_none());
        assert!(parents_of(&db, 999).is_err());
    }

    #[test]
    fn projects_are_grouped_under_their_own_group_and_the_rest_are_loose() {
        let db = fixtures::db();
        let work = db.insert(&fixtures::board("work")).expect("board");
        db.insert(&fixtures::board("home")).expect("board");
        for (name, board) in [("a", Some(work)), ("b", None)] {
            let mut p = fixtures::project(name);
            p.board_id = board;
            db.insert(&p).expect("project");
        }
        let boards = grouped::<Board>(&db).expect("load");
        let counts: Vec<(&str, usize)> = boards
            .groups
            .iter()
            .map(|(b, ps)| (b.name.as_str(), ps.len()))
            .collect();
        assert!(counts.contains(&("work", 1)) && counts.contains(&("home", 0)));
        assert_eq!(boards.loose.len(), 1);
        // every project is in no organization
        let orgs = grouped::<Organization>(&db).expect("load");
        assert!(orgs.groups.is_empty() && orgs.loose.len() == 2);
    }

    #[test]
    fn unfinished_cards_come_urgent_first_then_by_label() {
        use iter_core::models::{Priority, Task, TaskStatus};
        let db = fixtures::db();
        let board = db.insert(&fixtures::board("b")).expect("board");
        let mut p = fixtures::project("p");
        p.board_id = Some(board);
        let project = db.insert(&p).expect("project");
        let mut ids = Vec::new();
        for (name, status) in [
            ("b", TaskStatus::Queue),
            ("a", TaskStatus::Queue),
            ("z", TaskStatus::Queue),
            ("gone", TaskStatus::Done),
        ] {
            let mut task = Task::template(project, String::new(), status);
            task.name = name.into();
            ids.push(db.insert(&task).expect("task"));
        }
        db.set_priority(
            ids[2],
            Priority {
                urgent: true,
                important: false,
            },
        )
        .expect("flag");
        let labels: Vec<String> = unfinished(&db, board)
            .expect("cards")
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(labels, ["p/z #3", "p/a #2", "p/b #1"]);
    }

    /// Task 171 R9 (characterisation): sorting the cards once, with one composite key, keeps the
    /// order of every bucket of the day and matrix splits; ties (same flags, status, start) and
    /// names of two projects included.
    #[test]
    fn every_bucket_keeps_its_order() {
        use iter_core::front::{day, matrix};
        use iter_core::models::{Priority, Task, TaskStatus};
        let db = fixtures::db();
        let board = db.insert(&fixtures::board("b")).expect("board");
        let mut ids = Vec::new();
        for name in ["zed", "app"] {
            let mut p = fixtures::project(name);
            p.board_id = Some(board);
            ids.push(db.insert(&p).expect("project"));
        }
        let (zed, app) = (ids[0], ids[1]);
        let at = |s: &str| Some(fixtures::dt(s));
        let w = TaskStatus::Wip;
        let q = TaskStatus::Queue;
        // (project, name, status, placed, start, urgent, important)
        let rows = [
            (zed, "k", q, false, None, false, false),
            (app, "k", w, false, None, false, false),
            (app, "b", q, false, None, true, false),
            (zed, "a", w, false, None, true, true),
            (app, "m", q, false, None, false, true),
            (app, "c", w, false, None, false, true),
            (zed, "n", q, false, None, true, true),
            (app, "h1", q, false, at("2026-09-29 09:30"), false, false),
            (zed, "h2", w, false, at("2026-09-29 09:00"), true, false),
            (app, "h3", q, false, at("2026-09-29 09:30"), true, true),
            (zed, "o1", q, false, at("2026-09-20 09:00"), false, false),
            (app, "o2", w, false, at("2026-09-25 09:00"), false, true),
            (zed, "o3", q, false, at("2026-09-21 09:00"), true, false),
            (app, "o4", q, false, at("2026-09-21 09:00"), false, false),
            (zed, "p1", q, true, None, true, true),
            (app, "p2", w, true, None, true, true),
            (app, "p3", q, true, None, false, true),
            (zed, "p4", q, true, None, false, false),
            (app, "p5", w, true, at("2026-09-29 10:00"), false, false),
            (zed, "later", w, false, at("2026-10-09 09:00"), true, false),
        ];
        for (project, name, status, placed, start, urgent, important) in rows {
            let task = Task {
                status,
                matrix_placed: placed,
                start_time: start,
                ..fixtures::task(project, name)
            };
            let id = db.insert(&task).expect("task");
            db.set_priority(id, Priority { urgent, important })
                .expect("flags");
        }
        let names = |cards: &[Card]| -> Vec<String> {
            cards
                .iter()
                .map(|c| c.label.split(" #").next().unwrap_or("").to_string())
                .collect()
        };
        let today = fixtures::day("2026-09-29");
        let d = day::split(unfinished(&db, board).expect("cards"), today, today);
        assert_eq!(
            names(&d.important),
            [
                "app/p2", "zed/a", "zed/n", "zed/p1", "app/c", "app/m", "app/p3"
            ]
        );
        assert_eq!(names(&d.other), ["app/b"]);
        assert_eq!(names(&d.backlog), ["app/k", "zed/k", "zed/p4"]);
        assert_eq!(names(&d.hours[9]), ["zed/h2", "app/h3", "app/h1"]);
        assert_eq!(names(&d.hours[10]), ["app/p5"]);
        assert_eq!(names(&d.overdue), ["zed/o3", "app/o2", "zed/o1", "app/o4"]);
        assert_eq!(d.later, 1);
        let m = matrix::split(unfinished(&db, board).expect("cards"));
        // in progress first, then the board's order (urgent first, then by label)
        assert_eq!(
            names(&m.waiting),
            [
                "zed/a",
                "zed/h2",
                "zed/later",
                "app/c",
                "app/k",
                "app/o2",
                "app/b",
                "app/h3",
                "zed/n",
                "zed/o3",
                "app/h1",
                "app/m",
                "app/o4",
                "zed/k",
                "zed/o1"
            ]
        );
        assert_eq!(names(&m.placed[0]), ["app/p2", "zed/p1"]);
        assert_eq!(names(&m.placed[1]), ["app/p3"]);
        assert!(m.placed[2].is_empty());
        assert_eq!(names(&m.placed[3]), ["app/p5", "zed/p4"]);
    }

    #[test]
    fn a_missing_board_is_an_error() {
        let db = fixtures::db();
        assert!(board_of(&db, 1).is_err());
    }
}
