//! The observer (task 346, R11): a snapshot of what a scope holds, and the changes between two.
//! Over `FakeRunner`, so tmux is never asked for real, and over scratch notes folders, so the
//! config folder is never read.
//!
//! API these tests expect of `iter_core::observe`:
//!
//! - `enum Scope { All, Org(String), Board(String), Project(String), Task(String) }`, the names
//!   being the organization's, the board's and the project's name, and a task as `TaskRef` reads
//!   it (`#12`, `app/Fix it`);
//! - `struct Snap { pub state: TaskState, pub runs: BTreeMap<u32, String>, pub plan:
//!   Option<Progress> }` (`Clone`, `Debug`, `PartialEq`): a task's computed state, the shown
//!   status of each run by its number, and its plan's progress (none: no plan);
//! - `snapshot(&Db, &dyn Multiplexer, &Scope) -> Result<BTreeMap<i64, Snap>>`, by task id; an
//!   unknown organization, board, project or task is an error;
//! - `refresh(&Db, &dyn Multiplexer, &Scope, &mut BTreeMap<i64, Snap>, task_id) -> Result<()>`:
//!   reads that one task again (a task that is gone, or not in the scope, is not in the map);
//! - `diff(&BTreeMap<i64, Snap>, &BTreeMap<i64, Snap>) -> Vec<Change>`, ordered by task id, then
//!   runs by number: `Change::State { task, from: Option<TaskState>, to: Option<TaskState> }`
//!   (none: the task was not there, or is gone), `Change::Run { task, run: u32, from:
//!   Option<String>, to: Option<String> }` and `Change::Plan { task, from: Option<Progress>, to:
//!   Option<Progress> }`; `Debug`, `Clone` and `PartialEq`.

use iter_core::agent::plan::{Progress, State};
use iter_core::agent::run::{Harness, RunRecord, Status};
use iter_core::agent::solve::{self, Spec};
use iter_core::agent::taskdir::{self, Asked, AskedKind};
use iter_core::app::App;
use iter_core::db::Db;
use iter_core::fixtures;
use iter_core::models::{
    Organization, Project, SessionConfig, Settings, Table, Task, TaskState, TaskStatus,
};
use iter_core::observe::{Change, Scope, Snap, diff, refresh, snapshot};
use iter_core::process::fake::FakeRunner;
use iter_core::tmux::TmuxClient;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Organization `acme` with projects `app` (on board `b1`) and `web`, and `solo`, on no
/// organization and no board. Each project has two tasks, one of them done in `web`.
struct Land {
    db: Db,
    root: PathBuf,
    /// `app`, `web`, `solo`: the ids of their tasks, in the order made.
    app: Vec<i64>,
    web: Vec<i64>,
    solo: Vec<i64>,
}

fn land(tag: &str) -> Land {
    iter_core::config::load_defaults();
    let root = fixtures::scratch(&format!("observe-{tag}"));
    let db = fixtures::db();
    let org = db
        .insert(&Organization {
            name: "acme".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("organization inserts");
    let board = db.insert(&fixtures::board("b1")).expect("board inserts");
    let make = |name: &str, organization_id: Option<i64>, board_id: Option<i64>| {
        let notes = root.join(name);
        fixtures::install_instructions(&notes);
        let project_id = db
            .insert(&Project {
                organization_id,
                board_id,
                tmux: false,
                auto_branch: false,
                notes_path: notes.display().to_string(),
                ..fixtures::project(name)
            })
            .expect("project inserts");
        let first = fixtures::add_task(&db, project_id, "first");
        let second = db
            .insert(&Task {
                status: if name == "web" {
                    TaskStatus::Done
                } else {
                    TaskStatus::Queue
                },
                ..fixtures::task(project_id, "second")
            })
            .expect("task inserts");
        vec![first, second]
    };
    let app = make("app", Some(org), Some(board));
    let web = make("web", Some(org), None);
    let solo = make("solo", None, None);
    Land {
        db,
        root,
        app,
        web,
        solo,
    }
}

fn ids(snap: &BTreeMap<i64, Snap>) -> Vec<i64> {
    snap.keys().copied().collect()
}

fn all(parts: &[&Vec<i64>]) -> Vec<i64> {
    let mut all: Vec<i64> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    all.sort();
    all
}

fn spec() -> Spec {
    Spec {
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
    }
}

fn set_status(db: &Db, id: i64, status: TaskStatus) {
    let mut task: Task = db.get(id).unwrap().unwrap();
    task.status = status;
    db.update(id, &task).expect("the task updates");
}

/// The scope filter, for each kind of scope.
#[test]
fn a_scope_holds_exactly_its_tasks() {
    let land = land("scopes");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    let of = |scope: Scope| ids(&snapshot(&land.db, &mux, &scope).expect("a snapshot"));
    assert_eq!(
        of(Scope::All),
        all(&[&land.app, &land.web, &land.solo]),
        "everything, done tasks too"
    );
    assert_eq!(of(Scope::Org("acme".into())), all(&[&land.app, &land.web]));
    assert_eq!(of(Scope::Board("b1".into())), all(&[&land.app]));
    assert_eq!(of(Scope::Project("web".into())), all(&[&land.web]));
    assert_eq!(of(Scope::Project("solo".into())), all(&[&land.solo]));
    assert_eq!(
        of(Scope::Task(format!("#{}", land.app[1]))),
        vec![land.app[1]]
    );
    assert_eq!(of(Scope::Task("app/first".into())), vec![land.app[0]]);
}

#[test]
fn a_scope_that_names_nothing_is_an_error() {
    let land = land("unknown");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    for scope in [
        Scope::Org("nobody".into()),
        Scope::Board("nothing".into()),
        Scope::Project("nowhere".into()),
        Scope::Task("#99999".into()),
        Scope::Task("app/no such".into()),
    ] {
        assert!(
            snapshot(&land.db, &mux, &scope).is_err(),
            "{scope:?} is no scope"
        );
    }
}

/// What a snapshot holds per task: the computed state, the runs' statuses, the plan's progress.
#[test]
fn a_snapshot_holds_state_runs_and_plan_progress() {
    let land = land("holds");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    let task = land.app[0];
    let (project, row): (Project, Task) = land.db.task_with_project(task).unwrap().unwrap();
    let dir = taskdir::of(&land.db, &project, &row).unwrap();
    dir.write_run(&queued_run(1)).unwrap();
    taskdir::save_plan(
        &dir,
        "## Goal\ng\n\n## Checklist\n- [ ] a\n- [ ] b\n- [ ] c\n",
    )
    .unwrap();
    taskdir::mark_step(&dir, "s1", State::Done).unwrap();

    let snap = snapshot(&land.db, &mux, &Scope::Task(format!("#{task}"))).unwrap();
    let held = &snap[&task];
    assert_eq!(held.state, TaskState::Queue, "a queued run is no work yet");
    assert_eq!(held.runs, BTreeMap::from([(1, "queued".to_string())]));
    let plan = held.plan.expect("a plan with 3 steps");
    assert_eq!((plan.done, plan.doing, plan.total), (1, 0, 3));

    let other = snapshot(&land.db, &mux, &Scope::Task(format!("#{}", land.app[1]))).unwrap();
    assert_eq!(other[&land.app[1]].runs, BTreeMap::new());
    assert_eq!(other[&land.app[1]].plan, None, "no plan, none");
}

/// A state the tmux part decides: awaiting counts only while the task's tmux session exists.
#[test]
fn the_state_follows_the_multiplexer() {
    let land = land("awaiting");
    let task = land.app[0];
    land.db
        .insert(&SessionConfig {
            id: None,
            task_id: task,
            tmux_session_name: Some("iter-first".into()),
            github_branch: None,
            worktree_path: None,
        })
        .unwrap();
    let (project, row) = land.db.task_with_project(task).unwrap().unwrap();
    let dir = taskdir::of(&land.db, &project, &row).unwrap();
    dir.set_awaiting(Some(&Asked {
        kind: AskedKind::Question,
        text: "Which?".into(),
    }))
    .unwrap();
    let scope = Scope::Task(format!("#{task}"));

    let without = FakeRunner::default();
    let gone = snapshot(&land.db, &TmuxClient::new(&without, false), &scope).unwrap();
    assert_eq!(gone[&task].state, TaskState::Queue, "no tmux session");

    let with = FakeRunner::default();
    with.reply("tmux list-sessions", "iter-first\n");
    let waiting = snapshot(&land.db, &TmuxClient::new(&with, false), &scope).unwrap();
    assert_eq!(waiting[&task].state, TaskState::Awaiting);
    assert_eq!(
        diff(&gone, &waiting),
        [Change::State {
            task,
            from: Some(TaskState::Queue),
            to: Some(TaskState::Awaiting)
        }]
    );
}

#[test]
fn two_equal_snapshots_differ_in_nothing() {
    let land = land("equal");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    let a = snapshot(&land.db, &mux, &Scope::All).unwrap();
    let b = snapshot(&land.db, &mux, &Scope::All).unwrap();
    assert_eq!(a, b);
    assert_eq!(diff(&a, &b), []);
}

/// R11: one task status and one run status changed, those two changes and no other.
#[test]
fn one_task_status_and_one_run_status_give_exactly_those_two_changes() {
    let land = land("two");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    // a queued run on the second task of `app`
    let (project, row) = land.db.task_with_project(land.app[1]).unwrap().unwrap();
    let dir = taskdir::of(&land.db, &project, &row).unwrap();
    dir.write_run(&queued_run(1)).unwrap();

    let before = snapshot(&land.db, &mux, &Scope::All).unwrap();
    set_status(&land.db, land.solo[0], TaskStatus::Wip);
    let mut cancelled = queued_run(1);
    cancelled.status = Status::Cancelled;
    cancelled.ended = Some("2026-11-29 11:00:00".into());
    dir.write_run(&cancelled).unwrap();
    let after = snapshot(&land.db, &mux, &Scope::All).unwrap();

    assert_eq!(
        diff(&before, &after),
        ordered(vec![
            (
                land.solo[0],
                Change::State {
                    task: land.solo[0],
                    from: Some(TaskState::Queue),
                    to: Some(TaskState::Wip)
                }
            ),
            (
                land.app[1],
                Change::Run {
                    task: land.app[1],
                    run: 1,
                    from: Some("queued".into()),
                    to: Some("cancelled".into())
                }
            ),
        ]),
        "the task's status and the run's status, nothing else"
    );
}

fn queued_run(n: u32) -> RunRecord {
    RunRecord {
        n,
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
        instruction: "plan".into(),
        wants_worktree: false,
        status: Status::Queued,
        started: "2026-11-29 10:00:00".into(),
        ended: None,
        exit_code: None,
        branch: None,
        worktree: None,
        pid: None,
        subagent: false,
        permissions: None,
    }
}

/// The changes in the order `diff` gives them: by task id.
fn ordered(mut changes: Vec<(i64, Change)>) -> Vec<Change> {
    changes.sort_by_key(|(id, _)| *id);
    changes.into_iter().map(|(_, c)| c).collect()
}

/// A task made, a task removed.
#[test]
fn a_task_that_appears_or_goes_is_a_change() {
    let land = land("appear");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    let scope = Scope::Project("solo".into());
    let before = snapshot(&land.db, &mux, &scope).unwrap();
    let (project, _) = land.db.task_with_project(land.solo[0]).unwrap().unwrap();
    let made = fixtures::add_task(&land.db, project.id(), "third");
    land.db.delete::<Task>(land.solo[1]).unwrap();
    let after = snapshot(&land.db, &mux, &scope).unwrap();
    assert_eq!(
        diff(&before, &after),
        ordered(vec![
            (
                land.solo[1],
                Change::State {
                    task: land.solo[1],
                    from: Some(TaskState::Queue),
                    to: None
                }
            ),
            (
                made,
                Change::State {
                    task: made,
                    from: None,
                    to: Some(TaskState::Queue)
                }
            ),
        ])
    );
}

#[test]
fn a_plan_that_moves_is_a_change() {
    let land = land("plan");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    let task = land.app[0];
    let scope = Scope::Task(format!("#{task}"));
    let (project, row) = land.db.task_with_project(task).unwrap().unwrap();
    let dir = taskdir::of(&land.db, &project, &row).unwrap();
    taskdir::save_plan(&dir, "## Goal\ng\n\n## Checklist\n- [ ] a\n- [ ] b\n").unwrap();
    let before = snapshot(&land.db, &mux, &scope).unwrap();
    taskdir::mark_step(&dir, "s1", State::Done).unwrap();
    let after = snapshot(&land.db, &mux, &scope).unwrap();
    let progress = |done| Progress {
        done,
        doing: 0,
        total: 2,
        verify_done: 0,
        verify_total: 0,
    };
    assert_eq!(
        diff(&before, &after),
        [Change::Plan {
            task,
            from: Some(progress(0)),
            to: Some(progress(1))
        }]
    );
}

/// `refresh` is what an event does: read one task again. The result is what a whole new
/// snapshot would hold, and a task of another scope does not come in.
#[test]
fn refreshing_one_task_gives_what_a_new_snapshot_gives() {
    let land = land("refresh");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    let scope = Scope::Project("app".into());
    let before = snapshot(&land.db, &mux, &scope).unwrap();
    let mut held = before.clone();

    set_status(&land.db, land.app[0], TaskStatus::Wip);
    set_status(&land.db, land.web[0], TaskStatus::Wip);
    refresh(&land.db, &mux, &scope, &mut held, land.app[0]).unwrap();
    refresh(&land.db, &mux, &scope, &mut held, land.web[0]).unwrap();

    assert_eq!(held, snapshot(&land.db, &mux, &scope).unwrap());
    assert!(!held.contains_key(&land.web[0]), "another project's task");
    assert_eq!(
        diff(&before, &held),
        [Change::State {
            task: land.app[0],
            from: Some(TaskState::Queue),
            to: Some(TaskState::Wip)
        }]
    );

    land.db.delete::<Task>(land.app[1]).unwrap();
    refresh(&land.db, &mux, &scope, &mut held, land.app[1]).unwrap();
    assert!(!held.contains_key(&land.app[1]), "a deleted task goes");
    assert_eq!(held, snapshot(&land.db, &mux, &scope).unwrap());
}

/// The run list is read through the core's own call, so a run queued by `create` shows.
#[test]
fn a_run_queued_by_the_core_shows_in_the_next_snapshot() {
    let land = land("create");
    let runner = FakeRunner::default();
    let mux = TmuxClient::new(&runner, false);
    let file = land.root.join("iter.db");
    let file_db = Db::open(&file).unwrap();
    // the same land in a file, for `solve::create`, which takes an `App`
    let project_id = file_db
        .insert(&Project {
            tmux: false,
            auto_branch: false,
            notes_path: land.root.join("created").display().to_string(),
            ..fixtures::project("created")
        })
        .unwrap();
    fixtures::install_instructions(&land.root.join("created"));
    let task = fixtures::add_task(&file_db, project_id, "first");
    let app = App::with_db(file_db);
    let scope = Scope::Task(format!("#{task}"));
    let before = snapshot(&app.db, &mux, &scope).unwrap();
    let n = solve::create(&app, "created/first", "plan", &spec(), "", None).unwrap();
    let after = snapshot(&app.db, &mux, &scope).unwrap();
    assert_eq!(
        diff(&before, &after),
        [Change::Run {
            task,
            run: n,
            from: None,
            to: Some("queued".into())
        }]
    );
}
