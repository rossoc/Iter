//! The [`TaskState`] of many tasks at once: the open time sessions (`sessions` rows with no
//! end, read in one query) for Live, each task's runs for Running, and for Awaiting the
//! `awaiting` marker the claude hooks leave in its folder, or an interrupt its recorded
//! transcript ends on (task 425), while its tmux session exists (the
//! `session_configs` rows read in one query and tmux asked once, `list_sessions`), attached or
//! not.

use crate::agent::taskdir;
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
        // the marker, or an Esc after the last hook (task 425): read only for a task in tmux
        let awaiting = in_tmux && dir.as_ref().is_some_and(|d| d.waiting().is_some());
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

/// How many agents wait for an answer (the web's AI button badge, task 351): the unfinished
/// tasks that are [`TaskState::Awaiting`]. Only tasks with a tmux session can be, so only those
/// are looked at; with none, tmux is never asked. Errors count as nobody waiting.
pub fn awaiting_count(db: &Db, tmux: &dyn Multiplexer) -> usize {
    let look = || -> Result<usize> {
        let open: Vec<Task> = db
            .list::<Task>()?
            .into_iter()
            .filter(|t| t.status != TaskStatus::Done)
            .collect();
        let ids: Vec<i64> = open.iter().map(Task::id).collect();
        let with_session: HashSet<i64> = db
            .session_configs_for_tasks(&ids)?
            .into_iter()
            .filter(|c| c.tmux_session_name.is_some())
            .map(|c| c.task_id)
            .collect();
        let candidates: Vec<Task> = open
            .into_iter()
            .filter(|t| with_session.contains(&t.id()))
            .collect();
        Ok(task_states(db, tmux, &candidates)?
            .values()
            .filter(|s| **s == TaskState::Awaiting)
            .count())
    };
    look().unwrap_or(0)
}
