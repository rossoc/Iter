//! What `iter task new --name`, `edit --tag`, `list` and `done` do, as calls that return values
//! and print nothing: the command line prints what they return, and so does any other interface
//! (the MCP server, the web). `done` takes a [`Finish`]: how the task's branch lands on the
//! default branch (merged, some commits picked, or not at all) and whether its workspace stays.

use crate::agent::ingest_job::{self, Auto, Trigger};
use crate::agent::state::task_states;
use crate::agent::taskdir;
use crate::app::App;
use crate::db::{Db, Table};
use crate::error::{IterError, Result};
use crate::git;
use crate::locate::{require_git_repo, require_github};
use crate::models::{
    Duration, Named, Project, SessionConfig, Tag, Task, TaskState, TaskStatus, duration_error,
    parse_start_time, require_name, start_time_error,
};
use crate::tmux::Multiplexer;
use crate::workspace::clock::close_open_session;
use crate::workspace::teardown_and_kill;
use serde::Serialize;
use std::collections::HashSet;

/// The ids of the tags named `names`, making each one that does not exist, checked as `iter tag
/// new` checks one (a name, no comma). Every name is checked before any tag is made; call it
/// inside [`Db::atomically`].
pub fn ensure_tags(db: &Db, names: &[String]) -> Result<Vec<i64>> {
    let mut wanted = Vec::with_capacity(names.len());
    for name in names {
        let mut tag = Tag {
            name: name.trim().to_string(),
            ..Tag::template()
        };
        tag.validate()?;
        wanted.push(tag);
    }
    let mut ids = Vec::with_capacity(wanted.len());
    for tag in wanted {
        let id = match db.find_by_name::<Tag>(&tag.name)? {
            Some(found) => found.id(),
            None => db.insert(&tag)?,
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// A task made at once, no editor, with the configured status unless `status` is given; titles
/// may repeat here (it is [`create_with`] with `duplicate`). The returned task has its id.
pub fn create(
    app: &App,
    project: &Project,
    name: &str,
    description: &str,
    tags: &[String],
    status: TaskStatus,
) -> Result<Task> {
    let changes = TaskChanges {
        name: Some(name.to_string()),
        description: Some(description.to_string()),
        status: Some(status.as_str().to_string()),
        tags: tags.to_vec(),
        ..TaskChanges::default()
    };
    Ok(create_with(app, project, &changes, true, false)?.row)
}

// The fields a [`TaskChanges`] sets, as an `InvalidField` and [`Saved::changed`] name them.
pub const NAME: &str = "name";
pub const DESCRIPTION: &str = "description";
pub const STATUS: &str = "status";
pub const START_TIME: &str = "start_time";
pub const DURATION: &str = "duration";
pub const BRANCH_PREFIX: &str = "branch_prefix";
pub const GITHUB_ISSUE: &str = "github_issue";
pub const TAGS: &str = "tags";
pub const PROJECT: &str = "project";

/// What a create or an edit without the editor sets (`iter task new --name`, `iter task edit
/// --status ...`, the MCP tools): each field given, as typed; `None` leaves it. `start_time`,
/// `duration` and `github_issue` are cleared by `none` (or nothing typed). Read by
/// [`TaskChanges::apply`], which checks each as the web form does.
#[derive(Debug, Clone, Default)]
pub struct TaskChanges {
    pub name: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub start_time: Option<String>,
    pub duration: Option<String>,
    pub branch_prefix: Option<String>,
    pub github_issue: Option<String>,
    /// Tags added, made when new.
    pub tags: Vec<String>,
    /// Tags taken off; the tags themselves stay.
    pub untags: Vec<String>,
}

fn invalid(field: &'static str, message: String) -> IterError {
    IterError::InvalidField { field, message }
}

/// A value typed for an optional field: `none` or nothing clears it, else it parses or is refused.
fn optional<T>(
    raw: &str,
    parse: impl FnOnce(&str) -> Option<T>,
    refuse: impl FnOnce(&str) -> IterError,
) -> Result<Option<T>> {
    match raw.trim() {
        "" | "none" => Ok(None),
        text => parse(text).map(Some).ok_or_else(|| refuse(text)),
    }
}

impl TaskChanges {
    /// Whether no field is given: an edit with none has nothing to do without the editor.
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.description.is_none()
            && self.status.is_none()
            && self.start_time.is_none()
            && self.duration.is_none()
            && self.branch_prefix.is_none()
            && self.github_issue.is_none()
            && self.tags.is_empty()
            && self.untags.is_empty()
    }

    /// `task` with the given fields set. The first value that does not parse is an
    /// [`IterError::InvalidField`] naming its field, with the web form's wording.
    pub fn apply(&self, task: &Task) -> Result<Task> {
        let mut task = task.clone();
        if let Some(name) = &self.name {
            require_name("task", name)?;
            task.name = name.trim().to_string();
        }
        if let Some(description) = &self.description {
            task.description = description.trim_end().to_string();
        }
        if let Some(raw) = &self.status {
            task.status = TaskStatus::parse(raw.trim()).ok_or_else(|| {
                invalid(
                    STATUS,
                    format!(
                        "Status '{}' is not valid. Use queue, wip or done.",
                        raw.trim()
                    ),
                )
            })?;
        }
        if let Some(raw) = &self.start_time {
            task.start_time = optional(raw, parse_start_time, |text| {
                invalid(START_TIME, start_time_error(text))
            })?;
        }
        if let Some(raw) = &self.duration {
            task.duration = optional(raw, Duration::parse, |text| {
                invalid(DURATION, duration_error(text))
            })?;
        }
        if let Some(prefix) = &self.branch_prefix {
            task.branch_prefix = prefix.trim().to_string();
        }
        if let Some(raw) = &self.github_issue {
            task.github_issue = optional(
                raw,
                |text| text.parse::<i64>().ok().filter(|n| *n > 0),
                |text| {
                    invalid(
                        GITHUB_ISSUE,
                        format!(
                            "GitHub issue '{text}' is not valid. Use a whole number such as 42."
                        ),
                    )
                },
            )?;
        }
        Ok(task)
    }

    /// The tag names after the change: `current` less the untagged, plus the added (each once).
    /// Every added name is checked as `iter tag new` checks one before anything is written.
    pub fn tags_from(&self, current: &[String]) -> Result<Vec<String>> {
        let untags: Vec<&str> = self.untags.iter().map(|n| n.trim()).collect();
        let mut names: Vec<String> = current
            .iter()
            .filter(|n| !untags.contains(&n.as_str()))
            .cloned()
            .collect();
        for name in &self.tags {
            let mut tag = Tag {
                name: name.trim().to_string(),
                ..Tag::template()
            };
            tag.validate()?;
            if !names.contains(&tag.name) {
                names.push(tag.name);
            }
        }
        Ok(names)
    }
}

/// What a create or an edit saved, or would save (`dry_run`): what `iter task new|edit -f json`
/// prints and the MCP tools answer.
#[derive(Serialize)]
pub struct Saved {
    /// `None` for a task a dry run would make.
    pub id: Option<i64>,
    /// The task's label, `<project>/<title> #<id>` (no `#<id>` before it has one).
    pub task: String,
    pub name: String,
    pub project: String,
    pub status: TaskStatus,
    pub tags: Vec<String>,
    /// The fields that differ from before (from a new task's template, for a create); empty is
    /// no change.
    pub changed: Vec<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// The task as saved (or as it would be).
    #[serde(skip)]
    pub row: Task,
    /// What became of the notes of a task an edit made done.
    #[serde(skip)]
    pub finished: Option<Finished>,
}

impl Saved {
    /// `after` (with tags `tags`) in `project`, against `before`.
    pub fn of(
        project: &Project,
        before: (&Task, &[String]),
        after: &Task,
        tags: &[String],
        dry_run: bool,
    ) -> Saved {
        let (old, old_tags) = before;
        let sorted = |names: &[String]| {
            let mut names = names.to_vec();
            names.sort();
            names
        };
        let changed = [
            (NAME, old.name != after.name),
            (DESCRIPTION, old.description != after.description),
            (STATUS, old.status != after.status),
            (START_TIME, old.start_time != after.start_time),
            (DURATION, old.duration != after.duration),
            (BRANCH_PREFIX, old.branch_prefix != after.branch_prefix),
            (GITHUB_ISSUE, old.github_issue != after.github_issue),
            (TAGS, sorted(old_tags) != sorted(tags)),
            (PROJECT, old.project_id != after.project_id),
        ]
        .into_iter()
        .filter_map(|(field, differs)| differs.then_some(field))
        .collect();
        Saved {
            id: after.id,
            task: label_of(project, after),
            name: after.name.clone(),
            project: project.name.clone(),
            status: after.status,
            tags: tags.to_vec(),
            changed,
            dry_run,
            row: after.clone(),
            finished: None,
        }
    }

    /// Nothing differs: nothing was (or would be) written.
    pub fn unchanged(&self) -> bool {
        self.changed.is_empty()
    }
}

/// The label of `task`, also of one not stored yet (which has no id to show).
fn label_of(project: &Project, task: &Task) -> String {
    match task.id {
        Some(_) => task.label(project).to_string(),
        None => format!("{}/{}", project.name, task.name),
    }
}

/// Makes a task from `changes` (its name required) without the editor, with the configured status
/// unless one is given. Every value is checked before anything is written; the task and the tags
/// it makes are one transaction, so a refused task leaves no tag behind. A title the project
/// already has is refused, naming that task, unless `duplicate`. A `dry_run` writes nothing.
pub fn create_with(
    app: &App,
    project: &Project,
    changes: &TaskChanges,
    duplicate: bool,
    dry_run: bool,
) -> Result<Saved> {
    let db = &app.db;
    require_name("task", changes.name.as_deref().unwrap_or(""))?;
    let template = Task::for_project(project, crate::config::config().task.status);
    let task = changes.apply(&template)?;
    let tags = changes.tags_from(&[])?;
    if !duplicate && let Some(found) = db.tasks_titled(project.id(), &task.name)?.first() {
        return Err(IterError::DuplicateTitle {
            title: task.name,
            project: project.name.clone(),
            id: found.id(),
        });
    }
    let mut saved = Saved::of(project, (&template, &[]), &task, &tags, dry_run);
    if dry_run {
        return Ok(saved);
    }
    let id = db.atomically(|| {
        let tag_ids = ensure_tags(db, &tags)?;
        db.write_task(None, &task, &tag_ids)
    })?;
    saved.row.id = Some(id);
    saved.id = Some(id);
    saved.task = label_of(project, &saved.row);
    Ok(saved)
}

/// Changes the fields of `task` that `changes` gives, and only those, without the editor: every
/// value checked first, then the row and its tags (the new ones made) written in one transaction.
/// Nothing differing writes nothing ([`Saved::unchanged`]); nor does a `dry_run`. An edit that
/// makes the task done does what the web form's does ([`on_done`]: its notes into today's note).
pub fn edit(
    app: &App,
    project: &Project,
    task: &Task,
    changes: &TaskChanges,
    dry_run: bool,
) -> Result<Saved> {
    let db = &app.db;
    let current: Vec<String> = db
        .tags_for_task(task.id())?
        .into_iter()
        .map(|t| t.name)
        .collect();
    let after = changes.apply(task)?;
    let tags = changes.tags_from(&current)?;
    let mut saved = Saved::of(project, (task, &current), &after, &tags, dry_run);
    if dry_run || saved.unchanged() {
        return Ok(saved);
    }
    db.atomically(|| {
        let tag_ids = ensure_tags(db, &tags)?;
        db.write_task(Some(task.id()), &after, &tag_ids)
    })?;
    saved.finished = finished(app, project, task, &after);
    Ok(saved)
}

/// [`on_done`] when a save took `before` to done (`after`, as stored), else nothing: the one check
/// every edit path makes after its write (the field flags, the editor, `--from-file`).
pub fn finished(app: &App, project: &Project, before: &Task, after: &Task) -> Option<Finished> {
    (before.status != TaskStatus::Done && after.status == TaskStatus::Done)
        .then(|| on_done(app, project, after))
}

/// Adds the tags `tags` (made when new) and removes those named in `untags`; the rest stay.
pub fn retag(db: &Db, task: &Task, tags: &[String], untags: &[String]) -> Result<()> {
    let id = task.id();
    let untags: Vec<&str> = untags.iter().map(|n| n.trim()).collect();
    db.atomically(|| {
        let added = ensure_tags(db, tags)?;
        let mut ids: Vec<i64> = db
            .tags_for_task(id)?
            .into_iter()
            .filter(|t| !untags.contains(&t.name.as_str()))
            .map(|t| t.id())
            .collect();
        for tag in added {
            if !ids.contains(&tag) {
                ids.push(tag);
            }
        }
        db.replace_task_tags(id, &ids)
    })
}

/// One task of `iter task list`, with what it is doing now.
#[derive(Serialize)]
pub struct Listed {
    pub task: String,
    pub id: i64,
    pub project: String,
    pub title: String,
    pub status: TaskState,
}

/// The tasks (of `project_filter`, in `states` when any is given), each with its state. The
/// states are computed (tmux asked once), so the filter runs after the query: a queued task an
/// agent works on is `running`, not `queue`.
pub fn list(
    db: &Db,
    mux: &dyn Multiplexer,
    project_filter: Option<&str>,
    states: &[TaskState],
) -> Result<Vec<Listed>> {
    // done is only ever stored: the query can leave done tasks out, or keep only them
    let stored: Vec<TaskStatus> = match states {
        [] => Vec::new(),
        s if s == [TaskState::Done] => vec![TaskStatus::Done],
        s if !s.contains(&TaskState::Done) => vec![TaskStatus::Queue, TaskStatus::Wip],
        _ => Vec::new(),
    };
    let labels = db.task_labels(project_filter, &stored)?;
    let wanted: HashSet<i64> = labels.iter().map(|l| l.id).collect();
    let tasks: Vec<Task> = db
        .list::<Task>()?
        .into_iter()
        .filter(|t| wanted.contains(&t.id()))
        .collect();
    let now = task_states(db, mux, &tasks)?;
    Ok(labels
        .into_iter()
        .filter_map(|label| {
            let status = *now.get(&label.id)?;
            (states.is_empty() || states.contains(&status)).then(|| Listed {
                task: label.to_string(),
                id: label.id,
                project: label.project,
                title: label.title,
                status,
            })
        })
        .collect())
}

/// Refuses while a run of the task works: tearing the worktree down under an agent that is
/// working in it would take its commits with it.
pub fn refuse_if_running(db: &Db, project: &Project, task: &Task) -> Result<()> {
    let display = task.label(project).to_string();
    if let Ok(dir) = taskdir::of(db, project, task)
        && let Some(run) = dir.runs().into_iter().find(|r| r.is_running())
    {
        return Err(IterError::CommandFailed(format!(
            "run {} of '{display}' is still working (pid {}): wait for it to finish, or stop it, and try again",
            run.n,
            run.pid.map_or("?".to_string(), |p| p.to_string())
        )));
    }
    Ok(())
}

/// What happens to a task's work when it is marked done: how its branch lands on the default
/// branch, and whether its workspace (tmux session, worktree, branch) is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finish {
    pub land: Land,
    /// Leave the session config, worktree, branch and tmux session in place, so the task can be
    /// re-specified, reopened and worked on again where it was.
    pub keep: bool,
}

impl Finish {
    /// Land nothing and tear the workspace down: what `iter task done` does with no flag.
    pub const DISCARD: Finish = Finish {
        land: Land::Nothing,
        keep: false,
    };

    /// The finish `iter task done --save --pick .. --keep` and the MCP `task_done` ask for:
    /// `save` merges, `pick` (when not empty) lands those commits, neither lands nothing. Save
    /// with pick is refused: a branch lands one way.
    pub fn new(save: bool, pick: Vec<String>, keep: bool) -> Result<Finish> {
        let land = match (save, pick.is_empty()) {
            (true, false) => {
                return Err(IterError::CommandFailed(
                    "save and pick land the branch two ways -- give one of them".to_string(),
                ));
            }
            (true, true) => Land::Merge,
            (false, false) => Land::Pick(pick),
            (false, true) => Land::Nothing,
        };
        Ok(Finish { land, keep })
    }

    /// Whether finishing changes anything on disk (lands a branch or tears the workspace down):
    /// only such a finish is refused while a run works.
    pub fn touches_workspace(&self) -> bool {
        self.land != Land::Nothing || !self.keep
    }
}

/// How a task's branch lands on the project's default branch before the task is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Land {
    Nothing,
    /// `--save`: the default branch merged into the worktree, then the branch into the default
    /// branch.
    Merge,
    /// `--pick`: these commits of the branch (shas or anything naming them) cherry-picked onto the
    /// default branch, in the branch's order whatever order they are given in.
    Pick(Vec<String>),
}

/// What marking a task done did, for the caller to say.
pub struct Done {
    /// The task's label.
    pub label: String,
    /// What the landing did ("merged 'b' into 'main'"), if anything landed.
    pub landed: Option<String>,
    /// How many notes of the task went into today's note of the project, or why none did.
    pub bridged: std::result::Result<usize, String>,
    /// What the project's `ingest` setting did.
    pub ingest: Auto,
}

/// The session config of the task, if it has one: what `--save` and the teardown work on.
pub fn session_config_of(db: &Db, task: &Task) -> Result<Option<SessionConfig>> {
    db.find_session_config_by_task(task.id())
}

/// Marks `task` done as `finish` says: [`done_writing`] with the row written as it is, status
/// `done`. What `iter task done` and the MCP `task_done` call.
pub fn done(
    app: &App,
    mux: &dyn Multiplexer,
    project: &Project,
    task: &Task,
    finish: &Finish,
) -> Result<Done> {
    let mut after = task.clone();
    after.status = TaskStatus::Done;
    done_writing(app, mux, project, task, finish, |db| {
        db.update(after.id(), &after)?;
        Ok(after)
    })
}

/// Marks the stored `task` done as `finish` says, its row written by `write` (handed the
/// database, inside the transaction; it answers the row as written, status `done`): the one
/// finish path of the CLI, the MCP and the web form, which writes its other fields with it.
/// Refused while a run works, unless `finish` lands nothing and keeps the workspace (nothing on
/// disk changes then). In one transaction, the open clock session is closed, the row written,
/// then the branch landed: a failed write lands nothing, and a refused or stopped landing rolls
/// the row back (the task stays as it was, the half-done merge or pick waiting where git left
/// it). After the commit its notes go into today's note, the wiki ingest may start, and the
/// workspace is torn down unless `finish.keep`. A failed bridge or ingest never stops the task
/// from being done. The transaction holds the database's write lock while git lands: a done is
/// rare and short.
pub fn done_writing(
    app: &App,
    mux: &dyn Multiplexer,
    project: &Project,
    task: &Task,
    finish: &Finish,
    write: impl FnOnce(&Db) -> Result<Task>,
) -> Result<Done> {
    let db = &app.db;
    let task_id = task.id();
    let label = task.label(project).to_string();
    if finish.touches_workspace() {
        refuse_if_running(db, project, task)?;
    }
    let session_config = db.find_session_config_by_task(task_id)?;

    let (after, home, landed) = db.atomically(|| {
        close_open_session(db, task_id, None)?;
        let after = write(db)?;
        // a task with no workspace may move as it is made done: its notes go to its new project
        let home = match after.project_id == project.id() {
            true => None,
            false => Some(db.require::<Project>(after.project_id, "project", "task")?),
        };
        let landed = land(project, session_config.as_ref(), &label, &finish.land)?;
        Ok((after, home, landed))
    })?;

    // the status is stored before the teardown: `kill-session` from inside the task's own session takes this pane too
    let Finished { bridged, ingest } = on_done(app, home.as_ref().unwrap_or(project), &after);

    if let Some(session_config) = session_config.filter(|_| !finish.keep) {
        teardown_and_kill(db, mux, project, &session_config);
    }
    Ok(Done {
        label,
        landed,
        bridged,
        ingest,
    })
}

/// Lands the task's branch on the project's default branch as `land` says, before anything else
/// of the task changes; what it did, `None` for [`Land::Nothing`]. Needs the session config's
/// worktree and branch (else [`IterError::NothingToSave`] naming `label`), and `base_path` on the
/// default branch, both checked before git is asked to change anything. A merge or pick that
/// stops is left as git left it, and the error says where.
pub fn land(
    project: &Project,
    session_config: Option<&SessionConfig>,
    label: &str,
    land: &Land,
) -> Result<Option<String>> {
    if *land == Land::Nothing {
        return Ok(None);
    }
    let nothing = || IterError::NothingToSave(label.to_string());
    let session_config = session_config.ok_or_else(nothing)?;
    let (Some(worktree), Some(branch)) = (
        session_config.worktree_path.as_deref(),
        session_config.github_branch.as_deref(),
    ) else {
        return Err(nothing());
    };
    require_github(project)?;
    require_git_repo(project)?;
    let default_branch = project.default_branch.as_str();
    let base = project.base_path.as_str();

    // the landing commits in whatever `base_path` has checked out, so verify that branch before any merge or pick, not after a commit exists
    if git::current_branch(base).as_deref() != Some(default_branch) {
        return Err(IterError::NotOnDefaultBranch {
            path: base.to_string(),
            branch: default_branch.to_string(),
        });
    }

    match land {
        Land::Nothing => Ok(None),
        Land::Merge => {
            merge_into_default(project, worktree, branch)?;
            Ok(Some(format!("merged '{branch}' into '{default_branch}'")))
        }
        Land::Pick(commits) => {
            let picks = picks_in_branch_order(project, branch, commits)?;
            if !git::cherry_pick(base, &picks)? {
                return Err(IterError::PickStopped {
                    branch: branch.to_string(),
                    into: default_branch.to_string(),
                    path: base.to_string(),
                });
            }
            let n = picks.len();
            let commits = if n == 1 { "commit" } else { "commits" };
            Ok(Some(format!(
                "picked {n} {commits} of '{branch}' onto '{default_branch}'"
            )))
        }
    }
}

/// `--save`: merges the default branch into the task's worktree first (conflicts happen there),
/// then the task's branch into the default branch (a fast-forward).
fn merge_into_default(project: &Project, worktree: &str, branch: &str) -> Result<()> {
    let default_branch = &project.default_branch;
    if !git::merge(worktree, default_branch)? {
        return Err(IterError::MergeStopped {
            branch: default_branch.clone(),
            into: branch.to_string(),
            path: worktree.to_string(),
        });
    }
    if !git::merge(&project.base_path, branch)? {
        return Err(IterError::MergeStopped {
            branch: branch.to_string(),
            into: default_branch.clone(),
            path: project.base_path.clone(),
        });
    }
    Ok(())
}

/// The full shas of `commits`, each one a commit (not a merge) of `branch` that the default
/// branch lacks, in the branch's order (oldest first); the first one that is not is refused,
/// before any pick.
fn picks_in_branch_order(
    project: &Project,
    branch: &str,
    commits: &[String],
) -> Result<Vec<String>> {
    if commits.is_empty() {
        return Err(IterError::CommandFailed(
            "no commit to pick -- name at least one commit of the task's branch".to_string(),
        ));
    }
    let base = project.base_path.as_str();
    let default_branch = project.default_branch.as_str();
    let ahead = git::commits_ahead(base, default_branch, branch);
    let mut wanted = HashSet::new();
    for commit in commits {
        let sha = git::resolve_commit(base, commit)
            .filter(|sha| ahead.iter().any(|c| c.sha == *sha))
            .ok_or_else(|| IterError::NotAPick {
                commit: commit.clone(),
                branch: branch.to_string(),
                default_branch: default_branch.to_string(),
            })?;
        wanted.insert(sha);
    }
    Ok(ahead
        .into_iter()
        .filter(|c| wanted.contains(&c.sha))
        .map(|c| c.sha)
        .collect())
}

/// The commits of the task's branch that `--pick` can land, oldest first: none when the task has
/// no branch or the project no repository.
pub fn pickable_commits(project: &Project, session_config: &SessionConfig) -> Vec<git::Commit> {
    match session_config.github_branch.as_deref() {
        Some(branch) if git::is_git_repo(&project.base_path) => {
            git::commits_ahead(&project.base_path, &project.default_branch, branch)
        }
        _ => Vec::new(),
    }
}

/// What [`on_done`] did with a task that became done.
pub struct Finished {
    /// How many notes of the task went into today's note of the project, or why none did.
    pub bridged: std::result::Result<usize, String>,
    /// What the project's `ingest` setting did.
    pub ingest: Auto,
}

/// What every path that makes a task done does once its `done` status is stored (`task done`,
/// the web task form, `task pull` of a closed issue): what the task's own notes said goes into
/// today's note of the project, and the wiki may be asked to learn from it. Neither stops the
/// task from being done. Call it only on a change to done, not on a task that already was: the
/// bridge is idempotent per section, the ingest is not.
pub fn on_done(app: &App, project: &Project, task: &Task) -> Finished {
    let bridged = ingest_job::bridge_task_notes(app, project, task).map_err(|e| e.to_string());
    let ingest = ingest_job::auto(app, project, task, Trigger::TaskDone);
    Finished { bridged, ingest }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use crate::process::fake::FakeRunner;
    use crate::tmux::TmuxClient;

    fn seed() -> (App, Project) {
        let app = App::with_db(fixtures::db());
        let project = Project {
            tmux: false,
            auto_branch: false,
            ..fixtures::project("proj")
        };
        let id = app.db.insert(&project).expect("project inserts");
        let project = app.db.get(id).unwrap().unwrap();
        (app, project)
    }

    #[test]
    fn a_task_is_made_with_its_tags_and_a_refused_one_leaves_no_tag() {
        let (app, project) = seed();
        let tags = vec!["a".to_string(), "b".to_string()];
        let task = create(&app, &project, " Name ", "text\n", &tags, TaskStatus::Wip).unwrap();
        assert_eq!(
            (task.name.as_str(), task.description.as_str()),
            ("Name", "text")
        );
        assert_eq!(app.db.tags_for_task(task.id()).unwrap().len(), 2);

        let refused = create(
            &app,
            &project,
            "  ",
            "",
            &["ghost".to_string()],
            TaskStatus::Queue,
        );
        assert!(refused.is_err());
        let refused = create(
            &app,
            &project,
            "ok",
            "",
            &["x,y".to_string()],
            TaskStatus::Queue,
        );
        assert!(refused.is_err());
        let names: Vec<String> = app
            .db
            .list::<Tag>()
            .unwrap()
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert!(
            names.contains(&"a".to_string()) && !names.contains(&"ghost".to_string()),
            "{names:?}"
        );
    }

    #[test]
    fn retagging_adds_and_removes_and_keeps_the_rest() {
        let (app, project) = seed();
        let tags = vec!["a".to_string(), "b".to_string()];
        let task = create(&app, &project, "t", "", &tags, TaskStatus::Queue).unwrap();
        retag(&app.db, &task, &["c".to_string()], &["a".to_string()]).unwrap();
        let mut now: Vec<String> = app
            .db
            .tags_for_task(task.id())
            .unwrap()
            .into_iter()
            .map(|t| t.name)
            .collect();
        now.sort();
        assert_eq!(now, ["b", "c"]);
    }

    #[test]
    fn editing_the_fields_leaves_the_rest() {
        let (app, project) = seed();
        let task = create(
            &app,
            &project,
            "t",
            "d",
            &["a".to_string()],
            TaskStatus::Queue,
        )
        .unwrap();
        let rename = TaskChanges {
            name: Some("new".into()),
            ..TaskChanges::default()
        };
        let edited = edit(&app, &project, &task, &rename, false).unwrap();
        assert_eq!(edited.changed, [NAME]);
        let stored: Task = app.db.get(task.id()).unwrap().unwrap();
        assert_eq!(
            (stored.name.as_str(), stored.description.as_str()),
            ("new", "d")
        );
        let blank = TaskChanges {
            name: Some(" ".into()),
            ..TaskChanges::default()
        };
        assert!(edit(&app, &project, &stored, &blank, false).is_err());
        assert_eq!(app.db.tags_for_task(task.id()).unwrap().len(), 1);
    }

    /// Task 184: a value that does not parse names its field and writes nothing, also beside a
    /// good one; `none` clears; a dry run and an edit that changes nothing write nothing.
    #[test]
    fn a_bad_value_names_its_field_and_none_clears() {
        let (app, project) = seed();
        let task = create(&app, &project, "t", "", &[], TaskStatus::Queue).unwrap();
        for (changes, field) in [
            (
                TaskChanges {
                    duration: Some("abc".into()),
                    name: Some("other".into()),
                    ..TaskChanges::default()
                },
                DURATION,
            ),
            (
                TaskChanges {
                    start_time: Some("tomorrow".into()),
                    ..TaskChanges::default()
                },
                START_TIME,
            ),
            (
                TaskChanges {
                    status: Some("bogus".into()),
                    ..TaskChanges::default()
                },
                STATUS,
            ),
        ] {
            match edit(&app, &project, &task, &changes, false) {
                Err(IterError::InvalidField { field: f, .. }) => assert_eq!(f, field),
                other => panic!("{field}: {:?}", other.map(|s| s.changed)),
            }
        }
        let set = TaskChanges {
            duration: Some("1:30".into()),
            github_issue: Some("42".into()),
            ..TaskChanges::default()
        };
        let dry = edit(&app, &project, &task, &set, true).unwrap();
        assert_eq!(dry.changed, [DURATION, GITHUB_ISSUE]);
        let stored: Task = app.db.get(task.id()).unwrap().unwrap();
        assert_eq!(stored.duration, None, "a dry run wrote");
        edit(&app, &project, &stored, &set, false).unwrap();
        let stored: Task = app.db.get(task.id()).unwrap().unwrap();
        assert_eq!(
            (stored.duration.map(|d| d.minutes()), stored.github_issue),
            (Some(90), Some(42))
        );
        assert!(
            edit(&app, &project, &stored, &set, false)
                .unwrap()
                .unchanged()
        );
        let clear = TaskChanges {
            duration: Some("none".into()),
            github_issue: Some("none".into()),
            ..TaskChanges::default()
        };
        edit(&app, &project, &stored, &clear, false).unwrap();
        let stored: Task = app.db.get(task.id()).unwrap().unwrap();
        assert_eq!((stored.duration, stored.github_issue), (None, None));
    }

    /// Task 184 R9: a title the project has is refused, naming its id, unless `duplicate`.
    #[test]
    fn a_repeated_title_is_refused_unless_a_duplicate_is_asked_for() {
        let (app, project) = seed();
        let first = create(&app, &project, "t", "", &[], TaskStatus::Queue).unwrap();
        let again = TaskChanges {
            name: Some("t".into()),
            ..TaskChanges::default()
        };
        let refused = create_with(&app, &project, &again, false, false)
            .err()
            .expect("a second 't'");
        assert!(
            refused.to_string().contains(&format!("#{}", first.id())),
            "{refused}"
        );
        assert!(
            create_with(&app, &project, &again, true, true)
                .unwrap()
                .id
                .is_none()
        );
        assert!(
            create_with(&app, &project, &again, true, false)
                .unwrap()
                .id
                .is_some()
        );
        assert_eq!(app.db.tasks_titled(project.id(), "t").unwrap().len(), 2);
    }

    #[test]
    fn the_list_is_narrowed_by_project_and_state() {
        let (app, project) = seed();
        create(&app, &project, "one", "", &[], TaskStatus::Queue).unwrap();
        create(&app, &project, "two", "", &[], TaskStatus::Done).unwrap();
        let runner = FakeRunner::default();
        let mux = TmuxClient::new(&runner, false);
        assert_eq!(list(&app.db, &mux, None, &[]).unwrap().len(), 2);
        let done = list(&app.db, &mux, Some("proj"), &[TaskState::Done]).unwrap();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].title, "two");
        assert!(list(&app.db, &mux, Some("nosuch"), &[]).unwrap().is_empty());
    }

    #[test]
    fn done_stores_the_status_and_says_what_it_did() {
        let (app, project) = seed();
        let task = create(&app, &project, "t", "", &[], TaskStatus::Wip).unwrap();
        let runner = FakeRunner::default();
        let mux = TmuxClient::new(&runner, false);
        let done = done(&app, &mux, &project, &task, &Finish::DISCARD).unwrap();
        assert_eq!(done.label, task.label(&project).to_string());
        let stored: Task = app.db.get(task.id()).unwrap().unwrap();
        assert_eq!(stored.status, TaskStatus::Done);
    }

    /// R1 of task 241: one core function bridges a task that became done (and runs the ingest
    /// trigger), so the web form and `task pull` can call what `task done` calls.
    #[test]
    fn on_done_bridges_the_notes_of_a_task_into_todays_note() {
        let notes = fixtures::scratch("task-on-done");
        let app = App::with_db(fixtures::db());
        let mut project = fixtures::project("proj");
        project.notes_path = notes.display().to_string();
        let id = app.db.insert(&project).unwrap();
        let project: Project = app.db.get(id).unwrap().unwrap();
        let task = create(&app, &project, "Fix it", "", &[], TaskStatus::Done).unwrap();
        let dir = taskdir::of(&app.db, &project, &task).unwrap();
        dir.ensure().unwrap();
        std::fs::write(dir.notes_dir().join("thought.md"), "Maybe per route.\n").unwrap();

        let finished = on_done(&app, &project, &task);
        assert_eq!(finished.bridged, Ok(1));
        assert!(matches!(finished.ingest, Auto::Idle));
        let today = chrono::Local::now().date_naive();
        let text = std::fs::read_to_string(notes.join(format!("{}.md", today.format("%Y-%m-%d"))))
            .unwrap();
        assert!(
            text.contains(&format!("## Task: Fix it #{}", task.id())),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&notes);
    }
}
