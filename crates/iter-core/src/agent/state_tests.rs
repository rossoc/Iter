//! R2-R4 of task 340: the states of many tasks at once, from what is already known about each:
//! an open time session, a `sessions` row with no end (Live: its time is being recorded), the
//! task's runs (Running), and the `awaiting` marker in its folder while its tmux session exists
//! (Awaiting, also while the user is detached).
//!
//! The API these tests assume: `agent::state::task_states(&Db, &dyn Multiplexer, &[Task]) ->
//! Result<HashMap<i64, TaskState>>`, a state for every task given. tmux is the `TmuxClient` over
//! a `FakeRunner`, never a server. Fails today: there is no `agent::state` and no `TaskState`.

use crate::agent::run::{Harness, RunRecord, Status};
use crate::agent::state::task_states;
use crate::agent::taskdir::{self, TaskDir};
use crate::db::{Db, Table};
use crate::fixtures;
use crate::models::{Project, SessionConfig, Task, TaskState, TaskStatus};
use crate::process::fake::FakeRunner;
use crate::tmux::TmuxClient;
use std::collections::HashMap;

/// A run record: `subagent` has no process and runs until closed; otherwise it is this test
/// process, so its pid is alive.
fn run(n: u32, status: Status, subagent: bool) -> RunRecord {
    RunRecord {
        n,
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
        instruction: "develop".into(),
        wants_worktree: false,
        status,
        started: "2026-11-29 10:00:00".into(),
        ended: None,
        exit_code: None,
        branch: None,
        worktree: None,
        pid: (!subagent).then(std::process::id),
        subagent,
        permissions: None,
    }
}

struct World {
    db: Db,
    project: Project,
}

impl World {
    fn new(tag: &str) -> World {
        let w = fixtures::world(tag);
        let project = w.db.get(w.project_id).expect("reads").expect("the project");
        World { db: w.db, project }
    }

    /// A task named `name` stored as `status`.
    fn task(&self, name: &str, status: TaskStatus) -> Task {
        let id = self
            .db
            .insert(&Task {
                status,
                ..fixtures::task(self.project.id(), name)
            })
            .expect("task inserts");
        self.db.get(id).expect("reads").expect("the task")
    }

    fn dir(&self, task: &Task) -> TaskDir {
        let dir = taskdir::of(&self.db, &self.project, task).expect("the task folder");
        dir.ensure().expect("the folder is made");
        dir
    }

    /// The task's session row, naming the tmux session `session`.
    fn session(&self, task: &Task, session: &str) {
        self.db
            .insert(&SessionConfig {
                id: None,
                task_id: task.id(),
                tmux_session_name: Some(session.into()),
                github_branch: None,
                worktree_path: None,
            })
            .expect("session config inserts");
    }

    /// A time session of the task: open (`end` NULL) when `open`, else closed.
    fn clock(&self, task: &Task, open: bool) {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 11, 29)
            .and_then(|d| d.and_hms_opt(9, 0, 0))
            .expect("a time");
        let end = (!open).then(|| start + chrono::Duration::hours(1));
        fixtures::add_session(&self.db, task.id(), start, end);
    }

    /// The `awaiting` marker the claude hook leaves in the task's folder.
    fn awaiting(&self, task: &Task) {
        std::fs::write(self.dir(task).root().join("awaiting"), "").expect("the marker");
    }

    fn running(&self, task: &Task, subagent: bool) {
        self.dir(task)
            .write_run(&run(1, Status::Running, subagent))
            .expect("the run");
    }
}

/// tmux answering `list-sessions` with `sessions`.
fn tmux_with(sessions: &[&str]) -> FakeRunner {
    let runner = FakeRunner::default();
    runner.reply("tmux list-sessions", &sessions.join("\n"));
    runner
}

fn states(w: &World, runner: &FakeRunner, tasks: &[Task]) -> HashMap<i64, TaskState> {
    task_states(&w.db, &TmuxClient::new(runner, false), tasks).expect("the states load")
}

/// R2: a task whose time is being recorded (an open `sessions` row) is Live; one whose tmux
/// session exists but nobody is attached (no open time session), one whose time sessions are
/// all closed, and one with nothing keep their stored status.
#[test]
fn a_task_whose_time_is_being_recorded_is_live() {
    let w = World::new("state340-live");
    let live = w.task("live", TaskStatus::Wip);
    let detached = w.task("detached", TaskStatus::Wip);
    let closed = w.task("closed", TaskStatus::Wip);
    let none = w.task("none", TaskStatus::Queue);
    w.clock(&live, true);
    w.session(&detached, "app/3 detached");
    w.clock(&closed, false);
    let runner = tmux_with(&["app/3 detached", "someone else"]);
    let tasks = [live.clone(), detached.clone(), closed.clone(), none.clone()];
    let got = states(&w, &runner, &tasks);
    assert_eq!(got.get(&live.id()), Some(&TaskState::Live));
    assert_eq!(
        got.get(&detached.id()),
        Some(&TaskState::Wip),
        "nobody there"
    );
    assert_eq!(got.get(&closed.id()), Some(&TaskState::Wip));
    assert_eq!(got.get(&none.id()), Some(&TaskState::Queue));
}

/// R2: a list asks tmux once, through `list-sessions`, not once per task (`has-session`), and
/// reads the open time sessions of all its tasks in one query.
#[test]
fn many_tasks_cost_one_list_of_sessions() {
    let w = World::new("state340-once");
    let tasks: Vec<Task> = (0..5)
        .map(|i| {
            let t = w.task(&format!("t{i}"), TaskStatus::Wip);
            w.session(&t, &format!("app/{} t{i}", t.id()));
            w.clock(&t, i % 2 == 0);
            t
        })
        .collect();
    let runner = tmux_with(&[]);
    let got = states(&w, &runner, &tasks);
    assert_eq!(got.len(), tasks.len(), "a state for every task: {got:?}");
    let live = got.values().filter(|s| **s == TaskState::Live).count();
    assert_eq!(live, 3, "{got:?}");
    let calls = runner.calls();
    let lists = calls
        .iter()
        .filter(|c| c.starts_with("tmux list-sessions"))
        .count();
    assert_eq!(lists, 1, "{calls:?}");
    assert!(
        !calls.iter().any(|c| c.contains("has-session")),
        "{calls:?}"
    );
}

/// R3: a task with a run that is running is Running: a headless run whose process lives, and
/// an open subagent run (no process, running until closed). A finished run does not count.
#[test]
fn a_task_with_a_working_run_is_running() {
    let w = World::new("state340-running");
    let headless = w.task("headless", TaskStatus::Queue);
    let subagent = w.task("subagent", TaskStatus::Wip);
    let finished = w.task("finished", TaskStatus::Queue);
    let idle = w.task("idle", TaskStatus::Wip);
    w.running(&headless, false);
    w.running(&subagent, true);
    let mut done = run(1, Status::Done, false);
    done.exit_code = Some(0);
    w.dir(&finished).write_run(&done).expect("the run");
    let runner = tmux_with(&[]);
    let got = states(
        &w,
        &runner,
        &[
            headless.clone(),
            subagent.clone(),
            finished.clone(),
            idle.clone(),
        ],
    );
    assert_eq!(got.get(&headless.id()), Some(&TaskState::Running));
    assert_eq!(got.get(&subagent.id()), Some(&TaskState::Running));
    assert_eq!(got.get(&finished.id()), Some(&TaskState::Queue));
    assert_eq!(got.get(&idle.id()), Some(&TaskState::Wip));
}

/// R1, R4: the `awaiting` marker in the task's folder makes a task whose tmux session exists
/// Awaiting, ahead of a working run, whether or not the user is attached (its time recorded);
/// a marker with no tmux session is stale and changes nothing; a done task is done whatever is
/// still open.
#[test]
fn the_marker_counts_only_while_the_tmux_session_exists() {
    let w = World::new("state340-awaiting");
    let waits = w.task("waits", TaskStatus::Wip);
    let waits_attached = w.task("waits attached", TaskStatus::Wip);
    let waits_running = w.task("waits running", TaskStatus::Wip);
    let stale = w.task("stale", TaskStatus::Wip);
    let stale_running = w.task("stale running", TaskStatus::Queue);
    let done = w.task("done", TaskStatus::Done);
    for (t, session) in [
        (&waits, "app/s waits"),
        (&waits_attached, "app/s waits attached"),
        (&waits_running, "app/s waits running"),
        (&stale, "app/s stale"),
        (&done, "app/s done"),
    ] {
        w.session(t, session);
        w.awaiting(t);
    }
    w.awaiting(&stale_running);
    w.clock(&waits_attached, true);
    w.clock(&stale, true);
    w.running(&waits_running, true);
    w.running(&stale_running, true);
    w.running(&done, true);
    let runner = tmux_with(&[
        "app/s waits",
        "app/s waits attached",
        "app/s waits running",
        "app/s done",
    ]);
    let got = states(
        &w,
        &runner,
        &[
            waits.clone(),
            waits_attached.clone(),
            waits_running.clone(),
            stale.clone(),
            stale_running.clone(),
            done.clone(),
        ],
    );
    assert_eq!(got.get(&waits.id()), Some(&TaskState::Awaiting), "detached");
    assert_eq!(got.get(&waits_attached.id()), Some(&TaskState::Awaiting));
    assert_eq!(got.get(&waits_running.id()), Some(&TaskState::Awaiting));
    assert_eq!(
        got.get(&stale.id()),
        Some(&TaskState::Live),
        "no tmux session"
    );
    assert_eq!(got.get(&stale_running.id()), Some(&TaskState::Running));
    assert_eq!(got.get(&done.id()), Some(&TaskState::Done));
}

/// No tmux at all (`list-sessions` fails: no server) is nothing awaiting, not an error; the
/// time being recorded still makes it Live.
#[test]
fn no_tmux_server_means_nothing_is_awaiting() {
    let w = World::new("state340-noserver");
    let t = w.task("t", TaskStatus::Wip);
    let clocked = w.task("clocked", TaskStatus::Queue);
    w.session(&t, "app/1 t");
    w.awaiting(&t);
    w.clock(&clocked, true);
    let runner = FakeRunner::default();
    runner.fail("tmux");
    let got = states(&w, &runner, &[t.clone(), clocked.clone()]);
    assert_eq!(got.get(&t.id()), Some(&TaskState::Wip));
    assert_eq!(got.get(&clocked.id()), Some(&TaskState::Live));
}
