//! Task 351, R8: `iter_core::agent::state::awaiting_count(&Db, &dyn Multiplexer) -> usize`, the
//! number of agents waiting for an answer that the AI button's badge shows: the unfinished tasks
//! in `TaskState::Awaiting` (the `awaiting` marker in the task's folder while its tmux session
//! exists), found as `task_states` finds them. tmux is the `TmuxClient` over a `FakeRunner`, never
//! a server.
//!
//! An integration test, so it fails to compile alone (there is no `awaiting_count` yet) and leaves
//! the crate's own unit tests running.

use iter_core::agent::state::awaiting_count;
use iter_core::agent::taskdir;
use iter_core::db::{Db, Table};
use iter_core::fixtures;
use iter_core::models::{Project, SessionConfig, Task, TaskStatus};
use iter_core::process::fake::FakeRunner;
use iter_core::tmux::TmuxClient;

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

    /// The `awaiting` marker the claude hook leaves in the task's folder.
    fn awaiting(&self, task: &Task) {
        let dir = taskdir::of(&self.db, &self.project, task).expect("the task folder");
        dir.ensure().expect("the folder is made");
        std::fs::write(dir.root().join("awaiting"), "").expect("the marker");
    }
}

/// tmux answering `list-sessions` with `sessions`.
fn tmux_with(sessions: &[&str]) -> FakeRunner {
    let runner = FakeRunner::default();
    runner.reply("tmux list-sessions", &sessions.join("\n"));
    runner
}

/// R8: the count is the unfinished tasks that are Awaiting: the marker and a live tmux session.
/// Not a stale marker (no session), not a session with no marker, not a done task; tmux is asked
/// once (`list-sessions`), whatever the number of tasks.
#[test]
fn awaiting_count_counts_the_tasks_waiting_for_an_answer() {
    let w = World::new("state351-count");
    let one = w.task("one", TaskStatus::Wip);
    let two = w.task("two", TaskStatus::Queue);
    let stale = w.task("stale", TaskStatus::Wip);
    let busy = w.task("busy", TaskStatus::Wip);
    let done = w.task("done", TaskStatus::Done);
    for (t, session) in [
        (&one, "app/s one"),
        (&two, "app/s two"),
        (&busy, "app/s busy"),
        (&done, "app/s done"),
    ] {
        w.session(t, session);
    }
    for t in [&one, &two, &stale, &done] {
        w.awaiting(t);
    }
    let runner = tmux_with(&["app/s one", "app/s two", "app/s busy", "app/s done"]);
    let count = awaiting_count(&w.db, &TmuxClient::new(&runner, false));
    assert_eq!(count, 2);
    let calls = runner.calls();
    let lists = calls
        .iter()
        .filter(|c| c.starts_with("tmux list-sessions"))
        .count();
    assert_eq!(lists, 1, "tmux asked once: {calls:?}");
    assert!(
        !calls.iter().any(|c| c.contains("has-session")),
        "{calls:?}"
    );
}

/// R8: with no task in a tmux session the count is 0 and tmux is never asked: the web asks for
/// the count every few seconds.
#[test]
fn awaiting_count_without_sessions_asks_no_tmux() {
    let w = World::new("state351-none");
    let t = w.task("t", TaskStatus::Wip);
    w.awaiting(&t);
    let runner = FakeRunner::default();
    runner.fail("tmux");
    assert_eq!(awaiting_count(&w.db, &TmuxClient::new(&runner, false)), 0);
    let calls = runner.calls();
    assert!(
        calls.iter().all(|c| !c.starts_with("tmux")),
        "tmux was asked: {calls:?}"
    );
}
