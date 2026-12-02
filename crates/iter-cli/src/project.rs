//! `iter project`, plus `iter init`, `iter new` and `iter clone`, which also create a project, all through [`create_project_interactively`] (one validation).

use crate::Run;
use crate::args::{ProjectCommand, ReportOpts};
use crate::editor::{buffer_from_arg, edited, print_buffer};
use crate::entity::update;
use crate::output::{list_names, report_header};
use iter_core::agent::orchestrator::{
    Asked, NOT_RUNNING, Orchestrator, WAIT_FOR_ANSWER, ask, claude_program, next_event,
    poll_interval,
};
use iter_core::app::App;
use iter_core::config::config;
use iter_core::db::Db;
use iter_core::db::Table;
use iter_core::error::Result;
use iter_core::locate::{current_task, project_or_current};
use iter_core::models::{Board, Named, Organization, Project};
use iter_core::reporting::{ProjectInfo, print_report, task_reports};
use iter_core::tmux::{Multiplexer, TmuxClient};
use iter_core::workspace::teardown;
use iter_core::{git, scaffold};

/// The one way a project is created: opens `template` in the editor, validates, lets `populate` make the directory the edited `base_path` names, and only then inserts the row;
/// so no project names a directory that was never made, and none is made for a `base_path` the user changed. `cloned_from` only names the origin in the message.
fn create_project_interactively(
    db: &Db,
    template: &Project,
    cloned_from: Option<&str>,
    populate: impl FnOnce(&str) -> Result<()>,
) -> Result<()> {
    edited(template, Project::KIND, "created", |mut project| {
        scaffold::absolutise_base_path(&mut project)?;
        project.validate()?;
        populate(&project.base_path)?;
        db.insert(&project)?;
        Ok(match cloned_from {
            Some(source) => format!(
                "created project '{}' (cloned from '{source}')",
                project.name
            ),
            None => format!("created project '{}'", project.name),
        })
    })
}

/// A blank project template seeded with `organization`'s defaults when one was named.
fn new_project_template(db: &Db, organization: Option<&str>) -> Result<Project> {
    let organization = match organization {
        Some(name) => Some(db.resolve::<Organization>(name)?),
        None => None,
    };
    Ok(Project::template_in(
        &config().project,
        organization.as_ref(),
    ))
}

pub(crate) fn init_cmd(app: &App, organization: Option<&str>) -> Result<()> {
    let db = &app.db;
    let base_path = scaffold::absolute_path(".")?;
    let mut template = new_project_template(db, organization)?;
    // Detected from disk, so it wins over an inherited default: an
    // organization saying "github" can't make a non-repo into one.
    template.github = git::is_git_repo(&base_path);
    template.base_path = base_path;
    create_project_interactively(db, &template, None, |_| Ok(()))
}

pub(crate) fn new_cmd(app: &App, path: &str, organization: Option<&str>) -> Result<()> {
    let db = &app.db;
    let base_path = scaffold::absolute_path(path)?;

    let mut template = new_project_template(db, organization)?;
    template.name = scaffold::dir_name(&base_path);
    template.github = git::is_git_repo(&base_path);
    template.base_path = base_path;

    // the directory is made from what comes back from the editor, not from the argument; quitting without saving leaves nothing to clean up
    create_project_interactively(db, &template, None, |dest| {
        Ok(std::fs::create_dir_all(dest)?)
    })
}

/// `iter clone <source>`: clones a local project as a template when `source` names one, else clones `source` as a git remote or local repo.
/// The clone stays on that project's board unless `--board` or `--no-board` says otherwise.
pub(crate) fn clone_cmd(
    app: &App,
    source: &str,
    organization: Option<&str>,
    board: Option<&str>,
    no_board: bool,
) -> Result<()> {
    let db = &app.db;
    match db.find_by_name::<Project>(source)? {
        // pre-fill from the source, name included so the user must change it; `base_path` is left blank. Its tasks and sessions are never touched
        Some(source_project) => {
            let mut template = source_project.clone();
            template.id = None;
            template.base_path = String::new();
            // cloning keeps the source's settings: `--organization` only moves the copy, it does not re-seed defaults
            if let Some(name) = organization {
                template.organization_id = db.resolve::<Organization>(name)?.id;
            }
            template.board_id = chosen_board(db, board, no_board, source_project.board_id)?;
            let files_from = source_project.base_path.clone();
            create_project_interactively(db, &template, Some(&source_project.name), |dest| {
                scaffold::copy_template(
                    std::path::Path::new(&files_from),
                    std::path::Path::new(dest),
                )
            })
        }
        // `git clone` creates the destination directory itself.
        None => {
            let mut template = new_project_template(db, organization)?;
            template.github = true; // it is a repo, by construction
            template.board_id = chosen_board(db, board, no_board, None)?;
            create_project_interactively(db, &template, Some(source), |dest| {
                git::clone_repo(source, dest)
            })
        }
    }
}

fn chosen_board(
    db: &Db,
    board: Option<&str>,
    no_board: bool,
    current: Option<i64>,
) -> Result<Option<i64>> {
    Ok(match (board, no_board) {
        (Some(name), _) => db.resolve::<Board>(name)?.id,
        (None, true) => None,
        (None, false) => current,
    })
}

impl Run for ProjectCommand {
    fn run(&self, app: &App) -> Result<()> {
        match self {
            Self::New {
                organization,
                board,
                from_file,
            } => {
                buffer_from_arg(from_file.as_deref())?;
                project_new(app, organization.as_deref(), board.as_deref())
            }
            Self::Edit {
                name,
                organization,
                board,
                no_board,
                from_file,
                print,
            } => {
                if *print {
                    return print_buffer(&project_or_current(&app.db, name.name())?);
                }
                buffer_from_arg(from_file.as_deref())?;
                project_edit(
                    app,
                    name.name(),
                    organization.as_deref(),
                    board.as_deref(),
                    *no_board,
                )
            }
            Self::Delete { name } => project_delete(app, &TmuxClient::system(), name.name()),
            Self::Info { name, report } => project_info(app, name.name(), report),
            Self::List => project_list(app),
            Self::Orchestrate {
                name,
                wait,
                timeout,
            } => match wait {
                true => orchestrate_wait(app, name.name(), *timeout),
                false => orchestrate(app, name.name()),
            },
            Self::Ask { project, message } => project_ask(app, project.as_deref(), message),
        }
    }
}

fn project_new(app: &App, organization: Option<&str>, board: Option<&str>) -> Result<()> {
    let db = &app.db;
    let mut template = new_project_template(db, organization)?;
    if let Some(name) = board {
        template.board_id = db.resolve::<Board>(name)?.id;
    }
    create_project_interactively(db, &template, None, |_| Ok(()))
}

fn project_edit(
    app: &App,
    name: Option<&str>,
    organization: Option<&str>,
    board: Option<&str>,
    no_board: bool,
) -> Result<()> {
    let db = &app.db;
    let stored = project_or_current(db, name)?;
    let mut existing = stored.clone();
    // `--organization` moves the project; without it membership is carried through
    if let Some(name) = organization {
        existing.organization_id = db.resolve::<Organization>(name)?.id;
    }
    // likewise the board; `--no-board` is the one way to leave it
    existing.board_id = chosen_board(db, board, no_board, existing.board_id)?;
    // neither is in the buffer, so a move is saved even if the buffer is untouched
    let moved =
        (existing.organization_id, existing.board_id) != (stored.organization_id, stored.board_id);
    update(db, &existing, moved, scaffold::absolutise_base_path)
}

fn project_delete(app: &App, mux: &dyn Multiplexer, name: Option<&str>) -> Result<()> {
    let db = &app.db;
    let project = project_or_current(db, name)?;
    let project_id = project.id();

    let session_configs = db.session_configs_for_project(project_id)?;

    // delete the row before tearing down tmux/worktrees: from inside one of those sessions `kill-session` takes this pane down too
    db.delete::<Project>(project_id)?;

    let tmux_sessions: Vec<&str> = session_configs
        .iter()
        .filter_map(|session_config| teardown(db, &project, session_config))
        .collect();
    println!("deleted project '{}'", project.name);

    // killing goes last for the same reason: the first `kill-session` would take this process with it and strand later worktrees
    for name in tmux_sessions {
        mux.kill_session(name);
    }
    Ok(())
}

fn project_info(app: &App, name: Option<&str>, opts: &ReportOpts) -> Result<()> {
    let db = &app.db;
    let project = project_or_current(db, name)?;
    let project_id = project.id();
    let now = app.now;
    let range = opts.range(now)?;

    let (tasks, sessions) = task_reports(db, project_id, range, now)?;
    let info = ProjectInfo {
        header: report_header(
            (project.name.clone(), &project.description),
            &project,
            range,
            &sessions,
            now,
        )?,
        tasks,
    };
    print_report(&info, opts.format)
}

/// `iter project orchestrate`: starts claude as the project's orchestrator, under a new session
/// id kept in its folder so side questions can fork it.
fn orchestrate(app: &App, name: Option<&str>) -> Result<()> {
    let db = &app.db;
    let project = project_or_current(db, name)?;
    let tmux = TmuxClient::system();
    let prompt =
        iter_core::agent::task_prompt::project_prompt(app, &tmux, &project, "orchestrate")?;
    let orchestrator = Orchestrator::of(db, &project)?;
    let session = orchestrator.begin()?;
    // claude starts only once its pid is in the session file: the shell waits for the second
    // line, then becomes claude (`exec`, so the pid is the same).
    let mut command = std::process::Command::new("sh");
    command
        .args([
            "-c",
            "until [ \"$(wc -l < \"$0\")\" -ge 2 ]; do sleep 0.01; done; exec \"$@\"",
        ])
        .arg(orchestrator.session_path())
        .arg(claude_program())
        .args(["--session-id", &session, &prompt]);
    if std::path::Path::new(&project.base_path).is_dir() {
        command.current_dir(&project.base_path);
    }
    let spawned = command.spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(source) => {
            orchestrator.end();
            return Err(iter_core::error::IterError::Spawn {
                tool: "claude",
                source,
            });
        }
    };
    orchestrator.running(&session, child.id())?;
    let status = child.wait();
    orchestrator.end();
    let status = status.map_err(|source| iter_core::error::IterError::Spawn {
        tool: "claude",
        source,
    })?;
    match status.success() {
        true => Ok(()),
        false => Err(iter_core::error::failed(format!(
            "claude ended with {status}"
        ))),
    }
}

/// `iter project orchestrate --wait`: the next event, one line.
fn orchestrate_wait(app: &App, name: Option<&str>, timeout: u64) -> Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout);
    let db = &app.db;
    let project = project_or_current(db, name)?;
    let orchestrator = Orchestrator::of(db, &project)?;
    let tmux = TmuxClient::system();
    loop {
        if let Some(line) = next_event(db, &tmux, &project, &orchestrator)? {
            println!("{line}");
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            println!("timeout");
            return Ok(());
        }
        std::thread::sleep(poll_interval());
    }
}

/// `iter project ask`: the orchestrator's answer, or the order to end the turn.
fn project_ask(app: &App, project: Option<&str>, question: &str) -> Result<()> {
    let db = &app.db;
    let (project, task) = match project {
        Some(name) => (
            db.resolve::<Project>(name)?,
            current_task(db).ok().map(|(_, task)| task),
        ),
        None => {
            let (project, task) = current_task(db)?;
            (project, Some(task))
        }
    };
    let Some(task) = task else {
        return Err(iter_core::error::failed(
            "`iter project ask` is for a task's session: no task is asking (no ITER_TASK)",
        ));
    };
    let asker = task.label(&project).to_string();
    let id = task.id();
    let orchestrator = Orchestrator::of(db, &project)?;
    match ask(&orchestrator, &project.base_path, id, &asker, question)? {
        Asked::Answer(said) => println!("{said}"),
        Asked::Queued(_) => println!("{WAIT_FOR_ANSWER}"),
        Asked::NotRunning => println!("{NOT_RUNNING}"),
    }
    Ok(())
}

fn project_list(app: &App) -> Result<()> {
    list_names::<Project>(&app.db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::fixtures;
    use iter_core::models::{SessionConfig, Task};
    use iter_core::process::fake::FakeRunner;

    #[test]
    fn deleting_a_project_removes_the_row_then_kills_its_tmux_sessions() {
        let app = App::with_db(fixtures::db());
        let project_id = app.db.insert(&fixtures::project("proj")).unwrap();
        let task_id = app.db.insert(&fixtures::task(project_id, "t")).unwrap();
        app.db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: Some("proj-t".into()),
                github_branch: None,
                worktree_path: None,
            })
            .unwrap();
        let runner = FakeRunner::default();
        project_delete(&app, &TmuxClient::new(&runner, false), Some("proj")).unwrap();
        assert!(app.db.get::<Project>(project_id).unwrap().is_none());
        assert!(app.db.get::<Task>(task_id).unwrap().is_none());
        assert_eq!(runner.calls(), ["tmux kill-session -t =proj-t"]);
    }
}
