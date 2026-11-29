//! The [`TaskState`] of many tasks at once: the open time sessions (`sessions` rows with no
//! end, read in one query) for Live, each task's runs for Running, and for Awaiting the
//! `awaiting` marker the claude hooks leave in its folder while its tmux session exists (the
//! `session_configs` rows read in one query and tmux asked once, `list_sessions`), attached or
//! not.

use crate::agent::taskdir::{self, TaskDir};
use crate::db::{Db, Table};
use crate::error::Result;
use crate::models::{Project, Task, TaskState, TaskStatus};
use crate::tmux::Multiplexer;
use std::collections::{HashMap, HashSet};

/// A state for every task in `tasks`.
pub fn task_states(
    db: &Db,
    tmux: &dyn Multiplexer,
    tasks: &[Task],
) -> Result<HashMap<i64, TaskState>> {
    if tasks.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<i64> = tasks.iter().map(Task::id).collect();
    let session_of: HashMap<i64, String> = db
        .session_configs_for_tasks(&ids)?
        .into_iter()
        .filter_map(|c| Some((c.task_id, c.tmux_session_name?)))
        .collect();
    let recording: HashSet<i64> = db
        .open_sessions_for_tasks(&ids)?
        .into_iter()
        .map(|s| s.task_id)
        .collect();
    let open: HashSet<String> = if session_of.is_empty() {
        HashSet::new()
    } else {
        tmux.list_sessions().into_iter().collect()
    };
    let mut projects: HashMap<i64, Option<Project>> = HashMap::new();
    let mut states = HashMap::with_capacity(tasks.len());
    for task in tasks {
        // done wins whatever is open: no folder to read
        if task.status == TaskStatus::Done {
            states.insert(task.id(), TaskState::Done);
            continue;
        }
        let live = recording.contains(&task.id());
        let in_tmux = session_of.get(&task.id()).is_some_and(|s| open.contains(s));
        let project = match projects.get(&task.project_id) {
            Some(p) => p.clone(),
            None => {
                let p = db.get::<Project>(task.project_id)?;
                projects.insert(task.project_id, p.clone());
                p
            }
        };
        let dir = match &project {
            Some(project) => taskdir::of(db, project, task).ok(),
            None => None,
        };
        let running = dir
            .as_ref()
            .is_some_and(|d| d.runs().iter().any(|r| r.is_running()));
        let awaiting = in_tmux && dir.as_ref().is_some_and(TaskDir::is_awaiting);
        states.insert(
            task.id(),
            TaskState::derive(task.status, live, running, awaiting),
        );
    }
    Ok(states)
}

/// The state of one task.
pub fn task_state(db: &Db, tmux: &dyn Multiplexer, task: &Task) -> Result<TaskState> {
    Ok(task_states(db, tmux, std::slice::from_ref(task))?
        .remove(&task.id())
        .unwrap_or(task.status.into()))
}
