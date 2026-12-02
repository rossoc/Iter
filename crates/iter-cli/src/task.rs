//! `iter task` -- the CRUD and reporting half. The GitHub sync half is
//! [`super::sync`].

use crate::args::{ReportOpts, TaskCommand};
use crate::editor::{buffer_from_arg, edit_in_editor, edited, print_buffer, read_arg, unchanged};
use crate::ingest::say_auto;
use crate::output::{Format, emit, errors_as_json, print_yaml, report_header};
use crate::sync::{task_pull, task_push};
use crate::{Run, agent, solve};
use iter_core::agent::task::{self, Saved, TaskChanges};
use iter_core::app::App;
use iter_core::config::config;
use iter_core::db::{Db, Table};
use iter_core::error::{IterError, Result};
use iter_core::git;
use iter_core::github::{self, GhCli, IssueTracker};
use iter_core::locate::{project_or_current, require_git_repo, require_github, task_or_current};
use iter_core::models::require_name;
use iter_core::models::{Project, SessionConfig, Task, TaskEdit, TaskLabel, TaskState};
use iter_core::reporting::{TaskInfo, WeekdayReport, print_report, session_rows, weekday_averages};
use iter_core::tmux::{Multiplexer, TmuxClient};
use iter_core::workspace::teardown_and_kill;

/// Bare `iter task` (unfinished work across projects) is handled in `run::run`: no `TaskCommand` variant expresses it.
impl Run for TaskCommand {
    fn run(&self, app: &App) -> Result<()> {
        match self {
            Self::New {
                project,
                issue,
                name,
                description,
                description_file,
                tags,
                status,
                start_time,
                duration,
                branch_prefix,
                duplicate,
                from_file,
                dry_run,
                format,
            } => {
                let out = Out::new(*format, *dry_run);
                match name {
                    Some(name) => {
                        let description = match description {
                            Some(d) => d.clone(),
                            None => match description_file {
                                Some(path) => read_arg("--description-file", path)?,
                                None => piped_text()?,
                            },
                        };
                        let changes = TaskChanges {
                            name: Some(name.clone()),
                            description: Some(description),
                            status: status.clone(),
                            start_time: start_time.clone(),
                            duration: duration.clone(),
                            branch_prefix: branch_prefix.clone(),
                            tags: tags.clone(),
                            ..TaskChanges::default()
                        };
                        task_named(app, project.as_deref(), &changes, *duplicate, out)
                    }
                    None => {
                        buffer_from_arg(from_file.as_deref())?;
                        task_new(app, project.as_deref(), *issue, out)
                    }
                }
            }
            Self::Edit {
                task,
                name,
                description,
                description_file,
                status,
                start_time,
                duration,
                branch_prefix,
                issue,
                tags,
                untags,
                from_file,
                dry_run,
                format,
                print,
            } => {
                if *print {
                    return task_print(app, task.name());
                }
                let out = Out::new(*format, *dry_run);
                let description = match (description, description_file) {
                    (Some(d), _) => Some(d.clone()),
                    (None, Some(path)) => Some(read_arg("--description-file", path)?),
                    (None, None) => None,
                };
                let changes = TaskChanges {
                    name: name.clone(),
                    description,
                    status: status.clone(),
                    start_time: start_time.clone(),
                    duration: duration.clone(),
                    branch_prefix: branch_prefix.clone(),
                    github_issue: issue.clone(),
                    tags: tags.clone(),
                    untags: untags.clone(),
                };
                match changes.is_empty() {
                    true => {
                        buffer_from_arg(from_file.as_deref())?;
                        task_edit(app, task.name(), out)
                    }
                    false => task_edit_fields(app, task.name(), &changes, out),
                }
            }
            Self::Delete { task } => task_delete(app, &TmuxClient::system(), task.name()),
            Self::Info { task, report } => task_info(app, task.name(), report),
            Self::List {
                project,
                status,
                format,
                template,
            } => {
                let states = match status {
                    Some(s) => vec![
                        TaskState::parse(s)
                            .ok_or_else(|| IterError::InvalidStatus(s.to_string()))?,
                    ],
                    None => Vec::new(),
                };
                match template {
                    Some(template) => {
                        let lines = task_lines(
                            app,
                            &TmuxClient::system(),
                            project.as_deref(),
                            &states,
                            template,
                        )?;
                        lines.iter().for_each(|line| println!("{line}"));
                        Ok(())
                    }
                    None => task_list_as(app, project.as_deref(), &states, *format),
                }
            }
            Self::Plan(a) => agent::plan(app, a),
            Self::Prompt(a) => agent::prompt_cmd(app, a),
            Self::Solve(a) if a.subagent => solve::subagent(app, a),
            Self::Solve(a) => solve::solve(app, a),
            Self::Runs(a) => solve::runs(app, a),
            Self::RunWorker {
                task_id,
                run,
                extra,
            } => iter_core::agent::solve::worker(app, *task_id, *run, extra),
            Self::Done { task, save } => task_done(app, &TmuxClient::system(), task.name(), *save),
            Self::Pull(a) => task_pull(
                app,
                &GhCli::system(),
                a.project.as_deref(),
                a.task.as_deref(),
                a.body,
            ),
            Self::Push(a) => task_push(
                app,
                &GhCli::system(),
                a.project.as_deref(),
                a.task.as_deref(),
                a.body,
            ),
            Self::Weekday { task } => task_weekday(app, task.name()),
        }
    }
}

/// How `task new` and `task edit` answer: the format asked for, and whether only to say what would
/// be saved.
#[derive(Clone, Copy)]
struct Out {
    format: Format,
    dry_run: bool,
}

impl Out {
    /// Asked for JSON, an error is JSON too, from here on.
    fn new(format: Format, dry_run: bool) -> Out {
        if format == Format::Json {
            errors_as_json();
        }
        Out { format, dry_run }
    }

    /// The editor's way as it always was: a line said, nothing to show of what was saved.
    fn plain(self) -> bool {
        self.format == Format::Text && !self.dry_run
    }
}

/// What a field of `saved` is now, as the flag takes it.
fn shown(saved: &Saved, field: &str) -> String {
    let row = &saved.row;
    match field {
        task::NAME => row.name.clone(),
        task::DESCRIPTION => format!("{} lines", row.description.lines().count()),
        task::STATUS => row.status.as_str().to_string(),
        task::START_TIME => none_or(row.start_text()),
        task::DURATION => none_or(row.duration_text()),
        task::BRANCH_PREFIX => row.branch_prefix.clone(),
        task::GITHUB_ISSUE => row.github_issue.map_or("none".into(), |n| n.to_string()),
        task::TAGS => saved.tags.join(", "),
        task::PROJECT => saved.project.clone(),
        _ => String::new(),
    }
}

fn none_or(text: String) -> String {
    match text.is_empty() {
        true => "none".into(),
        false => text,
    }
}

/// Says what a create or an edit saved (`done`: "created"), or would save (`would`: "create"),
/// in the format asked for. Nothing changed is the no-change line (or the JSON with `changed`
/// empty) and [`IterError::Unchanged`] (exit 2).
fn say_saved(saved: &Saved, done: &str, would: &str, out: Out) -> Result<()> {
    if saved.unchanged() && out.format == Format::Text {
        return unchanged("task", done);
    }
    emit(out.format, saved, || match saved.dry_run {
        true => {
            let mut text = format!("would {would} task '{}'", saved.task);
            for field in &saved.changed {
                text.push_str(&format!("\n  {field}: {}", shown(saved, field)));
            }
            text
        }
        false => format!("{done} task '{}'", saved.task),
    })?;
    match saved.unchanged() {
        true => Err(IterError::Unchanged),
        false => Ok(()),
    }
}

fn task_new(app: &App, project_name: Option<&str>, issue: Option<i64>, out: Out) -> Result<()> {
    let db = &app.db;
    let project = project_or_current(db, project_name)?;

    let mut template = Task::for_project(&project, config().task.status);
    if let Some(issue_number) = issue {
        require_github(&project)?;
        let issue = GhCli::system().fetch(&project.base_path, issue_number)?;
        template.name = issue.title;
        template.description = issue.body;
        template.github_issue = Some(issue.number);
        // a task opened from an already closed issue starts `done`, like `iter task pull`, so the next `push` does not reopen it
        template.status = github::status_for_issue_state(template.status, issue.state);
    }

    let template = TaskEdit {
        task: template,
        tags: Vec::new(),
        project: project.name.clone(),
    };
    if out.plain() {
        return edited(&template, "task", "created", |edit| {
            save_new_task(db, &project, edit)
        });
    }
    let blank = Task::for_project(&project, config().task.status);
    let Some(edit) = edit_in_editor(&template)? else {
        let nothing = Saved::of(&project, (&blank, &[]), &blank, &[], out.dry_run);
        return say_saved(&nothing, "created", "create", out);
    };
    let saved = match out.dry_run {
        true => {
            let target = chosen_project(db, &project, &edit.project)?;
            db.checked_tag_ids(&edit.task, &edit.tags)?;
            let mut task = edit.task;
            (task.id, task.project_id) = (None, target.id());
            Saved::of(&target, (&blank, &[]), &task, &edit.tags, true)
        }
        false => {
            let tags = edit.tags.clone();
            let (task, target) = insert_new_task(db, &project, edit)?;
            Saved::of(&target, (&blank, &[]), &task, &tags, false)
        }
    };
    say_saved(&saved, "created", "create", out)
}

/// Writes the task saved from `iter task new`'s buffer and says what was made. The inserted id is
/// set on the task before it is labelled, since a label names the task by its id.
fn save_new_task(db: &Db, opened: &Project, edit: TaskEdit) -> Result<String> {
    let (task, project) = insert_new_task(db, opened, edit)?;
    Ok(format!("created task '{}'", task.label(&project)))
}

/// [`save_new_task`]'s write: the task as stored (with its id) and the project it went to.
fn insert_new_task(db: &Db, opened: &Project, mut edit: TaskEdit) -> Result<(Task, Project)> {
    let tag_ids = db.checked_tag_ids(&edit.task, &edit.tags)?;
    let project = chosen_project(db, opened, &edit.project)?;
    edit.task.project_id = project.id();
    let id = db.save_task(None, &edit.task, &tag_ids)?;
    edit.task.id = Some(id);
    Ok((edit.task, project))
}

/// `iter task new --name`: the task made at once, no editor (an agent's way, or a script's), from
/// the fields given; a title the project already has is refused unless `duplicate`.
fn task_named(
    app: &App,
    project_name: Option<&str>,
    changes: &TaskChanges,
    duplicate: bool,
    out: Out,
) -> Result<()> {
    require_name("task", changes.name.as_deref().unwrap_or(""))?;
    let project = project_or_current(&app.db, project_name)?;
    let saved = task::create_with(app, &project, changes, duplicate, out.dry_run)?;
    say_saved(&saved, "created", "create", out)
}

/// Standard input when it is not a terminal (an agent's or a pipe's), else nothing.
fn piped_text() -> Result<String> {
    use std::io::{IsTerminal, Read};
    let mut stdin = std::io::stdin();
    let mut text = String::new();
    if !stdin.is_terminal() {
        stdin.read_to_string(&mut text)?;
    }
    Ok(text)
}

/// `iter task edit` with field flags: only those fields change, no editor.
fn task_edit_fields(
    app: &App,
    task_ref: Option<&str>,
    changes: &TaskChanges,
    out: Out,
) -> Result<()> {
    let (project, existing) = task_or_current(&app.db, task_ref)?;
    let saved = task::edit(app, &project, &existing, changes, out.dry_run)?;
    if let (Some(finished), Format::Text) = (&saved.finished, out.format) {
        say_finished(&project, "the task", &finished.bridged, &finished.ingest);
    }
    say_saved(&saved, "updated", "update", out)
}

/// The project named in the edited buffer; empty or unchanged means the
/// one the task was opened with.
fn chosen_project(db: &Db, current: &Project, typed: &str) -> Result<Project> {
    match typed.trim() {
        "" => Ok(current.clone()),
        name if name == current.name => Ok(current.clone()),
        name => db.resolve::<Project>(name),
    }
}

/// The buffer `iter task edit` opens on `existing`: the task, its tags and its project.
fn edit_template(db: &Db, project: &Project, existing: &Task) -> Result<TaskEdit> {
    let tags = db.tags_for_task(existing.id())?;
    Ok(TaskEdit {
        task: existing.clone(),
        tags: tags.into_iter().map(|t| t.name).collect(),
        project: project.name.clone(),
    })
}

/// `iter task edit --print`: the buffer the editor would open, for `--from-file` to take back.
fn task_print(app: &App, task_ref: Option<&str>) -> Result<()> {
    let (project, existing) = task_or_current(&app.db, task_ref)?;
    print_buffer(&edit_template(&app.db, &project, &existing)?)
}

/// `iter task edit` without field flags: the editor's buffer (or `--from-file`'s) is saved. A save
/// that makes the task done brings its notes into today's note, as the flag path does; nothing
/// saved is the flag path's no-change answer, in the format asked for.
fn task_edit(app: &App, task_ref: Option<&str>, out: Out) -> Result<()> {
    let db = &app.db;
    let (project, existing) = task_or_current(db, task_ref)?;
    let id = existing.id();
    let template = edit_template(db, &project, &existing)?;
    let tags = &template.tags;
    let Some(edit) = edit_in_editor(&template)? else {
        let nothing = Saved::of(&project, (&existing, tags), &existing, tags, out.dry_run);
        return say_saved(&nothing, "updated", "update", out);
    };
    let target = chosen_project(db, &project, &edit.project)?;
    let mut after = edit.task.clone();
    (after.id, after.project_id) = (Some(id), target.id());
    let mut saved = Saved::of(&target, (&existing, tags), &after, &edit.tags, out.dry_run);
    if out.dry_run {
        db.checked_tag_ids(&edit.task, &edit.tags)?;
        return say_saved(&saved, "updated", "update", out);
    }
    let (stored, target) = save_edited_task(db, id, &project, edit)?;
    saved.finished = task::finished(app, &target, &existing, &stored);
    if let (Some(finished), Format::Text) = (&saved.finished, out.format) {
        say_finished(&target, "the task", &finished.bridged, &finished.ingest);
    }
    if out.plain() {
        // the editor's own line: a buffer saved changed counts as an update even when no field
        // `changed` lists differs (`matrix_placed`, say)
        println!("updated task '{}'", stored.label(&target));
        return Ok(());
    }
    say_saved(&saved, "updated", "update", out)
}

/// Writes the task saved from `iter task edit`'s buffer, row and tags in one transaction, and
/// returns it as stored with the project it is in. A move to another project is part of that
/// transaction, as on the web: `move_task` only points the task at the new project, and
/// `save_task` writes it.
fn save_edited_task(
    db: &Db,
    id: i64,
    opened: &Project,
    mut edit: TaskEdit,
) -> Result<(Task, Project)> {
    let tag_ids = db.checked_tag_ids(&edit.task, &edit.tags)?;
    let target = chosen_project(db, opened, &edit.project)?;
    db.move_task(id, &mut edit.task, opened, &target)?;
    db.save_task(Some(id), &edit.task, &tag_ids)?;
    edit.task.id = Some(id);
    Ok((edit.task, target))
}

fn task_delete(app: &App, mux: &dyn Multiplexer, task_ref: Option<&str>) -> Result<()> {
    let db = &app.db;
    let (project, task) = task_or_current(db, task_ref)?;
    let task_id = task.id();
    let display = task.label(&project).to_string();
    let session_config = db.find_session_config_by_task(task_id)?;

    // delete the row before tearing down tmux/the worktree: from inside the task's own session `kill-session` takes this pane down too
    db.delete::<Task>(task_id)?;

    if let Some(session_config) = session_config {
        teardown_and_kill(db, mux, &project, &session_config);
    }
    println!("deleted task '{display}'");
    Ok(())
}

fn task_info(app: &App, task_ref: Option<&str>, opts: &ReportOpts) -> Result<()> {
    let db = &app.db;
    let (project, task) = task_or_current(db, task_ref)?;
    let now = app.now;
    let range = opts.range(now)?;
    let sessions = db.sessions_for_task_in_range(task.id(), range.from, range.to)?;

    let info = TaskInfo {
        header: report_header(
            (task.label(&project).to_string(), &task.description),
            &task,
            range,
            &sessions,
            now,
        )?,
        sessions: session_rows(&sessions, now, range.single_day().is_none()),
    };
    print_report(&info, opts.format)
}

/// The tasks (of `project_filter`, in `states` when any is given), each with its state, as text.
pub(crate) fn task_list(
    app: &App,
    project_filter: Option<&str>,
    states: &[TaskState],
) -> Result<()> {
    task_list_as(app, project_filter, states, Format::Text)
}

/// [`task_list`] in `format`.
pub(crate) fn task_list_as(
    app: &App,
    project_filter: Option<&str>,
    states: &[TaskState],
    format: Format,
) -> Result<()> {
    let listed = task::list(&app.db, &TmuxClient::system(), project_filter, states)?;
    emit(format, &listed, || {
        let width = listed.iter().map(|l| l.task.chars().count()).max();
        listed
            .iter()
            .map(|l| {
                let pad = width.unwrap_or(0) - l.task.chars().count();
                format!("{}{}  {}\n", l.task, " ".repeat(pad), l.status)
            })
            .collect()
    })
}

/// `iter task list -F <template>`: the listed tasks (as [`task_list`] filters and orders them),
/// one [`expand`]ed line each.
fn task_lines(
    app: &App,
    mux: &dyn Multiplexer,
    project_filter: Option<&str>,
    states: &[TaskState],
    template: &str,
) -> Result<Vec<String>> {
    Ok(task::list(&app.db, mux, project_filter, states)?
        .into_iter()
        .map(|listed| {
            let label = TaskLabel {
                id: listed.id,
                project: listed.project,
                title: listed.title,
            };
            expand(template, &label)
        })
        .collect())
}

/// One line of `-F`: `#S` the label, `#I` the id, `#P` the project, `#T` the title, `##` a `#`;
/// any other `#x` (and a trailing `#`) stays. One pass over the template, so a `#` the task
/// brings in is never read as a placeholder.
fn expand(template: &str, label: &TaskLabel) -> String {
    let mut line = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '#' {
            line.push(c);
            continue;
        }
        let put = match chars.peek() {
            Some('S') => label.to_string(),
            Some('I') => label.id.to_string(),
            Some('P') => label.project.clone(),
            Some('T') => label.title.clone(),
            Some('#') => "#".to_string(),
            _ => {
                line.push('#');
                continue;
            }
        };
        chars.next();
        line.push_str(&put);
    }
    line
}

fn task_done(app: &App, mux: &dyn Multiplexer, task_ref: Option<&str>, save: bool) -> Result<()> {
    let db = &app.db;
    let (project, task) = task_or_current(db, task_ref)?;
    let display = task.label(&project).to_string();

    // tearing the worktree down under an agent that is working in it would
    // take its commits with it
    task::refuse_if_running(db, &project, &task)?;

    // `--save` goes first: it can stop halfway, and a stopped merge must leave the task `wip` with its worktree, where the half-done merge waits
    if save {
        let session_config = task::session_config_of(db, &task)?
            .ok_or_else(|| IterError::NothingToSave(display.clone()))?;
        save_to_default_branch(&project, &session_config, &display)?;
    }

    let done = task::done(app, mux, &project, &task)?;
    say_finished(&project, "the task", &done.bridged, &done.ingest);
    println!("task '{}' marked done", done.label);
    Ok(())
}

/// What [`task::on_done`] did, said the same way by every command that makes a task done;
/// `whose` names the task in the bridge's lines ("the task", or its label when there are several).
pub(crate) fn say_finished(
    project: &Project,
    whose: &str,
    bridged: &std::result::Result<usize, String>,
    ingest: &iter_core::agent::ingest_job::Auto,
) {
    match bridged {
        Ok(0) => {}
        Ok(n) => println!(
            "added {n} notes of {whose} to today's note of '{}'",
            project.name
        ),
        Err(e) => eprintln!("warning: the notes of {whose} were not added to today's note: {e}"),
    }
    say_auto(project, ingest);
}

/// What `--save` does: merges the default branch into the task's worktree first (conflicts happen there), then the task's branch into the default branch (a fast-forward).
/// A stopped merge is left as git left it (conflicted files and `MERGE_HEAD` are the report); nothing is torn down or marked done; commit and re-run `--save`.
fn save_to_default_branch(
    project: &Project,
    session_config: &SessionConfig,
    display: &str,
) -> Result<()> {
    require_github(project)?;
    require_git_repo(project)?;
    let (Some(worktree), Some(branch)) = (
        session_config.worktree_path.as_deref(),
        session_config.github_branch.as_deref(),
    ) else {
        return Err(IterError::NothingToSave(display.to_string()));
    };
    let default_branch = &project.default_branch;

    // the second merge lands in whatever `base_path` has checked out, so verify that branch before the first merge, not after a merge commit exists
    if git::current_branch(&project.base_path).as_deref() != Some(default_branch.as_str()) {
        return Err(IterError::NotOnDefaultBranch {
            path: project.base_path.clone(),
            branch: default_branch.clone(),
        });
    }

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
    println!("merged '{branch}' into '{default_branch}'");
    Ok(())
}

fn task_weekday(app: &App, task_ref: Option<&str>) -> Result<()> {
    let db = &app.db;
    let (project, task) = task_or_current(db, task_ref)?;
    let now = app.now;
    let sessions = db.sessions_for_task(task.id())?;
    let report = WeekdayReport {
        name: task.label(&project).to_string(),
        weekdays: weekday_averages(&sessions, now),
    };
    print_yaml(&report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::models::{Project, TaskStatus};

    fn mux() -> TmuxClient<'static> {
        let runner: &'static iter_core::process::fake::FakeRunner = Box::leak(Box::default());
        TmuxClient::new(runner, false)
    }

    fn app() -> App {
        App::with_db(iter_core::fixtures::db())
    }

    fn seed(app: &App) -> (i64, i64) {
        let project = Project {
            tmux: false,
            auto_branch: false,
            ..iter_core::fixtures::project("proj")
        };
        let project_id = app.db.insert(&project).expect("project inserts");
        let task = Task {
            status: TaskStatus::Wip,
            ..iter_core::fixtures::task(project_id, "a task")
        };
        let task_id = app.db.insert(&task).expect("task inserts");
        (project_id, task_id)
    }

    /// `iter task new` saves an unsaved task (no id) and labels it by the id the insert assigned,
    /// rather than panicking on the missing id.
    #[test]
    fn a_new_task_from_the_editor_is_labelled_by_its_assigned_id() {
        let app = app();
        let project = Project {
            tmux: false,
            auto_branch: false,
            ..iter_core::fixtures::project("proj")
        };
        let project_id = app.db.insert(&project).expect("project inserts");
        let project: Project = app
            .db
            .get(project_id)
            .expect("reload")
            .expect("project exists");
        let edit = TaskEdit {
            task: iter_core::fixtures::task(project_id, "fresh"),
            tags: Vec::new(),
            project: project.name.clone(),
        };
        assert_eq!(edit.task.id, None, "a template task has no id yet");

        let message = save_new_task(&app.db, &project, edit).expect("task saves");

        let id = app
            .db
            .list::<Task>()
            .expect("list")
            .into_iter()
            .find(|t| t.name == "fresh")
            .expect("task stored")
            .id();
        assert!(message.contains(&format!("#{id}")), "{message}");
    }

    /// Task 174 R1/R4: the editor's saves write the task and its tags in one transaction, so a
    /// failing tag step leaves neither a new task row nor a changed one.
    #[test]
    fn an_editor_save_that_fails_at_its_tags_writes_nothing() {
        let app = app();
        let (project_id, task_id) = seed(&app);
        let project: Project = app.db.get(project_id).expect("reload").expect("project");
        app.db.fail_task_tag_writes();
        let urgent = vec!["Urgent".to_string()];

        let new = TaskEdit {
            task: iter_core::fixtures::task(project_id, "fresh"),
            tags: urgent.clone(),
            project: project.name.clone(),
        };
        save_new_task(&app.db, &project, new).expect_err("the tag step fails");
        let names: Vec<String> = app
            .db
            .tasks_for_project(project_id)
            .expect("rows")
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, ["a task"], "no half-saved new task");

        let mut task: Task = app.db.get(task_id).expect("reload").expect("task");
        task.name = "renamed".into();
        let edit = TaskEdit {
            task,
            tags: urgent,
            project: project.name.clone(),
        };
        save_edited_task(&app.db, task_id, &project, edit).expect_err("the tag step fails");
        let task: Task = app.db.get(task_id).expect("reload").expect("task");
        assert_eq!(task.name, "a task", "the edit is not half-saved");
    }

    /// Task 428 R1: moving a task to another project is part of the save's transaction, so a
    /// save that fails at its tags leaves the task in its old project.
    #[test]
    fn an_editor_move_that_fails_at_its_tags_leaves_the_old_project() {
        let app = app();
        let (project_id, task_id) = seed(&app);
        let project: Project = app.db.get(project_id).expect("reload").expect("project");
        let other_id = iter_core::fixtures::add_project(&app.db, "other");
        app.db.fail_task_tag_writes();

        let task: Task = app.db.get(task_id).expect("reload").expect("task");
        let edit = TaskEdit {
            task,
            tags: vec!["Urgent".to_string()],
            project: "other".to_string(),
        };
        save_edited_task(&app.db, task_id, &project, edit).expect_err("the tag step fails");

        let task: Task = app.db.get(task_id).expect("reload").expect("task");
        assert_eq!(task.project_id, project_id, "the move is not half-saved");
        assert_ne!(task.project_id, other_id);
        assert!(
            app.db.tasks_for_project(other_id).expect("rows").is_empty(),
            "nothing landed in the other project"
        );
    }

    #[test]
    fn marking_a_task_done_closes_its_open_session_and_persists_the_status() {
        let app = app();
        let (_, task_id) = seed(&app);
        let start = iter_core::fixtures::dt("2026-09-01 09:00");
        iter_core::fixtures::add_session(&app.db, task_id, start, None);

        task_done(&app, &mux(), Some("proj/a task"), false).expect("task done succeeds");

        let task: Task = app.db.get(task_id).expect("reload").expect("task exists");
        assert_eq!(task.status, TaskStatus::Done);
        assert!(
            app.db
                .open_session_for_task(task_id)
                .expect("query")
                .is_none(),
            "the open session should have been closed"
        );
    }

    /// `--save` with no session-config merges nothing and leaves the task `wip`.
    #[test]
    fn saving_a_task_with_no_worktree_is_an_error_that_changes_nothing() {
        let app = app();
        let (_, task_id) = seed(&app);

        let error =
            task_done(&app, &mux(), Some("proj/a task"), true).expect_err("nothing to save");
        assert!(error.to_string().contains("proj/a task"), "{error}");

        let task: Task = app.db.get(task_id).expect("reload").expect("task exists");
        assert_eq!(task.status, TaskStatus::Wip);
    }

    /// R3 of task 302: with several runs working at once, `done` still refuses while any of them
    /// works, and leaves the task `wip`. The task folder is in a scratch notes folder.
    #[test]
    fn done_refuses_while_any_of_several_runs_works() {
        use iter_core::agent::{
            run::Harness,
            solve::{self, Observer, Spec},
        };
        struct Silent;
        impl Observer for Silent {}
        let app = app();
        let notes = iter_core::fixtures::scratch("cli-done-parallel");
        iter_core::fixtures::install_instructions(&notes);
        let project = Project {
            tmux: false,
            auto_branch: false,
            notes_path: notes.display().to_string(),
            ..iter_core::fixtures::project("proj")
        };
        let project_id = app.db.insert(&project).expect("project inserts");
        let task_id = app
            .db
            .insert(&Task {
                status: TaskStatus::Wip,
                ..iter_core::fixtures::task(project_id, "a task")
            })
            .expect("task inserts");
        let spec = Spec {
            agent: Harness::Claude,
            model: "haiku".into(),
            effort: "low".into(),
        };
        let name = "proj/a task";
        let (a, _) = solve::open_subagent(&app, name, "plan", &spec, &Silent).expect("run a");
        let (b, _) = solve::open_subagent(&app, name, "check", &spec, &Silent)
            .expect("run b opens beside run a");

        let refused = task_done(&app, &mux(), Some(name), false).expect_err("a and b work");
        assert!(refused.to_string().contains("still working"), "{refused}");
        solve::close(&app, name, a, iter_core::agent::run::Status::Done, "").expect("a closes");
        let refused = task_done(&app, &mux(), Some(name), false).expect_err("b still works");
        assert!(
            refused.to_string().contains(&format!("run {b} ")),
            "{refused}"
        );
        let task: Task = app.db.get(task_id).expect("reload").expect("task exists");
        assert_eq!(task.status, TaskStatus::Wip);
        let _ = std::fs::remove_dir_all(&notes);
    }

    #[test]
    fn an_unknown_task_ref_is_reported() {
        let app = app();
        seed(&app);
        let error = task_done(&app, &mux(), Some("proj/nope"), false).expect_err("no such task");
        assert!(error.to_string().contains("nope"), "{error}");
        let error =
            task_done(&app, &mux(), Some("nosuch/a task"), false).expect_err("no such project");
        assert!(error.to_string().contains("nosuch"), "{error}");
    }

    #[test]
    fn listing_narrows_by_project_and_status() {
        let app = app();
        seed(&app);
        let done = Task {
            status: TaskStatus::Done,
            ..iter_core::fixtures::task(1, "finished")
        };
        app.db.insert(&done).expect("task inserts");

        let unfinished =
            crate::complete::offered(&app.db, None, &[TaskStatus::Queue, TaskStatus::Wip])
                .expect("refs");
        assert_eq!(unfinished, [("proj/a task".to_string(), None)]);
        assert_eq!(
            crate::complete::offered(&app.db, Some("nosuch"), &[])
                .expect("refs")
                .len(),
            0
        );
        task_list(&app, Some("proj"), &[]).expect("task list succeeds");
    }

    // ---- task 367: `iter task list -F <template>` for a picker script ----

    use iter_core::models::TaskLabel;

    fn label(id: i64, project: &str, title: &str) -> TaskLabel {
        TaskLabel {
            id,
            project: project.into(),
            title: title.into(),
        }
    }

    /// R1: `#S` is the label `<project>/<title> #<id>`, `#I` the id, `#P` the project, `#T` the
    /// title, `##` a `#`; any other `#x`, and a `#` at the end, stay as they are.
    #[test]
    fn a_template_expands_every_placeholder() {
        let l = label(3, "Proj", "Title");
        for (template, line) in [
            ("local:#S", "local:Proj/Title #3"),
            ("#I|#P|#T", "3|Proj|Title"),
            ("#S\t#I", "Proj/Title #3\t3"),
            ("##", "#"),
            ("##S", "#S"),
            ("###I", "#3"),
            ("#x #q #", "#x #q #"),
            ("100% #I##", "100% 3#"),
            ("no placeholder", "no placeholder"),
            ("", ""),
            ("é#Té", "éTitleé"),
        ] {
            assert_eq!(expand(template, &l), line, "{template:?}");
        }
    }

    /// R1: what a placeholder puts in is never read again: a title holding `#T` or `#12` comes
    /// out whole (one pass over the template, not one replace per placeholder).
    #[test]
    fn a_title_with_a_hash_is_put_in_as_it_is() {
        let l = label(7, "web", "fix #T and #12");
        assert_eq!(expand("#T", &l), "fix #T and #12");
        assert_eq!(expand("#S", &l), "web/fix #T and #12 #7");
        assert_eq!(expand("#P:#T", &l), "web:fix #T and #12");
        let l = label(8, "a#Pb", "x##y");
        assert_eq!(expand("#P/#T", &l), "a#Pb/x##y");
    }

    /// The fixtures of the listing tests: in `Proj` a queued `Title`, a queued `fix #12`, a wip
    /// `busy` and a done `finished`; in `Other` a queued `elsewhere`. Ids by title.
    fn seed_picker(app: &App) -> std::collections::HashMap<&'static str, i64> {
        let mut ids = std::collections::HashMap::new();
        for (project, tasks) in [
            (
                "Proj",
                &[
                    ("Title", TaskStatus::Queue),
                    ("fix #12", TaskStatus::Queue),
                    ("busy", TaskStatus::Wip),
                    ("finished", TaskStatus::Done),
                ][..],
            ),
            ("Other", &[("elsewhere", TaskStatus::Queue)][..]),
        ] {
            let project_id = app
                .db
                .insert(&Project {
                    tmux: false,
                    auto_branch: false,
                    ..iter_core::fixtures::project(project)
                })
                .expect("project inserts");
            for (title, status) in tasks {
                let id = app
                    .db
                    .insert(&Task {
                        status: *status,
                        ..iter_core::fixtures::task(project_id, title)
                    })
                    .expect("task inserts");
                ids.insert(*title, id);
            }
        }
        ids
    }

    /// R1: with a template, the listing is one expanded line per task of the filtered list, in
    /// list order: `--project Proj --status queue -F 'local:#S'` gives the two queued tasks of
    /// `Proj`, not the wip, the done or another project's.
    #[test]
    fn a_templated_listing_has_one_line_per_listed_task() {
        let app = app();
        let ids = seed_picker(&app);
        let lines = task_lines(&app, &mux(), Some("Proj"), &[TaskState::Queue], "local:#S")
            .expect("the listing");
        assert_eq!(
            lines,
            [
                format!("local:Proj/Title #{}", ids["Title"]),
                format!("local:Proj/fix #12 #{}", ids["fix #12"]),
            ]
        );
        // no project: every project's queued tasks, `Other` first as the list orders them
        let lines = task_lines(&app, &mux(), None, &[TaskState::Queue], "#I").expect("the listing");
        assert_eq!(
            lines,
            [ids["elsewhere"], ids["Title"], ids["fix #12"]].map(|id| id.to_string())
        );
        // the done one only when asked for
        let lines =
            task_lines(&app, &mux(), Some("Proj"), &[TaskState::Done], "#T").expect("the listing");
        assert_eq!(lines, ["finished"]);
    }

    /// R1: a line `#S` printed names the same task again through `locate::task`, which every
    /// TASK argument goes through, also where the title holds a `#<digits>`.
    #[test]
    fn the_label_a_template_prints_names_the_task_again() {
        let app = app();
        let ids = seed_picker(&app);
        let lines = task_lines(&app, &mux(), None, &[TaskState::Queue], "#S").expect("the listing");
        assert_eq!(lines.len(), 3, "{lines:?}");
        for line in &lines {
            let task_ref = line.parse().unwrap_or_else(|e| panic!("{line}: {e}"));
            let (project, task) = iter_core::locate::task(&app.db, &task_ref)
                .unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(task.label(&project).to_string(), *line);
        }
        let fix = lines
            .iter()
            .find(|l| l.contains("fix #12"))
            .expect("fix #12 is listed");
        let (_, task) = iter_core::locate::task(&app.db, &fix.parse().unwrap()).unwrap();
        assert_eq!(task.id(), ids["fix #12"]);
    }
}
