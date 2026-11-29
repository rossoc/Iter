//! The observer: a snapshot of what a scope holds, and the changes between two snapshots.
//!
//! A snapshot has, per task, its computed state, the shown status of each of its runs, and the
//! progress of its plan. After a write the bus names the task (`bus`): [`refresh`] reads that one
//! task again, and [`diff`] says what moved. Nothing here waits or polls.

use crate::agent::plan::{self, Progress};
use crate::agent::state::task_states;
use crate::agent::taskdir;
use crate::db::Db;
use crate::error::Result;
use crate::locate;
use crate::models::{Board, Organization, Project, Table, Task, TaskState};
use crate::tmux::Multiplexer;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// What a snapshot covers. The names are the organization's, the board's and the project's;
/// a task is named as a [`crate::models::TaskRef`] reads it (`#12`, `12`, `app/Fix it`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    All,
    Org(String),
    Board(String),
    Project(String),
    Task(String),
}

/// A task as observed.
#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub state: TaskState,
    /// The shown status of each run, by its number.
    pub runs: BTreeMap<u32, String>,
    /// The plan's progress; none when the task has no plan.
    pub plan: Option<Progress>,
}

/// One thing that moved between two snapshots. `None` is "not there": a task or a run that
/// appeared (`from`) or is gone (`to`), or a plan that was made or removed.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    State {
        task: i64,
        from: Option<TaskState>,
        to: Option<TaskState>,
    },
    Run {
        task: i64,
        run: u32,
        from: Option<String>,
        to: Option<String>,
    },
    Plan {
        task: i64,
        from: Option<Progress>,
        to: Option<Progress>,
    },
}

/// A scope as the tasks it names, resolved against the database.
enum Resolved {
    All,
    Projects(HashSet<i64>),
    Task(i64),
}

impl Resolved {
    fn holds(&self, task: &Task) -> bool {
        match self {
            Resolved::All => true,
            Resolved::Projects(ids) => ids.contains(&task.project_id),
            Resolved::Task(id) => task.id() == *id,
        }
    }
}

/// An unknown organization, board, project or task is an error.
fn resolve(db: &Db, scope: &Scope) -> Result<Resolved> {
    Ok(match scope {
        Scope::All => Resolved::All,
        Scope::Org(name) => {
            let org = db.resolve::<Organization>(name)?;
            Resolved::Projects(ids(db.projects_in::<Organization>(org.id())?))
        }
        Scope::Board(name) => {
            let board = db.resolve::<Board>(name)?;
            Resolved::Projects(ids(db.projects_in::<Board>(board.id())?))
        }
        Scope::Project(name) => {
            Resolved::Projects(HashSet::from([db.resolve::<Project>(name)?.id()]))
        }
        Scope::Task(text) => Resolved::Task(locate::task(db, &text.parse()?)?.1.id()),
    })
}

fn ids(projects: Vec<Project>) -> HashSet<i64> {
    projects.iter().map(Project::id).collect()
}

/// What is observed of `tasks`, by id: their states (tmux asked once), runs and plans.
fn observe(db: &Db, mux: &dyn Multiplexer, tasks: &[Task]) -> Result<BTreeMap<i64, Snap>> {
    let states = task_states(db, mux, tasks)?;
    let mut projects: HashMap<i64, Option<Project>> = HashMap::new();
    let mut seen = BTreeMap::new();
    for task in tasks {
        let project = match projects.get(&task.project_id) {
            Some(p) => p.clone(),
            None => {
                let p = db.get::<Project>(task.project_id)?;
                projects.insert(task.project_id, p.clone());
                p
            }
        };
        let dir = project
            .as_ref()
            .and_then(|project| taskdir::of(db, project, task).ok());
        let runs = dir
            .as_ref()
            .map(|d| {
                d.runs()
                    .iter()
                    .map(|r| (r.n, r.shown_status().to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let plan = dir
            .as_ref()
            .and_then(|d| d.read_plan().ok().flatten())
            .map(|text| plan::parse(&text).progress());
        let Some(state) = states.get(&task.id()).copied() else {
            continue;
        };
        seen.insert(task.id(), Snap { state, runs, plan });
    }
    Ok(seen)
}

/// What `scope` holds now, by task id.
pub fn snapshot(db: &Db, mux: &dyn Multiplexer, scope: &Scope) -> Result<BTreeMap<i64, Snap>> {
    let resolved = resolve(db, scope)?;
    let tasks: Vec<Task> = db
        .list::<Task>()?
        .into_iter()
        .filter(|t| resolved.holds(t))
        .collect();
    observe(db, mux, &tasks)
}

/// Reads task `task_id` again into `held`: a task that is gone, or not in `scope`, is removed.
pub fn refresh(
    db: &Db,
    mux: &dyn Multiplexer,
    scope: &Scope,
    held: &mut BTreeMap<i64, Snap>,
    task_id: i64,
) -> Result<()> {
    let resolved = resolve(db, scope)?;
    let task = db.get::<Task>(task_id)?.filter(|t| resolved.holds(t));
    match task {
        Some(task) => {
            held.extend(observe(db, mux, std::slice::from_ref(&task))?);
        }
        None => {
            held.remove(&task_id);
        }
    }
    Ok(())
}

/// What moved from `before` to `after`, ordered by task id; within a task its state, then its
/// runs by number, then its plan.
pub fn diff(before: &BTreeMap<i64, Snap>, after: &BTreeMap<i64, Snap>) -> Vec<Change> {
    let tasks: BTreeSet<i64> = before.keys().chain(after.keys()).copied().collect();
    let mut changes = Vec::new();
    for task in tasks {
        let (was, is) = (before.get(&task), after.get(&task));
        if was.map(|s| s.state) != is.map(|s| s.state) {
            changes.push(Change::State {
                task,
                from: was.map(|s| s.state),
                to: is.map(|s| s.state),
            });
        }
        let empty = BTreeMap::new();
        let (old, new) = (
            was.map_or(&empty, |s| &s.runs),
            is.map_or(&empty, |s| &s.runs),
        );
        let numbers: BTreeSet<u32> = old.keys().chain(new.keys()).copied().collect();
        for run in numbers {
            let (from, to) = (old.get(&run), new.get(&run));
            if from != to {
                changes.push(Change::Run {
                    task,
                    run,
                    from: from.cloned(),
                    to: to.cloned(),
                });
            }
        }
        let (from, to) = (was.and_then(|s| s.plan), is.and_then(|s| s.plan));
        if from != to {
            changes.push(Change::Plan { task, from, to });
        }
    }
    changes
}
