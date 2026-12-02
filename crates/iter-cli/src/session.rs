//! `iter session` -- setting up a task's workspace and tracking the time
//! spent in it.

use crate::Run;
use crate::args::SessionCommand;
use crate::ingest;
use iter_core::agent::ingest_job::Trigger;
use iter_core::agent::taskdir::{Asked, AskedKind};
use iter_core::app::App;
use iter_core::config::WindowConfig;
use iter_core::db::Table;
use iter_core::error::{IterError, Result};
use iter_core::locate::{self, current_task, require_git_repo, task_or_current};
use iter_core::models::{Duration, Project, SessionConfig, Task, TaskState, TaskStatus};
use iter_core::process::Runner;
use iter_core::tmux::{Multiplexer, TmuxClient};
use iter_core::workspace;
use iter_core::workspace::clock::{Closed, close_open_session, start_session};

impl Run for SessionCommand {
    fn run(&self, app: &App) -> Result<()> {
        match self {
            Self::New {
                task,
                branch,
                no_branch,
                send,
                detached,
            } => {
                let name = session_new(
                    app,
                    &TmuxClient::system(),
                    task,
                    branch.as_deref(),
                    *no_branch,
                    *send,
                    *detached,
                )?;
                // detached, stdout is only the name, for `name=$(iter session new -d …)`
                if *detached && let Some(name) = name {
                    println!("{name}");
                }
                Ok(())
            }
            Self::Start { task } => session_start(app, task.name()),
            Self::Stop { task, message } => session_stop(app, task.name(), message.as_deref()),
            Self::Elapse => session_elapse(app),
            Self::Last { task } => {
                println!("{}", session_last(app, &TmuxClient::system(), task.name())?);
                Ok(())
            }
            Self::Say { task, message } => {
                println!(
                    "{}",
                    session_say(app, &TmuxClient::system(), task.name(), message.as_deref())?
                );
                Ok(())
            }
            Self::Open { task } => {
                let inside = std::env::var_os("TMUX").is_some();
                let alacritty =
                    |command: &str| open_alacritty(&iter_core::process::SYSTEM, command);
                let opener: Option<Opener> = match on_path("alacritty") {
                    true => Some(&alacritty),
                    false => None,
                };
                println!(
                    "{}",
                    session_open(app, &TmuxClient::system(), inside, opener, task.name())?
                );
                Ok(())
            }
        }
    }
}

/// Sets up the task's session and gives back its tmux name (none with tmux off). `detached` skips
/// the attach and moves what it says to stderr, so the caller's stdout holds only the name.
fn session_new(
    app: &App,
    tmux: &dyn Multiplexer,
    task_ref: &str,
    branch_override: Option<&str>,
    no_branch: bool,
    send: bool,
    detached: bool,
) -> Result<Option<String>> {
    let say = |line: String| match detached {
        true => eprintln!("{line}"),
        false => println!("{line}"),
    };
    let db = &app.db;
    let (project, mut task) = locate::task(db, &task_ref.parse()?)?;
    let task_id = task.id();

    // an agent's workspace (`iter task solve`) has a worktree and no tmux session: give it one
    let mut adopted = None;
    if let Some(existing) = db.find_session_config_by_task(task_id)? {
        let worktree_exists = |path: &str| std::path::Path::new(path).exists();
        if project.tmux
            && existing.tmux_session_name.is_none()
            && existing
                .worktree_path
                .as_deref()
                .is_some_and(worktree_exists)
        {
            adopted = Some(existing);
        } else {
            // a restart or kill leaves a row with nothing to tear down; only a row whose tmux session and worktree are both gone is dropped
            let tmux_gone = existing
                .tmux_session_name
                .as_deref()
                .is_some_and(|name| !tmux.session_exists(name));
            let worktree_gone = !existing
                .worktree_path
                .as_deref()
                .is_some_and(worktree_exists);
            match (tmux_gone, worktree_gone, existing.id) {
                (true, true, Some(id)) => {
                    db.delete::<SessionConfig>(id)?;
                    eprintln!(
                        "note: dropped a stale session for '{task_ref}' (its tmux session and worktree are gone)"
                    );
                }
                _ => return Err(IterError::SessionAlreadyExists(task_ref.to_string())),
            }
        }
    }
    let adopt = adopted.is_some();

    let tmux_session_name = workspace::tmux_name(&project, &task);

    if project.github && !adopt {
        require_git_repo(&project)?;
    }

    if project.tmux && tmux.session_exists(&tmux_session_name) {
        return Err(IterError::TmuxSessionExists(tmux_session_name));
    }

    let mut config = match adopted {
        Some(config) => config,
        None if project.github && project.auto_branch && !no_branch => {
            workspace::open(db, &project, &task, branch_override)?
        }
        None => SessionConfig {
            id: None,
            task_id,
            tmux_session_name: None,
            github_branch: None,
            worktree_path: None,
        },
    };
    let cwd = config
        .worktree_path
        .clone()
        .unwrap_or_else(|| project.base_path.clone());

    // a fresh worktree and branch are the row's: a failure from here on takes them down again
    // (retry: "branch already exists"); an agent's workspace is only left without its session
    let undo = |config: &SessionConfig, session: Option<&str>| match adopt {
        true => session.into_iter().for_each(|name| tmux.kill_session(name)),
        false => workspace::unwind(db, tmux, &project, config, session),
    };
    if project.tmux {
        tmux.start_tracked_session(&tmux_session_name, &cwd)
            .inspect_err(|_| undo(&config, None))?;
        say(started_line(&tmux_session_name, adopt));
        config.tmux_session_name = Some(tmux_session_name);
    } else {
        say(format!(
            "session started for '{task_ref}' at {cwd} (tmux disabled for this project -- use `iter session start`/`iter session stop`)"
        ));
    }

    match config.id {
        Some(id) => db.update(id, &config),
        None => db.insert(&config).map(drop),
    }
    .inspect_err(|_| undo(&config, config.tmux_session_name.as_deref()))?;

    match adopt {
        true => workspace::start_work(db, &mut task)?,
        false => {
            task.status = TaskStatus::Wip;
            db.update(task_id, &task)?;
            ingest::auto(app, &project, &task, Trigger::TaskStart);
        }
    }

    // a marker the last session left (claude stopped, then the session closed) would make the
    // new one Awaiting before claude has said anything
    if let Ok(dir) = iter_core::agent::taskdir::of(db, &project, &task) {
        let _ = dir.set_awaiting(None);
    }
    // before claude starts in its window: its hooks tell iter when it waits for the user
    if std::path::Path::new(&cwd).is_dir()
        && let Some(warning) =
            iter_core::workspace::claude_hooks::install(std::path::Path::new(&cwd))
    {
        eprintln!("warning: the claude hooks were not installed: {warning}");
    }

    // the other windows once the row is written: the paste worker finds the task by the tmux name
    if let Some(name) = &config.tmux_session_name {
        open_windows(
            tmux,
            name,
            &cwd,
            &iter_core::config::config().session.windows,
            send,
        );
    }

    // attach last, once every row is written: the `client-attached` hook looks the session-config up by tmux name
    if !detached
        && let Some(name) = &config.tmux_session_name
        && let Err(e) = tmux.attach_session(name)
    {
        eprintln!("warning: couldn't attach to '{name}': {e}");
        eprintln!("the session is set up -- attach with: tmux attach -t '{name}'");
    }

    Ok(config.tmux_session_name)
}

/// Gives the window the session came with (a shell in `cwd`) the first entry's name and command,
/// opens the others, each named, in `cwd`, running its command, and starts a paste worker for
/// each window with `paste`. The session is already set up, so a window that will not open is
/// a warning, not a failure.
fn open_windows(
    tmux: &dyn Multiplexer,
    session: &str,
    cwd: &str,
    windows: &[WindowConfig],
    send: bool,
) {
    for (i, window) in windows.iter().enumerate() {
        let command = window.command.as_deref();
        let opened = match i {
            0 => tmux.shape_first_window(session, &window.name, command),
            _ => tmux.new_window(session, &window.name, cwd, command),
        };
        if let Err(e) = opened {
            eprintln!("warning: couldn't open the window '{}': {e}", window.name);
            continue;
        }
        if let Some(instruction) = &window.paste
            && let Err(e) = spawn_paster(session, &window.name, instruction, send)
        {
            eprintln!(
                "warning: couldn't paste the '{instruction}' prompt into '{}': {e}",
                window.name
            );
        }
    }
}

/// Starts `iter internal paste` detached, so attaching does not wait for the program to start.
#[cfg(not(test))]
fn spawn_paster(session: &str, window: &str, instruction: &str, send: bool) -> Result<()> {
    let mut command = std::process::Command::new(iter_core::process::host()?);
    command.args(["internal", "paste"]);
    if send {
        command.arg("--send");
    }
    command.args(["--", session, window, instruction]);
    iter_core::agent::exec::spawn_detached(&mut command).map(drop)
}

/// In a test the host is the test binary, which must not be started as `iter internal paste`:
/// the worker is recorded instead.
#[cfg(test)]
fn spawn_paster(session: &str, window: &str, instruction: &str, _send: bool) -> Result<()> {
    tests::PASTERS.with(|p| {
        p.borrow_mut()
            .push([session, window, instruction].map(String::from))
    });
    Ok(())
}

/// How long the paste worker waits for the window's program before giving up.
const PASTE_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
/// How often it asks what the pane runs.
const PASTE_POLL: std::time::Duration = std::time::Duration::from_millis(250);
/// How long a program that just started is given to draw its input box.
const PASTE_SETTLE: std::time::Duration = if cfg!(test) {
    std::time::Duration::ZERO
} else {
    std::time::Duration::from_millis(1500)
};

/// What a pane runs while its program has not started yet (or has exited).
const SHELLS: [&str; 10] = [
    "sh", "bash", "zsh", "fish", "dash", "ksh", "tcsh", "csh", "nu", "login",
];

/// Whether the pane runs a program other than its shell (Claude Code may show as `claude`,
/// `node` or its version number, so the shell is what is recognised).
fn program_runs(current: Option<&str>) -> bool {
    current
        .map(|c| c.trim().trim_start_matches('-'))
        .is_some_and(|c| !c.is_empty() && !SHELLS.contains(&c))
}

/// `iter internal paste`: once window `window` of `session` runs its program (a window with no
/// command is pasted into at once), puts the prompt of `instruction` for the session's task
/// (what `iter task prompt -i <instruction>` prints) in a buffer and pastes it bracketed into
/// the window, so the program shows it as typed text, unsent. Only with `send` is Enter pressed
/// after it, so the prompt starts (an orchestrator starts its sessions so): once the pane shows
/// the paste, then checked and pressed once more when lost; lost twice, the task is left waiting
/// on a question saying so (`iter session say` sends it) and the worker fails. A paste that was
/// lost (claude idle at an empty input box after Enter) is pasted again once. Each run appends
/// a line saying what came of it to `paste.log` in the task's folder (the worker's stderr goes
/// nowhere).
pub fn paste(
    app: &App,
    tmux: &dyn Multiplexer,
    session: &str,
    window: &str,
    instruction: &str,
    send: bool,
) -> Result<Outcome> {
    let db = &app.db;
    let config = db
        .find_session_config_by_tmux_name(session)?
        .ok_or_else(|| IterError::NotFound {
            kind: "session",
            name: session.to_string(),
        })?;
    let (project, task) =
        db.task_with_project(config.task_id)?
            .ok_or_else(|| IterError::NotFound {
                kind: "task",
                name: config.task_id.to_string(),
            })?;
    let target = iter_core::tmux::window_target(session, window);
    let outcome = (|| {
        let label = task.label(&project).to_string();
        let text =
            iter_core::agent::task_prompt::prompt_text(app, Some(&label), instruction, None, true)?;
        wait_for_program(tmux, &target, window, instruction)?;
        paste_and_send(app, tmux, &project, &task, &target, &text, send)
    })();
    log_paste(app, &project, &task, &target, &outcome);
    outcome
}

/// What a paste worker did, for its caller and `paste.log`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    /// Pasted, not sent (no `--send`).
    Pasted,
    /// Pasted and sent (Enter pressed once more when the first was lost).
    Sent,
    /// The first paste was lost (an empty input box after Enter), the second was sent.
    SentAgain,
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Pasted => "pasted",
            Self::Sent => "sent",
            Self::SentAgain => "pasted again: the first paste was lost, then sent",
        })
    }
}

/// Appends a line to `paste.log` in the task's folder: when, into which pane, and the outcome
/// or the error. A log that cannot be written does not fail the worker.
fn log_paste(app: &App, project: &Project, task: &Task, target: &str, outcome: &Result<Outcome>) {
    use std::io::Write;
    let what = match outcome {
        Ok(outcome) => outcome.to_string(),
        Err(e) => format!("error: {e}"),
    };
    let line = format!("{} {target}: {what}\n", app.now.format("%Y-%m-%d %H:%M:%S"));
    let Ok(dir) = iter_core::agent::taskdir::of(&app.db, project, task) else {
        return;
    };
    let _ = std::fs::create_dir_all(dir.root());
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.root().join("paste.log"))
        .and_then(|mut file| file.write_all(line.as_bytes()));
}

/// Waits until `target` (window `window`) runs its program; a window with no command is ready
/// at once.
fn wait_for_program(
    tmux: &dyn Multiplexer,
    target: &str,
    window: &str,
    instruction: &str,
) -> Result<()> {
    let has_command = iter_core::config::config()
        .session
        .windows
        .iter()
        .find(|w| w.name == window)
        .is_none_or(|w| w.command.is_some());
    if has_command {
        let deadline = std::time::Instant::now() + PASTE_WAIT;
        while !program_runs(tmux.pane_command(target).as_deref()) {
            if std::time::Instant::now() >= deadline {
                return Err(IterError::CommandFailed(format!(
                    "the program of '{target}' did not start: the '{instruction}' prompt was not pasted"
                )));
            }
            std::thread::sleep(PASTE_POLL);
        }
        std::thread::sleep(PASTE_SETTLE);
    }
    Ok(())
}

/// Pastes `text` into `target`; with `send`, sends it as [`send`] does, and pastes it once more
/// when the first paste was lost (claude idle at an empty input box after Enter: sessions 345
/// and 424 sat so). Sent at neither try, the task is left the question [`not_sent`] leaves.
fn paste_and_send(
    app: &App,
    tmux: &dyn Multiplexer,
    project: &Project,
    task: &Task,
    target: &str,
    text: &str,
    send: bool,
) -> Result<Outcome> {
    let buffer = format!("iter-paste-{}", task.id());
    if !send {
        tmux.set_buffer(&buffer, text)?;
        tmux.paste_buffer(&buffer, target)?;
        return Ok(Outcome::Pasted);
    }
    // read before the paste, so the paste can be seen landing
    let before = tmux.capture_pane(target);
    let mut entered = send_text(tmux, target, &buffer, text, before)?;
    let mut outcome = Outcome::Sent;
    if entered.pane.as_deref().is_some_and(input_box_is_empty) {
        entered = send_text(tmux, target, &buffer, text, entered.pane)?;
        outcome = Outcome::SentAgain;
    }
    if !entered.taken {
        let label = task.label(project).to_string();
        return Err(not_sent(app, project, task, &label, target)?);
    }
    Ok(outcome)
}

/// Whether the pane's input box is empty and claude idle: a line of its last ones is only the
/// prompt mark (`>` or `❯`, maybe inside the box's `│ … │`) and none says claude works (`esc to
/// interrupt`). Strict: anything else, a pane with no such line included, is not empty.
fn input_box_is_empty(pane: &str) -> bool {
    let lines: Vec<&str> = pane.lines().collect();
    let tail = &lines[lines.len().saturating_sub(PANE_TAIL)..];
    let bare = |line: &&str| {
        let line = line.trim().trim_matches('│').trim();
        line == ">" || line == "❯"
    };
    !tail.iter().any(|line| line.contains("esc to interrupt")) && tail.iter().any(bare)
}

/// How often the pane is read while a paste lands and after Enter.
const SEND_POLL: std::time::Duration = if cfg!(test) {
    std::time::Duration::ZERO
} else {
    std::time::Duration::from_millis(250)
};
/// How many reads a paste is given to show and hold still (10 s), before Enter is pressed anyway.
const SETTLE_POLLS: usize = 40;
/// How many reads claude is given to show it took an Enter (3 s).
const TAKEN_POLLS: usize = 12;

/// Waits until the pane `target` shows something other than `before` (the paste landed; Claude
/// Code folds a long one to `[Pasted text #1 +N lines]`, so the text itself is not looked for)
/// and holds still for two reads in a row (it is no longer being taken). Gives back the pane
/// then, or the last one read when it never held still (Enter is pressed anyway, never worse
/// than not waiting); none when the pane cannot be read.
fn paste_shown(tmux: &dyn Multiplexer, target: &str, before: &str) -> Option<String> {
    let mut last: Option<String> = None;
    for _ in 0..SETTLE_POLLS {
        std::thread::sleep(SEND_POLL);
        let now = tmux.capture_pane(target);
        if now.is_some() && now.as_deref() != Some(before) && now == last {
            return now;
        }
        last = now;
    }
    last
}

/// What came of an Enter: whether claude took it, and the pane last read after it (none when
/// it could not be read).
struct Entered {
    taken: bool,
    pane: Option<String>,
}

/// Puts `text` in `buffer`, pastes it bracketed into `target`, which showed `before` (none: not
/// read), and presses Enter once the paste shows, checked as [`enter_taken`] checks it.
fn send_text(
    tmux: &dyn Multiplexer,
    target: &str,
    buffer: &str,
    text: &str,
    before: Option<String>,
) -> Result<Entered> {
    tmux.set_buffer(buffer, text)?;
    tmux.paste_buffer(buffer, target)?;
    let shown = before.and_then(|before| paste_shown(tmux, target, &before));
    enter_taken(tmux, target, shown)
}

/// Presses Enter in `target`, which shows `shown`, and checks claude took it: the pane
/// changes. Unchanged, Enter is pressed once more; still unchanged, not taken. A pane that
/// cannot be read (`shown` none) cannot be checked: one Enter, taken.
fn enter_taken(tmux: &dyn Multiplexer, target: &str, shown: Option<String>) -> Result<Entered> {
    let Some(shown) = shown else {
        tmux.press_enter(target)?;
        return Ok(Entered {
            taken: true,
            pane: None,
        });
    };
    for _ in 0..2 {
        tmux.press_enter(target)?;
        for _ in 0..TAKEN_POLLS {
            std::thread::sleep(SEND_POLL);
            // a pane that can no longer be read cannot say the Enter was lost
            match tmux.capture_pane(target) {
                Some(now) if now == shown => {}
                pane => return Ok(Entered { taken: true, pane }),
            }
        }
    }
    Ok(Entered {
        taken: false,
        pane: Some(shown),
    })
}

/// How the awaiting marker iter leaves on a twice-lost Enter starts: `session say` reads it as
/// an unsent paste in the input box.
const UNSENT: &str = "iter: Enter was pressed twice but claude did not start: the text pasted into";

/// Whether the task's marker is the one [`not_sent`] leaves.
fn is_unsent_note(asked: &Asked) -> bool {
    asked.kind == AskedKind::Question && asked.text.trim_start().starts_with(UNSENT)
}

/// A twice-lost Enter: the task is marked waiting on a question naming the pane and what sends
/// it (a question, not a notice: `session say` answers questions, never dialogs), so the board,
/// `project watch` and `session last` show it; and the error saying so.
fn not_sent(
    app: &App,
    project: &Project,
    task: &Task,
    label: &str,
    target: &str,
) -> Result<IterError> {
    let say = format!("iter session say {}", iter_core::process::shell_word(label));
    let note =
        format!("{UNSENT} '{target}' is still unsent: `{say}` sends it, or press Enter there");
    iter_core::agent::taskdir::of(&app.db, project, task)?
        .set_awaiting(Some(&Asked::new(AskedKind::Question, &note)))?;
    Ok(IterError::CommandFailed(format!(
        "the text pasted into '{target}' was not sent (Enter was pressed twice, claude did not start): `{say}` sends it"
    )))
}

/// What `session new` says once the tmux session is up; a session started in the workspace an
/// agent made says so.
fn started_line(name: &str, adopted: bool) -> String {
    match adopted {
        true => format!("session '{name}' started in the workspace made for the agent"),
        false => format!("session '{name}' started"),
    }
}

fn session_start(app: &App, task_ref: Option<&str>) -> Result<()> {
    let db = &app.db;
    let (project, task) = task_or_current(db, task_ref)?;
    start_session(db, task.id())?;
    println!("started a session for '{}'", task.label(&project));
    Ok(())
}

fn session_stop(app: &App, task_ref: Option<&str>, message: Option<&str>) -> Result<()> {
    let db = &app.db;
    let (project, task) = task_or_current(db, task_ref)?;
    let what = match close_open_session(db, task.id(), message)? {
        Closed::Discarded => "discarded the session (under a minute) for",
        Closed::Kept | Closed::Nothing => "stopped the session for",
    };
    println!("{what} '{}'", task.label(&project));
    Ok(())
}

/// Time elapsed on the open session of the task of the tmux session this process runs in.
fn session_elapse(app: &App) -> Result<()> {
    let db = &app.db;
    let (project, task) = current_task(db)?;
    let task_id = task.id();
    let display = task.label(&project).to_string();
    let session = db
        .open_session_for_task(task_id)?
        .ok_or_else(|| IterError::NoOpenSession(display))?;
    let now = app.now;
    println!("{}", Duration(session.duration_minutes(now)));
    Ok(())
}

// ---- task 344, round 5: read and answer a waiting session, or bring it in front of the user ----

/// A refusal: one line, nothing was done.
fn refused(text: String) -> IterError {
    IterError::CommandFailed(text)
}

/// The tmux session of the task, when it has one that exists; else the refusal saying so.
fn live_session(app: &App, tmux: &dyn Multiplexer, task: &Task, label: &str) -> Result<String> {
    let name = app
        .db
        .find_session_config_by_task(task.id())?
        .and_then(|c| c.tmux_session_name);
    match name {
        Some(name) if tmux.session_exists(&name) => Ok(name),
        Some(name) => Err(refused(format!(
            "{label} has no running tmux session ('{name}' is gone)"
        ))),
        None => Err(refused(format!("{label} has no tmux session"))),
    }
}

/// What the claude of the task waits for: the marker's content when the task is Awaiting
/// (its tmux session exists), else none.
fn waiting_on(
    app: &App,
    tmux: &dyn Multiplexer,
    project: &Project,
    task: &Task,
) -> Result<Option<Asked>> {
    if iter_core::agent::state::task_state(&app.db, tmux, task)? != TaskState::Awaiting {
        return Ok(None);
    }
    Ok(iter_core::agent::taskdir::of(&app.db, project, task)?.asked())
}

/// The first line `session last` prints for a dialog.
const DIALOG: &str = "a dialog is open in the session (a permission or a menu): the user answers it there (`iter session open`)";

/// `iter session last`: what the task's claude waits for, as printed. Every answer is exit 0:
/// the voice agent reads the words.
fn session_last(app: &App, tmux: &dyn Multiplexer, task_ref: Option<&str>) -> Result<String> {
    let (project, task) = task_or_current(&app.db, task_ref)?;
    let label = task.label(&project).to_string();
    Ok(match waiting_on(app, tmux, &project, &task)? {
        None => format!("{label} is not waiting."),
        Some(Asked {
            kind: AskedKind::Notice,
            text,
        }) => match text.trim() {
            "" => DIALOG.to_string(),
            text => format!("{DIALOG}:\n{text}"),
        },
        Some(Asked { text, .. }) if text.trim().is_empty() => {
            format!(
                "{label} is waiting, but nothing was recorded of what it asked: open its session to see."
            )
        }
        Some(Asked { text, .. }) => text.trim_end().to_string(),
    })
}

/// The window of `session.windows` claude runs in: the first whose command's first word is
/// `claude`.
fn claude_window() -> Option<String> {
    iter_core::config::config()
        .session
        .windows
        .iter()
        .find(|w| {
            w.command
                .as_deref()
                .and_then(|c| c.split_whitespace().next())
                == Some("claude")
        })
        .map(|w| w.name.clone())
}

/// Whether the pane's input box holds a paste not yet sent: Claude Code folds one to
/// `[Pasted text #1 +N lines]` there. Only the last lines are looked at (the box and the status
/// under it), so an older paste further up the screen does not count.
fn shows_an_unsent_paste(pane: &str) -> bool {
    let lines: Vec<&str> = pane.lines().collect();
    lines[lines.len().saturating_sub(PANE_TAIL)..]
        .iter()
        .any(|line| line.contains("[Pasted text"))
}

/// How many last lines of the claude pane [`shows_an_unsent_paste`] reads.
const PANE_TAIL: usize = 8;

/// `iter session say`: sends to the claude of the task's session whenever it idles at its
/// input. With a message, pastes it into the claude window and presses Enter once it shows;
/// with none, presses Enter on a prompt pasted there but unsent (iter's own lost-Enter marker,
/// or the box showing `[Pasted text`). Enter is checked and pressed once more when lost (a
/// twice-lost one leaves the marker and fails); sent, the marker goes, so the same answer is
/// never sent twice. Refused, with nothing typed, when the session is gone, a dialog is open
/// (typed letters would pick a choice), no window runs claude or claude no longer runs in it
/// (the text would run in its shell), a message would be added to an unsent paste, or there is
/// nothing to send.
fn session_say(
    app: &App,
    tmux: &dyn Multiplexer,
    task_ref: Option<&str>,
    message: Option<&str>,
) -> Result<String> {
    let (project, task) = task_or_current(&app.db, task_ref)?;
    let label = task.label(&project).to_string();
    let session = live_session(app, tmux, &task, &label)?;
    let asked = waiting_on(app, tmux, &project, &task)?;
    if let Some(Asked {
        kind: AskedKind::Notice,
        ..
    }) = asked
    {
        return Err(refused(format!(
            "{label} has a dialog open (a permission or a menu), which typed text could answer by mistake: the user answers it in the session (`iter session open`)"
        )));
    }
    let window = claude_window().ok_or_else(|| {
        refused("no window of session.windows runs claude: nothing was sent".to_string())
    })?;
    let target = iter_core::tmux::window_target(&session, &window);
    if !program_runs(tmux.pane_command(&target).as_deref()) {
        return Err(refused(format!(
            "claude no longer runs in '{target}': the text would run in its shell, so nothing was sent"
        )));
    }
    let before = tmux.capture_pane(&target);
    let unsent = asked.as_ref().is_some_and(is_unsent_note)
        || before.as_deref().is_some_and(shows_an_unsent_paste);
    let say = format!(
        "iter session say {}",
        iter_core::process::shell_word(&label)
    );
    let (entered, done) = match (unsent, message) {
        (true, Some(_)) => {
            return Err(refused(format!(
                "{label}'s input box holds a pasted prompt not sent yet, which the message would be added to: `{say}` with no message sends it; nothing was sent"
            )));
        }
        (false, None) => {
            return Err(refused(format!(
                "{label} has nothing to send: its input box holds no unsent paste and no message (-m) was given"
            )));
        }
        (true, None) => (
            enter_taken(tmux, &target, before)?,
            format!("sent the pasted prompt to {label}"),
        ),
        (false, Some(text)) => {
            let buffer = format!("iter-say-{}", task.id());
            (
                send_text(tmux, &target, &buffer, text, before)?,
                format!("sent to {label}"),
            )
        }
    };
    if !entered.taken {
        return Err(not_sent(app, &project, &task, &label, &target)?);
    }
    iter_core::agent::taskdir::of(&app.db, &project, &task)?.set_awaiting(None)?;
    Ok(done)
}

/// The shell command that attaches to exactly `session`, on the tmux server this process
/// talks to (a `TMUX_TMPDIR` of its own is passed on).
fn attach_command(session: &str) -> String {
    // single quotes keep the name readable as it is (a space, a slash), for the user who reads it
    let attach = format!("tmux attach -t '={}'", session.replace('\'', r"'\''"));
    match std::env::var("TMUX_TMPDIR") {
        Ok(dir) if !dir.is_empty() => format!(
            "TMUX_TMPDIR={} {attach}",
            iter_core::process::shell_word(&dir)
        ),
        _ => attach,
    }
}

/// Opens a new terminal window running the shell command it is given.
type Opener<'a> = &'a dyn Fn(&str) -> Result<()>;

/// `iter session open`: brings the task's tmux session in front of the user. Inside tmux the
/// client switches to it; outside, `opener` opens a terminal window running the attach
/// command; with none, or when it cannot open one, the command is printed. Nothing is typed
/// into the session.
fn session_open(
    app: &App,
    tmux: &dyn Multiplexer,
    inside: bool,
    opener: Option<Opener>,
    task_ref: Option<&str>,
) -> Result<String> {
    let (project, task) = task_or_current(&app.db, task_ref)?;
    let label = task.label(&project).to_string();
    let session = live_session(app, tmux, &task, &label)?;
    if inside {
        tmux.attach_session(&session)?;
        return Ok(format!("switched to the session of {label}"));
    }
    let command = attach_command(&session);
    match opener.map(|open| open(&command)) {
        Some(Ok(())) => Ok(format!(
            "opened a terminal window on the session of {label}"
        )),
        _ => Ok(format!(
            "to see the session of {label}, run in a terminal: {command}"
        )),
    }
}

/// Whether `program` is an executable file in a `PATH` directory.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// Opens an Alacritty window running the shell `command`: a new window of the running Alacritty,
/// else a new Alacritty started on its own (`open` returns at once). The command gets this
/// process's `PATH`, since an Alacritty started from the Dock has only the system one (no tmux).
fn open_alacritty(runner: &dyn Runner, command: &str) -> Result<()> {
    let path = format!("PATH={}", std::env::var("PATH").unwrap_or_default());
    let run = ["-e", "env", &path, "sh", "-c", command];
    let window = [&["msg", "create-window"][..], &run].concat();
    if runner.succeeds("alacritty", None, &window) {
        return Ok(());
    }
    let new = [&["-na", "Alacritty", "--args"][..], &run].concat();
    match runner.succeeds("open", None, &new) {
        true => Ok(()),
        false => Err(IterError::CommandFailed(
            "no Alacritty window opened".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::fixtures;
    use iter_core::models::{Project, Task};
    use iter_core::process::fake::FakeRunner;

    thread_local! {
        /// The paste workers `session new` would have started: `[session, window, instruction]`.
        pub(super) static PASTERS: std::cell::RefCell<Vec<[String; 3]>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    #[test]
    fn a_session_in_an_agents_workspace_says_so() {
        assert_eq!(started_line("web/1 x", false), "session 'web/1 x' started");
        assert_eq!(
            started_line("web/1 x", true),
            "session 'web/1 x' started in the workspace made for the agent"
        );
    }

    /// R4b of task 302: the first window comes with the session; each other window of
    /// `session.windows` is opened with `new-window` in the session, named, in the workspace,
    /// running its command, before the client attaches. The config has no `paste`, so no
    /// worker is started (a test must not start the test binary as `iter internal paste`).
    #[test]
    fn session_new_opens_the_configured_windows() {
        let yaml = "session:\n  windows:\n    - name: shell\n    - name: claude\n      command: claude\n    - name: edit\n      command: nvim\n";
        if fixtures::in_scratch_config(
            module_path!(),
            "session_new_opens_the_configured_windows",
            Some(yaml),
        ) {
            return;
        }
        let app = App::open().expect("the scratch config and database open");
        let project = Project {
            tmux: true,
            github: false,
            ..fixtures::project("web")
        };
        let project_id = app.db.insert(&project).unwrap();
        let task_id = fixtures::add_task(&app.db, project_id, "login");
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");

        session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            false,
            false,
        )
        .unwrap();

        let calls = runner.calls();
        let session = format!("web/{task_id} login");
        let at = |prefix: &str| {
            calls
                .iter()
                .position(|c| c.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix} in {calls:?}"))
        };
        let created = at("tmux new-session");
        let attached = at("tmux attach-session");
        let windows: Vec<(usize, &String)> = calls
            .iter()
            .enumerate()
            .filter(|(_, c)| c.starts_with("tmux new-window"))
            .collect();
        assert_eq!(windows.len(), 2, "claude and edit, not shell: {calls:?}");
        for ((i, call), (name, command)) in
            windows.iter().zip([("claude", "claude"), ("edit", "nvim")])
        {
            assert!(
                created < *i && *i < attached,
                "between session and attach: {calls:?}"
            );
            for piece in [
                format!("-t ={session}"),
                format!("-n {name}"),
                "-c /tmp/web".to_string(),
            ] {
                assert!(call.contains(&piece), "{piece} in {call}");
            }
            assert!(call.ends_with(&format!(" {command}")), "{call}");
        }
        assert!(
            windows[0].0 < windows[1].0,
            "in the configured order: {calls:?}"
        );
        assert!(!calls.iter().any(|c| c.contains("-n shell")), "{calls:?}");
        assert!(
            !calls.iter().any(|c| c.contains("paste-buffer")),
            "{calls:?}"
        );
        let stored = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .expect("the row is written");
        assert_eq!(stored.tmux_session_name.as_deref(), Some(session.as_str()));
    }

    /// R5 of task 340: `session new` merges the Claude Code hooks for its task into
    /// `<cwd>/.claude/settings.local.json` (here the project's folder: no worktree), keeping what
    /// the file held, so the claude in the session reports when it waits and when it works.
    /// Fails today: no hooks are written.
    #[test]
    fn session_new_installs_the_claude_hooks_for_its_task() {
        if fixtures::in_scratch_config(
            module_path!(),
            "session_new_installs_the_claude_hooks_for_its_task",
            None,
        ) {
            return;
        }
        let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
        let base = home.join("web");
        std::fs::create_dir_all(base.join(".claude")).unwrap();
        let file = base.join(".claude").join("settings.local.json");
        std::fs::write(&file, r#"{"permissions":{"allow":["Bash(ls:*)"]}}"#).unwrap();
        let app = App::open().expect("the scratch config and database open");
        let project = Project {
            tmux: true,
            github: false,
            base_path: base.display().to_string(),
            ..fixtures::project("web")
        };
        let project_id = app.db.insert(&project).unwrap();
        let task_id = fixtures::add_task(&app.db, project_id, "login");
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");

        session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            false,
            false,
        )
        .unwrap();

        let text = std::fs::read_to_string(&file).expect("the settings file");
        let settings: serde_json::Value = serde_json::from_str(&text).expect("still JSON");
        assert_eq!(
            settings["permissions"]["allow"][0], "Bash(ls:*)",
            "kept: {text}"
        );
        for (event, word) in [
            ("Stop", "awaiting"),
            ("Notification", "awaiting"),
            ("UserPromptSubmit", "working"),
            ("PreToolUse", "working"),
            // task 342 R1
            ("PostToolUse", "working"),
            ("PostToolUseFailure", "working"),
        ] {
            // task 343: the hook names no task, it finds it like every command does
            let wanted = format!(" internal agent {word}");
            let found = settings["hooks"][event]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|g| g["hooks"].as_array().into_iter().flatten())
                .filter_map(|h| h["command"].as_str())
                .any(|c| c.ends_with(&wanted));
            assert!(found, "{event} runs `{wanted}`: {text}");
        }
        assert!(
            !text.contains(&format!("internal agent {task_id} ")),
            "no hook names the task: {text}"
        );
    }

    /// R2 of task 343: two sessions on one project folder (no worktree) share its settings file:
    /// the second `session new` leaves it byte for byte, so a claude restarted in the first
    /// session still reports to the first task, and no command names either task. Fails today:
    /// the second session rewrites the hooks with its own task id.
    #[test]
    fn a_second_session_on_the_same_folder_leaves_the_hooks_as_they_are() {
        if fixtures::in_scratch_config(
            module_path!(),
            "a_second_session_on_the_same_folder_leaves_the_hooks_as_they_are",
            None,
        ) {
            return;
        }
        let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
        let base = home.join("web");
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join(".claude").join("settings.local.json");
        let app = App::open().expect("the scratch config and database open");
        let project = Project {
            tmux: true,
            github: false,
            base_path: base.display().to_string(),
            ..fixtures::project("web")
        };
        let project_id = app.db.insert(&project).unwrap();
        let first = fixtures::add_task(&app.db, project_id, "login");
        let second = fixtures::add_task(&app.db, project_id, "logout");
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");
        let tmux = TmuxClient::new(&runner, false);

        session_new(&app, &tmux, "web/login", None, false, false, false).unwrap();
        let once = std::fs::read_to_string(&file).expect("the settings file");
        session_new(&app, &tmux, "web/logout", None, false, false, false).unwrap();
        let twice = std::fs::read_to_string(&file).expect("the settings file");

        assert_eq!(twice, once, "the second session leaves the file as it was");
        for id in [first, second] {
            assert!(
                !twice.contains(&format!("internal agent {id} ")),
                "no hook names task {id}: {twice}"
            );
        }
    }

    /// R4b/R4c with the default windows: the shell comes with the session, `claude` is opened
    /// running `claude`, and one paste worker is started for it with `complete`.
    #[test]
    fn the_default_windows_open_claude_and_start_its_paste_worker() {
        let runner = FakeRunner::default();
        PASTERS.with(|p| p.borrow_mut().clear());
        open_windows(
            &TmuxClient::new(&runner, false),
            "web/1 login",
            "/wt",
            &iter_core::config::SessionConfig::default().windows,
            false,
        );
        assert_eq!(
            runner.calls(),
            [
                "tmux rename-window -t =web/1 login: shell",
                "tmux new-window -t =web/1 login: -n claude -c /wt claude",
            ]
        );
        let started = PASTERS.with(|p| p.borrow().clone());
        assert_eq!(
            started,
            [["web/1 login", "claude", "complete"].map(String::from)]
        );
        // a first window with a command runs it in place of the shell
        let runner = FakeRunner::default();
        PASTERS.with(|p| p.borrow_mut().clear());
        let only = [WindowConfig {
            name: "claude".into(),
            command: Some("claude".into()),
            paste: Some("complete".into()),
        }];
        open_windows(&TmuxClient::new(&runner, false), "s", "/wt", &only, false);
        assert_eq!(
            runner.calls(),
            [
                "tmux rename-window -t =s: claude",
                "tmux respawn-pane -k -t =s: claude",
            ]
        );
        assert_eq!(PASTERS.with(|p| p.borrow().len()), 1);
    }

    /// The pane is ready once it runs something other than its shell.
    #[test]
    fn a_program_runs_when_the_pane_is_no_longer_its_shell() {
        for (current, runs) in [
            (None, false),
            (Some(""), false),
            (Some("zsh"), false),
            (Some("-bash"), false),
            (Some("claude"), true),
            (Some("node"), true),
            (Some("2.1.3"), true),
        ] {
            assert_eq!(program_runs(current), runs, "{current:?}");
        }
    }

    /// Task 361, R4: with `send` the worker presses Enter once, after the paste.
    #[test]
    fn the_paste_worker_sends_the_prompt_only_when_told_to() {
        let notes = fixtures::scratch("session-paste-send");
        fixtures::install_instructions(&notes);
        let app = App::with_db(fixtures::db());
        let project = Project {
            tmux: true,
            notes_path: notes.display().to_string(),
            ..fixtures::project("web")
        };
        let project_id = app.db.insert(&project).unwrap();
        let task_id = fixtures::add_task(&app.db, project_id, "login");
        let session = format!("web/{task_id} login");
        app.db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: Some(session.clone()),
                github_branch: None,
                worktree_path: None,
            })
            .unwrap();
        for send in [false, true] {
            let runner = FakeRunner::default();
            runner.reply("tmux display", "claude\n");
            runner.reply("tmux list-panes", "claude\n");
            let tmux = TmuxClient::new(&runner, false);
            let outcome = paste(&app, &tmux, &session, "claude", "complete", send).unwrap();
            let calls = runner.calls();
            let pasted = calls
                .iter()
                .position(|c| c.starts_with("tmux paste-buffer"));
            let enter = calls.iter().position(|c| c.starts_with("tmux send-keys"));
            assert_eq!(enter.is_some(), send, "{calls:?}");
            if !send {
                assert_eq!(outcome, Outcome::Pasted);
                assert!(
                    !calls.iter().any(|c| c.starts_with("tmux capture-pane")),
                    "without --send the pane is never read (R6d): {calls:?}"
                );
            }
            if let (Some(pasted), Some(enter)) = (pasted, enter) {
                assert!(pasted < enter, "{calls:?}");
            }
        }
    }

    /// R4c: the paste worker waits until the window runs its command (`claude`, from the
    /// default `session.windows`), then puts the prompt of `iter task prompt -i complete` in a
    /// buffer and pastes it bracketed into that window, and never presses Enter.
    #[test]
    fn the_paste_worker_pastes_the_prompt_once_claude_runs() {
        let notes = fixtures::scratch("session-paste");
        fixtures::install_instructions(&notes);
        let app = App::with_db(fixtures::db());
        let project = Project {
            tmux: true,
            notes_path: notes.display().to_string(),
            ..fixtures::project("web")
        };
        let project_id = app.db.insert(&project).unwrap();
        let task_id = app
            .db
            .insert(&Task {
                description: "Paste me, do not send me.".into(),
                ..fixtures::task(project_id, "login")
            })
            .unwrap();
        let session = format!("web/{task_id} login");
        app.db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: Some(session.clone()),
                github_branch: None,
                worktree_path: None,
            })
            .unwrap();
        let wanted = iter_core::agent::task_prompt::prompt_text(
            &app,
            Some("web/login"),
            "complete",
            None,
            true,
        )
        .unwrap();
        assert!(wanted.contains("Paste me, do not send me."));
        let runner = FakeRunner::default();
        runner.reply("tmux display", "claude\n");
        runner.reply("tmux list-panes", "claude\n");

        paste(
            &app,
            &TmuxClient::new(&runner, false),
            &session,
            "claude",
            "complete",
            false,
        )
        .unwrap();

        let calls = runner.calls();
        let at = |prefix: &str| calls.iter().position(|c| c.starts_with(prefix));
        let set = at("tmux set-buffer").unwrap_or_else(|| panic!("set-buffer: {calls:?}"));
        let pasted = at("tmux paste-buffer").unwrap_or_else(|| panic!("paste-buffer: {calls:?}"));
        let asked = at("tmux display")
            .or_else(|| at("tmux list-panes"))
            .unwrap_or_else(|| panic!("asked what the pane runs: {calls:?}"));
        assert!(asked < set && set < pasted, "{calls:?}");
        assert!(
            calls[set].ends_with(&wanted),
            "the whole prompt: {}",
            calls[set]
        );
        assert!(
            calls[pasted].contains(" -p"),
            "bracketed: {}",
            calls[pasted]
        );
        assert!(
            calls[pasted].contains(&format!("{session}:claude")),
            "into the claude window: {}",
            calls[pasted]
        );
        assert!(!calls.iter().any(|c| c.contains("send-keys")), "{calls:?}");
        let _ = std::fs::remove_dir_all(&notes);
    }

    /// `task solve` left a worktree and a row with no tmux name: `session new` keeps both, starts
    /// the tmux session in the worktree, names it in the row and moves the task out of the queue.
    #[test]
    fn session_new_adopts_the_workspace_an_agent_made() {
        let worktree = fixtures::scratch("session-adopt");
        std::fs::create_dir_all(&worktree).unwrap();
        let worktree_path = worktree.display().to_string();
        let app = App::with_db(fixtures::db());
        let project = Project {
            github: true,
            tmux: true,
            ..fixtures::project("web")
        };
        let project_id = app.db.insert(&project).unwrap();
        let task_id = fixtures::add_task(&app.db, project_id, "login");
        let config = SessionConfig {
            id: None,
            task_id,
            tmux_session_name: None,
            github_branch: Some("feat/1-login".into()),
            worktree_path: Some(worktree_path.clone()),
        };
        app.db.insert(&config).unwrap();
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");

        session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            false,
            false,
        )
        .unwrap();

        let calls = runner.calls();
        let new_session = format!("tmux new-session -d -s web/{task_id} login -c {worktree_path}");
        assert!(calls.contains(&new_session), "{calls:?}");
        assert!(
            calls.iter().any(|c| c.starts_with("tmux attach-session")),
            "{calls:?}"
        );
        let stored = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .unwrap();
        assert_eq!(
            stored.tmux_session_name.as_deref(),
            Some(format!("web/{task_id} login").as_str())
        );
        assert_eq!(
            stored.worktree_path.as_deref(),
            Some(worktree_path.as_str())
        );
        let task: Task = app.db.get(task_id).unwrap().unwrap();
        assert_eq!(task.status, TaskStatus::Wip);
        let _ = std::fs::remove_dir_all(&worktree);
    }

    // ---- task 367: `iter session new -d` for a picker script ----

    /// R2 and R3 of task 367: with `detached`, `session new` does everything it does (the tmux
    /// session, its windows, the row, the task `wip`) except attach, and gives back the tmux
    /// name, the only thing it prints on stdout. Without it the client attaches as before. A
    /// project with tmux off gives back no name. In a scratch config: the hooks are written in
    /// the scratch home, never in a real folder.
    #[test]
    fn a_detached_session_is_made_but_not_attached() {
        if fixtures::in_scratch_config(
            module_path!(),
            "a_detached_session_is_made_but_not_attached",
            None,
        ) {
            return;
        }
        let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
        let app = App::open().expect("the scratch config and database open");
        let add = |name: &str, tmux: bool| {
            let base = home.join(name);
            std::fs::create_dir_all(&base).unwrap();
            let project_id = app
                .db
                .insert(&Project {
                    tmux,
                    github: false,
                    base_path: base.display().to_string(),
                    ..fixtures::project(name)
                })
                .unwrap();
            fixtures::add_task(&app.db, project_id, "login")
        };
        let attached = |calls: &[String]| {
            calls.iter().any(|c| {
                c.starts_with("tmux attach-session") || c.starts_with("tmux switch-client")
            })
        };

        // detached: made, windows opened, not attached; the name is the tmux name
        let task_id = add("web", true);
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");
        let name = session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            false,
            true,
        )
        .unwrap();
        let session = format!("web/{task_id} login");
        assert_eq!(name.as_deref(), Some(session.as_str()));
        let project = app.db.resolve::<Project>("web").unwrap();
        let task: Task = app.db.get(task_id).unwrap().unwrap();
        assert_eq!(session, workspace::tmux_name(&project, &task));
        let calls = runner.calls();
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with(&format!("tmux new-session -d -s {session}"))),
            "{calls:?}"
        );
        assert!(
            calls.iter().any(|c| c.starts_with("tmux new-window")),
            "the windows still open: {calls:?}"
        );
        assert!(!attached(&calls), "never attached: {calls:?}");
        let stored = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .expect("the row is written");
        assert_eq!(stored.tmux_session_name.as_deref(), Some(session.as_str()));
        assert_eq!(task.status, TaskStatus::Wip);

        // the label `task list -F '#S'` prints is what the script hands in
        let task_id = add("app", true);
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");
        let name = session_new(
            &app,
            &TmuxClient::new(&runner, false),
            &format!("app/login #{task_id}"),
            None,
            false,
            false,
            true,
        )
        .unwrap();
        assert_eq!(name, Some(format!("app/{task_id} login")));
        assert!(!attached(&runner.calls()), "{:?}", runner.calls());

        // not detached: attached, as before
        let task_id = add("api", true);
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");
        let name = session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "api/login",
            None,
            false,
            false,
            false,
        )
        .unwrap();
        assert_eq!(name, Some(format!("api/{task_id} login")));
        assert!(attached(&runner.calls()), "{:?}", runner.calls());

        // tmux off: no session, no name to print
        let task_id = add("cli", false);
        let runner = FakeRunner::default();
        let name = session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "cli/login",
            None,
            false,
            false,
            true,
        )
        .unwrap();
        assert_eq!(name, None);
        assert!(
            !runner
                .calls()
                .iter()
                .any(|c| c.starts_with("tmux new-session")),
            "{:?}",
            runner.calls()
        );
        let task: Task = app.db.get(task_id).unwrap().unwrap();
        assert_eq!(task.status, TaskStatus::Wip);
    }

    // ---- task 344, round 5, decisions 3 and 4: read and answer a waiting session ----

    use iter_core::agent::taskdir::TaskDir;

    struct Arranged {
        app: App,
        runner: FakeRunner,
        session: String,
        dir: TaskDir,
        label: String,
    }

    /// Task `app/Fix it` (wip) in a project keeping its notes in `notes`; with `tmux_name` a
    /// session config naming the tmux session `app/<id> Fix it`, which the fake tmux lists; the
    /// marker `marker` written in its folder as is; every pane runs `pane`.
    fn arrange(
        app: App,
        notes: &std::path::Path,
        marker: Option<&str>,
        pane: &str,
        tmux_name: bool,
    ) -> Arranged {
        let project_id = app
            .db
            .insert(&Project {
                tmux: true,
                notes_path: notes.display().to_string(),
                ..fixtures::project("app")
            })
            .unwrap();
        let task_id = app
            .db
            .insert(&Task {
                status: TaskStatus::Wip,
                ..fixtures::task(project_id, "Fix it")
            })
            .unwrap();
        let session = format!("app/{task_id} Fix it");
        app.db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: tmux_name.then(|| session.clone()),
                github_branch: None,
                worktree_path: None,
            })
            .unwrap();
        let dir = TaskDir::new(notes.join("tasks").join(task_id.to_string()));
        if let Some(marker) = marker {
            std::fs::create_dir_all(dir.root()).unwrap();
            std::fs::write(dir.awaiting_path(), marker).unwrap();
        }
        let runner = FakeRunner::default();
        runner.reply("tmux list-sessions", &format!("{session}\n"));
        runner.reply("tmux display", &format!("{pane}\n"));
        let (project, task) = app.db.task_with_project(task_id).unwrap().unwrap();
        let label = task.label(&project).to_string();
        Arranged {
            app,
            runner,
            session,
            dir,
            label,
        }
    }

    /// [`arrange`] over an in-memory database with the default config (`claude` window).
    fn arrange_here(tag: &str, marker: Option<&str>, pane: &str, tmux_name: bool) -> Arranged {
        let notes = fixtures::scratch(tag);
        arrange(
            App::with_db(fixtures::db()),
            &notes,
            marker,
            pane,
            tmux_name,
        )
    }

    const QUESTION: &str = "question\nShall I use Postgres or SQLite?\nSay which.";

    fn typed(calls: &[String]) -> Vec<&String> {
        calls
            .iter()
            .filter(|c| {
                c.starts_with("tmux send-keys")
                    || c.starts_with("tmux set-buffer")
                    || c.starts_with("tmux paste-buffer")
            })
            .collect()
    }

    fn one_line(e: &IterError) -> String {
        let text = e.to_string();
        assert!(
            !text.trim().is_empty() && !text.trim().contains('\n'),
            "a refusal is one line: {text:?}"
        );
        text
    }

    /// Decision 3: a waiting task's question is printed, the text and nothing else; reading it
    /// types nothing and leaves the marker.
    #[test]
    fn session_last_prints_what_was_asked() {
        let a = arrange_here("last-question", Some(QUESTION), "claude", true);
        let tmux = TmuxClient::new(&a.runner, false);
        let out = session_last(&a.app, &tmux, Some("app/Fix it")).unwrap();
        assert_eq!(
            out.trim_end(),
            "Shall I use Postgres or SQLite?\nSay which."
        );
        assert!(
            typed(&a.runner.calls()).is_empty(),
            "{:?}",
            a.runner.calls()
        );
        assert!(a.dir.is_awaiting(), "reading does not answer");
    }

    /// Not waiting: no marker, or a marker whose tmux session is gone (the state needs it).
    #[test]
    fn session_last_says_when_the_task_is_not_waiting() {
        let a = arrange_here("last-not", None, "claude", true);
        let out = session_last(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
        );
        assert_eq!(
            out.unwrap().trim_end(),
            format!("{} is not waiting.", a.label)
        );

        let a = arrange_here("last-gone", Some(QUESTION), "claude", true);
        a.runner.fail("tmux list-sessions");
        a.runner.fail("tmux has-session");
        let out = session_last(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
        );
        assert_eq!(
            out.unwrap().trim_end(),
            format!("{} is not waiting.", a.label)
        );
    }

    /// An empty marker (today's build, a hook with no payload): one line saying nothing was
    /// recorded, not the not-waiting line, exit 0.
    #[test]
    fn session_last_says_when_nothing_was_recorded() {
        let a = arrange_here("last-empty", Some(""), "claude", true);
        let out = session_last(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
        )
        .unwrap();
        let out = out.trim();
        assert_eq!(out.lines().count(), 1, "one line: {out:?}");
        assert_ne!(out, format!("{} is not waiting.", a.label));
        assert!(out.to_lowercase().contains("nothing"), "{out:?}");
    }

    /// A notice: a line saying it is a dialog the user answers in the session, then the text.
    #[test]
    fn session_last_says_a_notice_is_a_dialog() {
        let text = "Claude needs your permission to use Bash";
        let a = arrange_here(
            "last-notice",
            Some(&format!("notice\n{text}")),
            "claude",
            true,
        );
        let out = session_last(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
        )
        .unwrap();
        let first = out.lines().next().unwrap_or_default();
        assert!(first.to_lowercase().contains("dialog"), "{out:?}");
        assert_ne!(first, text);
        assert!(out.trim_end().ends_with(text), "{out:?}");
    }

    /// Decision 4: the answer is pasted bracketed into the `claude` window of exactly that
    /// session and submitted with Enter, in that order; a text starting with `-` and holding
    /// two lines arrives whole; the marker is removed. (Task 412: a second `say` is no longer
    /// refused, claude idling at its input takes a message; the pane may be read after Enter.)
    #[test]
    fn session_say_pastes_the_answer_and_presses_enter_once() {
        let a = arrange_here("say-goes", Some(QUESTION), "claude", true);
        let tmux = TmuxClient::new(&a.runner, false);
        let text = "-yes, use SQLite\nand keep the tests";
        let out = session_say(&a.app, &tmux, Some("app/Fix it"), Some(text)).unwrap();
        assert_eq!(out.trim_end(), format!("sent to {}", a.label));

        let calls = a.runner.calls();
        let target = iter_core::tmux::window_target(&a.session, "claude");
        assert!(
            calls.contains(&format!(
                "tmux display-message -p -t {target} #{{pane_current_command}}"
            )),
            "asked what the claude pane runs: {calls:?}"
        );
        let at = |prefix: &str| {
            calls
                .iter()
                .position(|c| c.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix}: {calls:?}"))
        };
        let (set, pasted, entered) = (
            at("tmux set-buffer"),
            at("tmux paste-buffer"),
            at("tmux send-keys"),
        );
        assert!(set < pasted && pasted < entered, "{calls:?}");
        assert!(
            calls[set].ends_with(&format!(" -- {text}")),
            "the whole text, after --: {}",
            calls[set]
        );
        let buffer = calls[set]
            .split(" -b ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .unwrap_or_else(|| panic!("a named buffer: {}", calls[set]));
        for piece in [
            " -p".to_string(),
            format!("-b {buffer}"),
            format!("-t {target}"),
        ] {
            assert!(
                calls[pasted].contains(&piece),
                "{piece} in {}",
                calls[pasted]
            );
        }
        assert_eq!(calls[entered], format!("tmux send-keys -t {target} Enter"));
        assert_eq!(
            typed(&calls).last(),
            Some(&&calls[entered]),
            "Enter is the last key typed, once: {calls:?}"
        );
        assert!(!a.dir.awaiting_path().exists(), "the marker is removed");
    }

    /// The refusals of decision 4, each one line, and no key typed in any of them: no tmux
    /// session (none named, or gone); a notice (typed letters would pick an option); the pane
    /// runs a shell (claude exited: the text would run as a command). Task 412 (R7): not
    /// waiting is no longer one, see [`say_sends_to_an_idle_claude_that_is_not_waiting`].
    #[test]
    #[allow(clippy::type_complexity)]
    fn session_say_refuses_and_types_nothing() {
        let cases: [(&str, Option<&str>, &str, bool, Option<&str>); 4] = [
            ("say-no-name", Some(QUESTION), "claude", false, None),
            ("say-gone", Some(QUESTION), "claude", true, None),
            (
                "say-notice",
                Some("notice\nClaude needs your permission to use Bash"),
                "claude",
                true,
                Some("dialog"),
            ),
            ("say-shell", Some(QUESTION), "zsh", true, None),
        ];
        for (tag, marker, pane, tmux_name, word) in cases {
            let a = arrange_here(tag, marker, pane, tmux_name);
            if tag == "say-gone" {
                a.runner.fail("tmux has-session");
                a.runner.fail("tmux list-sessions");
            }
            let e = session_say(
                &a.app,
                &TmuxClient::new(&a.runner, false),
                Some("app/Fix it"),
                Some("Use SQLite."),
            )
            .expect_err(tag);
            let text = one_line(&e).to_lowercase();
            if let Some(word) = word {
                assert!(text.contains(word), "{tag}: {text}");
            }
            assert!(
                typed(&a.runner.calls()).is_empty(),
                "{tag}: typed {:?}",
                a.runner.calls()
            );
            if marker.is_some() {
                assert!(
                    a.dir.is_awaiting(),
                    "{tag}: still waiting, nothing was sent"
                );
            }
        }
    }

    /// The refusals come in decision 4's order: with no tmux session the reason is the session,
    /// not that the task is not waiting (which would follow from it).
    #[test]
    fn session_say_names_the_missing_session_first() {
        let a = arrange_here("say-order", None, "zsh", false);
        let e = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some("Use SQLite."),
        )
        .unwrap_err();
        let text = one_line(&e).to_lowercase();
        assert!(text.contains("tmux") || text.contains("session"), "{text}");
        assert!(!text.contains("not waiting"), "{text}");
    }

    /// The window is the first of `session.windows` whose command's first word is `claude`
    /// (`claude --model opus` counts, `claudette` does not).
    #[test]
    fn session_say_types_into_the_first_window_running_claude() {
        let yaml = "session:\n  windows:\n    - name: shell\n    - name: edit\n      command: nvim\n    - name: cl\n      command: claudette\n    - name: agent\n      command: claude --model opus\n    - name: other\n      command: claude\n";
        if fixtures::in_scratch_config(
            module_path!(),
            "session_say_types_into_the_first_window_running_claude",
            Some(yaml),
        ) {
            return;
        }
        let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
        let app = App::open().expect("the scratch config and database open");
        let a = arrange(app, &home.join("notes"), Some(QUESTION), "claude", true);
        session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some("Use SQLite."),
        )
        .unwrap();
        let target = iter_core::tmux::window_target(&a.session, "agent");
        let calls = a.runner.calls();
        assert!(
            calls.contains(&format!("tmux send-keys -t {target} Enter")),
            "{calls:?}"
        );
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("tmux paste-buffer") && c.ends_with(&format!("-t {target}"))),
            "{calls:?}"
        );
    }

    /// No window runs `claude`: refused, nothing typed, still waiting.
    #[test]
    fn session_say_refuses_without_a_claude_window() {
        let yaml = "session:\n  windows:\n    - name: shell\n    - name: edit\n      command: nvim\n    - name: cl\n      command: claudette\n";
        if fixtures::in_scratch_config(
            module_path!(),
            "session_say_refuses_without_a_claude_window",
            Some(yaml),
        ) {
            return;
        }
        let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
        let app = App::open().expect("the scratch config and database open");
        let a = arrange(app, &home.join("notes"), Some(QUESTION), "claude", true);
        let e = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some("Use SQLite."),
        )
        .unwrap_err();
        assert!(one_line(&e).contains("claude"), "{e}");
        assert!(
            typed(&a.runner.calls()).is_empty(),
            "{:?}",
            a.runner.calls()
        );
        assert!(a.dir.is_awaiting());
    }

    // ---- round 5 addition, decision 8: `iter session open` puts the session in front of the user ----

    /// An opener that must not be called.
    fn no_opener(command: &str) -> Result<()> {
        panic!("a terminal was opened with {command:?}")
    }

    /// Inside tmux (the voice agent inherits `TMUX` from `iter listen`): the client switches to
    /// exactly that session; no terminal is opened.
    #[test]
    fn session_open_inside_tmux_switches_the_client() {
        let a = arrange_here("open-inside", Some("notice\nAllow Bash?"), "claude", true);
        let tmux = TmuxClient::new(&a.runner, true);
        session_open(&a.app, &tmux, true, Some(&no_opener), Some("app/Fix it")).unwrap();
        let calls = a.runner.calls();
        assert!(
            calls.contains(&format!("tmux switch-client -t ={}", a.session)),
            "{calls:?}"
        );
        assert!(typed(&calls).is_empty(), "nothing typed: {calls:?}");
        assert!(a.dir.is_awaiting(), "opening answers nothing");
    }

    /// Outside tmux with no terminal opener: the attach command is printed, nothing attaches
    /// (an attach would take over the voice agent's own output).
    #[test]
    fn session_open_outside_tmux_without_an_opener_prints_the_attach_command() {
        let a = arrange_here("open-print", Some(QUESTION), "claude", true);
        let tmux = TmuxClient::new(&a.runner, false);
        let out = session_open(&a.app, &tmux, false, None, Some("app/Fix it")).unwrap();
        assert!(out.contains("tmux attach"), "{out:?}");
        assert!(out.contains(&a.session), "names the session: {out:?}");
        let calls = a.runner.calls();
        assert!(
            !calls.iter().any(
                |c| c.starts_with("tmux attach-session") || c.starts_with("tmux switch-client")
            ),
            "{calls:?}"
        );
    }

    /// Outside tmux with an opener (Alacritty): one new window, running a command that
    /// attaches to exactly that session.
    #[test]
    fn session_open_outside_tmux_opens_a_terminal_attached_to_the_session() {
        let a = arrange_here("open-terminal", Some(QUESTION), "claude", true);
        let tmux = TmuxClient::new(&a.runner, false);
        let opened = std::cell::RefCell::new(Vec::<String>::new());
        let opener = |command: &str| -> Result<()> {
            opened.borrow_mut().push(command.to_string());
            Ok(())
        };
        session_open(&a.app, &tmux, false, Some(&opener), Some("app/Fix it")).unwrap();
        let opened = opened.into_inner();
        assert_eq!(opened.len(), 1, "{opened:?}");
        assert!(opened[0].contains("tmux attach"), "{opened:?}");
        assert!(opened[0].contains("Fix"), "names the session: {opened:?}");
        assert!(
            !a.runner.calls().iter().any(
                |c| c.starts_with("tmux attach-session") || c.starts_with("tmux switch-client")
            ),
            "{:?}",
            a.runner.calls()
        );
    }

    /// Outside tmux with an opener that cannot open a window (no Alacritty running or
    /// installed): the attach command is printed instead of an error.
    #[test]
    fn session_open_prints_the_attach_command_when_no_window_opens() {
        let a = arrange_here("open-fails", Some(QUESTION), "claude", true);
        let tmux = TmuxClient::new(&a.runner, false);
        let opener = |_: &str| -> Result<()> { Err(IterError::CommandFailed("no window".into())) };
        let out = session_open(&a.app, &tmux, false, Some(&opener), Some("app/Fix it")).unwrap();
        assert!(out.contains("run in a terminal: "), "{out:?}");
        assert!(out.contains(&a.session), "names the session: {out:?}");
    }

    /// A running Alacritty opens the window itself: one `alacritty msg create-window` whose `-e`
    /// runs the attach command in `sh`, with this process's `PATH`; nothing else is started.
    #[test]
    fn alacritty_opens_a_window_in_the_running_instance() {
        let runner = FakeRunner::default();
        open_alacritty(&runner, "tmux attach -t '=app/1 Fix it'").unwrap();
        let path = std::env::var("PATH").unwrap_or_default();
        assert_eq!(
            runner.calls(),
            [format!(
                "alacritty msg create-window -e env PATH={path} sh -c tmux attach -t '=app/1 Fix it'"
            )]
        );
    }

    /// No Alacritty running (`msg` fails): a new one is started through `open`, with the same
    /// `-e`.
    #[test]
    fn alacritty_is_started_when_none_runs() {
        let runner = FakeRunner::default();
        runner.fail("alacritty msg");
        open_alacritty(&runner, "tmux attach -t '=x'").unwrap();
        let path = std::env::var("PATH").unwrap_or_default();
        assert_eq!(
            runner.calls()[1],
            format!("open -na Alacritty --args -e env PATH={path} sh -c tmux attach -t '=x'")
        );
        assert_eq!(runner.calls().len(), 2);
    }

    /// Neither works: an error, so `session open` prints the attach command instead.
    #[test]
    fn alacritty_that_cannot_open_is_an_error() {
        let runner = FakeRunner::default();
        runner.fail("alacritty msg");
        runner.fail("open -na");
        assert!(open_alacritty(&runner, "tmux attach -t '=x'").is_err());
        assert_eq!(runner.calls().len(), 2);
    }

    /// No tmux session (none named, or gone): refused, nothing switched or opened.
    #[test]
    fn session_open_refuses_a_missing_session() {
        for (tag, named) in [("open-no-name", false), ("open-gone", true)] {
            let a = arrange_here(tag, Some(QUESTION), "claude", named);
            a.runner.fail("tmux has-session");
            a.runner.fail("tmux list-sessions");
            let tmux = TmuxClient::new(&a.runner, true);
            let e = session_open(&a.app, &tmux, true, Some(&no_opener), Some("app/Fix it"))
                .expect_err(tag);
            one_line(&e);
            assert!(
                !a.runner
                    .calls()
                    .iter()
                    .any(|c| c.starts_with("tmux switch-client")),
                "{tag}: {:?}",
                a.runner.calls()
            );
        }
    }

    /// clap: `session open [task]`.
    #[test]
    fn clap_parses_session_open() {
        use crate::args::{Args, Command};
        use clap::Parser;
        for (argv, wanted) in [
            (
                &["iter", "session", "open", "app/Fix it"][..],
                Some("app/Fix it"),
            ),
            (&["iter", "session", "open"], None),
        ] {
            let args = Args::try_parse_from(argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
            let Command::Session {
                action: SessionCommand::Open { task },
            } = args.command
            else {
                panic!("{argv:?}")
            };
            assert_eq!(task.name(), wanted);
        }
    }

    /// clap: `session say [task] [-m <text>]` and `session last [task]`; task 412 (R8): `-m` is
    /// optional, `say <task>` alone sends a pasted, unsent prompt.
    #[test]
    fn clap_parses_session_say_and_session_last() {
        use crate::args::{Args, Command};
        use clap::Parser;
        let parse = |argv: &[&str]| -> SessionCommand {
            let args = Args::try_parse_from(argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
            match args.command {
                Command::Session { action } => action,
                other => panic!("{argv:?}: {other:?}"),
            }
        };
        let SessionCommand::Say { task, message } =
            parse(&["iter", "session", "say", "app/Fix it", "-m", "Use SQLite."])
        else {
            panic!("say")
        };
        assert_eq!(
            (task.name(), message.as_deref()),
            (Some("app/Fix it"), Some("Use SQLite."))
        );
        let SessionCommand::Say { task, message } =
            parse(&["iter", "session", "say", "--message", "two\nlines"])
        else {
            panic!("say with no task")
        };
        assert_eq!(
            (task.name(), message.as_deref()),
            (None, Some("two\nlines"))
        );
        let SessionCommand::Say { task, message } =
            parse(&["iter", "session", "say", "app/Fix it"])
        else {
            panic!("say with no message")
        };
        assert_eq!((task.name(), message), (Some("app/Fix it"), None));
        let SessionCommand::Last { task } = parse(&["iter", "session", "last", "app/Fix it"])
        else {
            panic!("last")
        };
        assert_eq!(task.name(), Some("app/Fix it"));
        let SessionCommand::Last { task } = parse(&["iter", "session", "last"]) else {
            panic!("last with no task")
        };
        assert_eq!(task.name(), None);
    }

    // ---- task 412: `--send` presses Enter once the paste shows, checks, retries once ----

    /// What the pane shows before the paste, and once the paste has landed (Claude Code shows a
    /// long paste folded, not its text), and once claude works on the prompt.
    const EMPTY_BOX: &str = "> ";
    const PASTED: &str = "> [Pasted text #1 +40 lines]";
    const WORKING: &str = "* Working... (esc to interrupt)";

    /// [`arrange`] with the instructions installed, so `paste` can build the `complete` prompt;
    /// the `claude` pane runs `claude` at once.
    fn arrange_paste(tag: &str) -> Arranged {
        let notes = fixtures::scratch(tag);
        fixtures::install_instructions(&notes);
        arrange(App::with_db(fixtures::db()), &notes, None, "claude", true)
    }

    /// Where each call starting with `prefix` is in `calls`.
    fn positions(calls: &[String], prefix: &str) -> Vec<usize> {
        calls
            .iter()
            .enumerate()
            .filter(|(_, c)| c.starts_with(prefix))
            .map(|(i, _)| i)
            .collect()
    }

    /// R2: the pane is read before the paste, the paste shows only on the second read after it
    /// (still being taken) and holds on the third; Enter is pressed only after the pane held the
    /// paste twice, exactly once, since claude then works. Fails today: the pane is never read
    /// and Enter follows paste-buffer at once.
    #[test]
    fn the_paste_worker_presses_enter_once_the_paste_shows() {
        let a = arrange_paste("paste-412-visible");
        a.runner.reply_in_turn(
            "tmux capture-pane",
            &[EMPTY_BOX, EMPTY_BOX, PASTED, PASTED, WORKING],
        );
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true).unwrap();
        assert_eq!(outcome, Outcome::Sent);

        let calls = a.runner.calls();
        let target = iter_core::tmux::window_target(&a.session, "claude");
        let captures = positions(&calls, "tmux capture-pane");
        let pasted = positions(&calls, "tmux paste-buffer");
        let enters = positions(&calls, "tmux send-keys");
        assert_eq!(pasted.len(), 1, "{calls:?}");
        assert_eq!(enters.len(), 1, "one Enter: claude took it: {calls:?}");
        assert!(
            captures.first().is_some_and(|&c| c < pasted[0]),
            "the pane is read before the paste: {calls:?}"
        );
        assert!(
            captures.len() >= 4 && captures[3] < enters[0],
            "Enter only after the pane held the paste twice: {calls:?}"
        );
        assert!(
            captures.iter().any(|&c| c > enters[0]),
            "the pane is read after Enter, to see claude took it: {calls:?}"
        );
        for &c in &captures {
            assert!(calls[c].contains(&format!("-t {target}")), "{}", calls[c]);
        }
        assert!(!a.dir.is_awaiting(), "a sent prompt is not a notice");
    }

    /// R3: the first Enter is lost (the pane still shows the paste after it); the worker presses
    /// Enter once more, claude then works, and all is well. The pane here is what was typed into
    /// it: the paste after paste-buffer, claude working only after the second Enter. Fails
    /// today: one Enter, never checked.
    #[test]
    fn a_lost_enter_is_pressed_once_more() {
        let a = arrange_paste("paste-412-retry");
        a.runner.reply_with("tmux capture-pane", |calls| {
            let pasted = calls.iter().any(|c| c.starts_with("tmux paste-buffer"));
            let enters = calls
                .iter()
                .filter(|c| c.starts_with("tmux send-keys"))
                .count();
            match (pasted, enters) {
                (false, _) => EMPTY_BOX,
                (true, 0 | 1) => PASTED,
                (true, _) => WORKING,
            }
            .to_string()
        });
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true).unwrap();
        assert_eq!(outcome, Outcome::Sent, "a lost Enter is not a lost paste");

        let calls = a.runner.calls();
        let enters = positions(&calls, "tmux send-keys");
        assert_eq!(
            enters.len(),
            2,
            "the lost Enter is pressed again: {calls:?}"
        );
        assert_eq!(
            positions(&calls, "tmux paste-buffer").len(),
            1,
            "a paste that showed is never pasted twice (R6d): {calls:?}"
        );
        assert!(
            positions(&calls, "tmux capture-pane")
                .iter()
                .any(|&c| enters[0] < c && c < enters[1]),
            "the retry follows a read showing the first Enter was lost: {calls:?}"
        );
        assert!(!a.dir.is_awaiting(), "the retry worked: no notice");
    }

    /// R4 (revision 1): the pane never changes after Enter, not even after the retry: the worker
    /// stops after two Enters, returns an error naming the pane, and leaves the task's awaiting
    /// marker as a question (not a notice: a notice is a dialog, which `say` refuses) naming the
    /// pane and saying `iter session say` sends it, so the board and `session last` show it
    /// waiting and the orchestrator can resend it. Fails today: one Enter, Ok, no marker.
    #[test]
    fn a_twice_lost_enter_is_an_error_and_a_question() {
        let a = arrange_paste("paste-412-lost");
        a.runner
            .reply_in_turn("tmux capture-pane", &[EMPTY_BOX, PASTED]);
        let tmux = TmuxClient::new(&a.runner, false);
        let err = paste(&a.app, &tmux, &a.session, "claude", "complete", true)
            .expect_err("an unsent prompt is not success");

        let calls = a.runner.calls();
        assert_eq!(
            positions(&calls, "tmux send-keys").len(),
            2,
            "one Enter and one retry, no more: {calls:?}"
        );
        assert_eq!(
            positions(&calls, "tmux paste-buffer").len(),
            1,
            "a paste still in the box is not pasted again (R6d): {calls:?}"
        );
        let target = iter_core::tmux::window_target(&a.session, "claude");
        let text = err.to_string();
        assert!(text.contains(&target), "names the pane: {text}");
        let asked = a.dir.asked().expect("the task waits for the user");
        assert_eq!(
            asked.kind,
            AskedKind::Question,
            "say can answer it: {asked:?}"
        );
        assert!(asked.text.contains(&target), "{asked:?}");
        assert!(
            asked.text.contains("iter session say"),
            "says what sends it: {asked:?}"
        );
    }

    // ---- task 419: after `--send`, a lost paste (claude idle, empty box) is pasted again once ----

    /// How many paste-buffers `calls` holds, and how many Enters came after the last one.
    fn pastes_and_enters_since(calls: &[String]) -> (usize, usize) {
        let pasted = positions(calls, "tmux paste-buffer");
        let since = pasted.last().map_or(0, |&p| p + 1);
        let enters = positions(&calls[since..], "tmux send-keys").len();
        (pasted.len(), enters)
    }

    /// The lines of the task's `paste.log`.
    fn paste_log(a: &Arranged) -> Vec<String> {
        std::fs::read_to_string(a.dir.root().join("paste.log"))
            .expect("the worker writes paste.log in the task's folder")
            .lines()
            .map(String::from)
            .collect()
    }

    /// R6a/R7: the first paste is lost (the box stays empty, as in sessions 345 and 424); the
    /// worker pastes again once, the second paste shows, Enter is taken: Ok, outcome
    /// `SentAgain`, no marker, one paste.log line saying so. Fails today: one paste, Enter on
    /// an empty box, error and marker.
    #[test]
    fn a_lost_paste_is_pasted_again_once() {
        let a = arrange_paste("paste-419-lost-once");
        a.runner.reply_with("tmux capture-pane", |calls| {
            match pastes_and_enters_since(calls) {
                (0 | 1, _) => EMPTY_BOX,
                (_, 0) => PASTED,
                _ => WORKING,
            }
            .to_string()
        });
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true).unwrap();

        assert_eq!(outcome, Outcome::SentAgain);
        let calls = a.runner.calls();
        let pasted = positions(&calls, "tmux paste-buffer");
        assert_eq!(pasted.len(), 2, "pasted again once: {calls:?}");
        let enters = positions(&calls, "tmux send-keys");
        assert!(
            enters.iter().any(|&e| e < pasted[1]) && enters.iter().any(|&e| e > pasted[1]),
            "Enter after each paste: {calls:?}"
        );
        assert!(!a.dir.is_awaiting(), "the second paste was sent: no marker");
        let log = paste_log(&a);
        assert_eq!(log.len(), 1, "{log:?}");
        assert!(log[0].contains("pasted again"), "{log:?}");
    }

    /// R6b/R7: the box stays empty whatever is pasted: two pastes (not three), then today's
    /// error naming the pane and the question marker; paste.log has one line with the error.
    /// Fails today: one paste-buffer, no paste.log.
    #[test]
    fn a_paste_lost_twice_is_an_error_and_a_question() {
        let a = arrange_paste("paste-419-lost-twice");
        a.runner.reply_in_turn("tmux capture-pane", &[EMPTY_BOX]);
        let tmux = TmuxClient::new(&a.runner, false);
        let err = paste(&a.app, &tmux, &a.session, "claude", "complete", true)
            .expect_err("a prompt lost twice is not success");

        let calls = a.runner.calls();
        assert_eq!(
            positions(&calls, "tmux paste-buffer").len(),
            2,
            "pasted again once, no more: {calls:?}"
        );
        let target = iter_core::tmux::window_target(&a.session, "claude");
        let text = err.to_string();
        assert!(text.contains(&target), "names the pane: {text}");
        let asked = a.dir.asked().expect("the task waits for the user");
        assert_eq!(asked.kind, AskedKind::Question, "{asked:?}");
        assert!(asked.text.contains("iter session say"), "{asked:?}");
        let log = paste_log(&a);
        assert_eq!(log.len(), 1, "{log:?}");
        assert!(log[0].contains("not sent"), "the error: {log:?}");
    }

    /// R6c: the paste shows, but the Enter leaves an empty box with claude not working (the
    /// prompt was cleared, not taken): pasted again once, then sent. Fails today: the pane
    /// changed after Enter, so Ok after one paste and the prompt is lost.
    #[test]
    fn an_enter_taken_into_an_empty_box_is_pasted_again() {
        let a = arrange_paste("paste-419-emptied");
        a.runner.reply_with("tmux capture-pane", |calls| {
            match pastes_and_enters_since(calls) {
                (0, _) => EMPTY_BOX,
                (_, 0) => PASTED,
                (1, _) => EMPTY_BOX,
                _ => WORKING,
            }
            .to_string()
        });
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true).unwrap();

        assert_eq!(outcome, Outcome::SentAgain);
        let calls = a.runner.calls();
        assert_eq!(
            positions(&calls, "tmux paste-buffer").len(),
            2,
            "{calls:?}"
        );
        assert!(!a.dir.is_awaiting());
    }

    /// R6e: the empty-box check reads only the prompt line: a bare `>`/`❯`, boxed or not, is
    /// empty; typed text, a folded paste, claude working, or no prompt at all is not.
    #[test]
    fn an_input_box_is_empty_only_with_nothing_typed_and_claude_idle() {
        for pane in [
            "> ",
            "❯ ",
            "│ > │",
            "╭──────╮\n│ >    │\n╰──────╯\n  ? for shortcuts",
        ] {
            assert!(input_box_is_empty(pane), "empty: {pane:?}");
        }
        for pane in [
            "> [Pasted text #1 +40 lines]",
            "> hello",
            "│ > [Pasted text #1 +40 lines] │",
            "* Working... (esc to interrupt)\n> ",
            "",
            "$ ",
        ] {
            assert!(!input_box_is_empty(pane), "not empty: {pane:?}");
        }
    }

    // ---- task 412, revision 1: `session say` sends whenever claude idles at its input ----

    /// A pane that shows what was typed into it: `before` until paste-buffer, `typed` after it
    /// until the `taken`-th Enter, then claude working.
    fn pane_taking(runner: &FakeRunner, before: &'static str, typed: &'static str, taken: usize) {
        runner.reply_with("tmux capture-pane", move |calls| {
            let pasted = calls.iter().any(|c| c.starts_with("tmux paste-buffer"));
            let enters = calls
                .iter()
                .filter(|c| c.starts_with("tmux send-keys"))
                .count();
            match (pasted, enters) {
                (_, n) if n >= taken => WORKING,
                (false, _) => before,
                (true, _) => typed,
            }
            .to_string()
        });
    }

    /// R7/R8: no marker (claude idles at an empty input box after its turn): a message is
    /// pasted and sent, read back as R6 does (the pane before the paste, and after Enter), and
    /// `sent to <label>` is printed. Fails today: refused, "not waiting".
    #[test]
    fn say_sends_to_an_idle_claude_that_is_not_waiting() {
        let a = arrange_here("say-412-idle", None, "claude", true);
        pane_taking(&a.runner, EMPTY_BOX, "> Use SQLite.", 1);
        let tmux = TmuxClient::new(&a.runner, false);
        let out = session_say(&a.app, &tmux, Some("app/Fix it"), Some("Use SQLite.")).unwrap();
        assert_eq!(out.trim_end(), format!("sent to {}", a.label));

        let calls = a.runner.calls();
        let target = iter_core::tmux::window_target(&a.session, "claude");
        let set = positions(&calls, "tmux set-buffer");
        let pasted = positions(&calls, "tmux paste-buffer");
        let enters = positions(&calls, "tmux send-keys");
        let captures = positions(&calls, "tmux capture-pane");
        assert_eq!((set.len(), pasted.len()), (1, 1), "{calls:?}");
        assert!(
            calls[set[0]].ends_with(" -- Use SQLite."),
            "{}",
            calls[set[0]]
        );
        assert_eq!(enters.len(), 1, "one Enter: claude took it: {calls:?}");
        assert_eq!(
            calls[enters[0]],
            format!("tmux send-keys -t {target} Enter")
        );
        assert!(pasted[0] < enters[0], "{calls:?}");
        assert!(
            captures.iter().any(|&c| c < pasted[0]),
            "the pane is read before the paste: {calls:?}"
        );
        assert!(
            captures.iter().any(|&c| c > enters[0]),
            "the pane is read after Enter: {calls:?}"
        );
        assert!(!a.dir.is_awaiting());
    }

    /// R6 in `say`: Enter lost twice: an error naming the pane, two Enters, and the marker set
    /// as R4 sets it (a question naming the pane and `iter session say`). Fails today: refused
    /// as not waiting.
    #[test]
    fn say_with_a_twice_lost_enter_is_an_error_and_a_question() {
        let a = arrange_here("say-412-lost", None, "claude", true);
        pane_taking(&a.runner, EMPTY_BOX, "> Use SQLite.", usize::MAX);
        let tmux = TmuxClient::new(&a.runner, false);
        let err = session_say(&a.app, &tmux, Some("app/Fix it"), Some("Use SQLite."))
            .expect_err("an unsent message is not success");
        let calls = a.runner.calls();
        let target = iter_core::tmux::window_target(&a.session, "claude");
        assert_eq!(positions(&calls, "tmux send-keys").len(), 2, "{calls:?}");
        assert!(err.to_string().contains(&target), "{err}");
        let asked = a.dir.asked().expect("the task waits for the user");
        assert_eq!(asked.kind, AskedKind::Question, "{asked:?}");
        assert!(asked.text.contains(&target), "{asked:?}");
        assert!(asked.text.contains("iter session say"), "{asked:?}");
    }

    /// R8: the input box shows an unsent paste (`[Pasted text ...`) and no message is given:
    /// only Enter is pressed (nothing pasted), `sent the pasted prompt to <label>`. Fails today:
    /// no message is no call at all (`-m` is required), and not waiting is refused.
    #[test]
    fn say_without_a_message_presses_enter_on_a_pasted_prompt() {
        let a = arrange_here("say-412-pasted", None, "claude", true);
        pane_taking(&a.runner, PASTED, PASTED, 1);
        let tmux = TmuxClient::new(&a.runner, false);
        let out = session_say(&a.app, &tmux, Some("app/Fix it"), None).unwrap();
        assert_eq!(
            out.trim_end(),
            format!("sent the pasted prompt to {}", a.label)
        );
        let calls = a.runner.calls();
        let target = iter_core::tmux::window_target(&a.session, "claude");
        assert_eq!(
            typed(&calls),
            vec![&format!("tmux send-keys -t {target} Enter")],
            "Enter only, once: {calls:?}"
        );
        assert!(!a.dir.is_awaiting());
    }

    /// R4 + R8: the paste worker lost Enter twice and left its question; the pane shows the
    /// prompt as text (no `[Pasted text`), so only the marker says it is unsent. `say` with no
    /// message presses Enter, pastes nothing more, and clears the marker. Fails today: the
    /// worker leaves no marker and `say` needs a message.
    #[test]
    fn say_without_a_message_sends_the_prompt_the_paste_worker_left_unsent() {
        let a = arrange_paste("say-412-resend");
        pane_taking(&a.runner, EMPTY_BOX, "> You lead the task \"Fix it\"", 3);
        let tmux = TmuxClient::new(&a.runner, false);
        paste(&a.app, &tmux, &a.session, "claude", "complete", true).expect_err("Enter lost twice");
        assert!(a.dir.is_awaiting(), "the worker left its question");

        let out = session_say(&a.app, &tmux, Some("app/Fix it"), None).unwrap();
        assert_eq!(
            out.trim_end(),
            format!("sent the pasted prompt to {}", a.label)
        );
        let calls = a.runner.calls();
        assert_eq!(positions(&calls, "tmux send-keys").len(), 3, "{calls:?}");
        assert_eq!(
            positions(&calls, "tmux set-buffer").len(),
            1,
            "the prompt is not pasted again: {calls:?}"
        );
        assert!(!a.dir.is_awaiting(), "sent: the marker goes");
    }

    /// R8: a message while the box holds an unsent paste is refused (it would be appended to
    /// the prompt), one line pointing at `iter session say <task>` with no message; nothing
    /// typed. Fails today: refused as "not waiting", which does not say so.
    #[test]
    fn say_with_a_message_refuses_while_a_paste_is_unsent() {
        let a = arrange_here("say-412-busy", None, "claude", true);
        a.runner.reply("tmux capture-pane", PASTED);
        let e = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some("Use SQLite."),
        )
        .unwrap_err();
        let text = one_line(&e);
        assert!(text.contains("iter session say"), "{text}");
        assert!(
            typed(&a.runner.calls()).is_empty(),
            "{:?}",
            a.runner.calls()
        );
    }

    /// R8: an empty input box and no message: refused as "nothing to send" (not as "not
    /// waiting", which today's refusal says), nothing typed. And R7: a dialog refuses a
    /// message-less say too.
    #[test]
    fn say_with_nothing_to_send_refuses() {
        let a = arrange_here("say-412-nothing", None, "claude", true);
        a.runner.reply("tmux capture-pane", EMPTY_BOX);
        let e = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            None,
        )
        .unwrap_err();
        let text = one_line(&e).to_lowercase();
        assert!(text.contains("nothing to send"), "{text}");
        assert!(!text.contains("not waiting"), "{text}");
        assert!(
            typed(&a.runner.calls()).is_empty(),
            "{:?}",
            a.runner.calls()
        );

        let a = arrange_here(
            "say-412-dialog",
            Some("notice\nClaude needs your permission to use Bash"),
            "claude",
            true,
        );
        a.runner.reply("tmux capture-pane", PASTED);
        let e = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            None,
        )
        .unwrap_err();
        assert!(one_line(&e).to_lowercase().contains("dialog"), "{e}");
        assert!(
            typed(&a.runner.calls()).is_empty(),
            "{:?}",
            a.runner.calls()
        );
        assert!(a.dir.is_awaiting());
    }
}
