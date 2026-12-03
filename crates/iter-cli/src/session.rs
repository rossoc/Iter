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

pub mod send;
#[cfg(test)]
mod test_support;

use send::{enter_taken, not_sent, program_runs, send_text, unsent};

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

    // an agent's workspace (`iter task solve`) has a worktree and no tmux session: give it one;
    // a reboot (task 444) leaves a worktree and a tmux name that is gone: resume it
    let mut adopted = None;
    let mut resumed = false;
    if let Some(existing) = db.find_session_config_by_task(task_id)? {
        let worktree_exists = |path: &str| std::path::Path::new(path).exists();
        let worktree = existing
            .worktree_path
            .as_deref()
            .filter(|path| worktree_exists(path));
        // a restart or kill leaves a row with nothing to tear down
        let tmux_gone = existing
            .tmux_session_name
            .as_deref()
            .is_some_and(|name| !tmux.session_exists(name));
        match (&existing.tmux_session_name, worktree, existing.id) {
            (None, Some(_), _) if project.tmux => adopted = Some(existing),
            (Some(old), Some(path), _) if project.tmux && tmux_gone => {
                eprintln!(
                    "note: resuming '{task_ref}': its tmux session '{old}' is gone, its worktree {path} is kept"
                );
                resumed = true;
                adopted = Some(existing);
            }
            // only a row whose tmux session and worktree are both gone is dropped
            (_, None, Some(id)) if tmux_gone => {
                db.delete::<SessionConfig>(id)?;
                eprintln!(
                    "note: dropped a stale session for '{task_ref}' (its tmux session and worktree are gone)"
                );
            }
            _ => return Err(IterError::SessionAlreadyExists(task_ref.to_string())),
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
        say(match resumed {
            true => format!("session '{tmux_session_name}' started again in its worktree"),
            false => started_line(&tmux_session_name, adopt),
        });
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
    // nor may the transcript its claude was interrupted in (task 425)
    if let Ok(dir) = iter_core::agent::taskdir::of(db, &project, &task) {
        let _ = dir.set_awaiting(None);
        let _ = dir.forget_transcript();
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
        let windows = &iter_core::config::config().session.windows;
        let windows = match resumed {
            true => resumed_windows(windows),
            false => windows.clone(),
        };
        open_windows(tmux, name, &cwd, &windows, send);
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

/// The windows of a session the reboot killed (task 444): each claude window runs `claude
/// --continue`, so the conversation in that worktree comes back, and pastes the short `resume`
/// instruction in place of its own; a window without a paste still gets none.
fn resumed_windows(windows: &[WindowConfig]) -> Vec<WindowConfig> {
    windows
        .iter()
        .map(|window| match window.command.as_deref() {
            Some(command) if runs_claude(command) => WindowConfig {
                name: window.name.clone(),
                command: Some(resumed_command(command)),
                paste: window.paste.as_ref().map(|_| "resume".to_string()),
            },
            _ => window.clone(),
        })
        .collect()
}

/// Whether a window's command starts claude: its first word is `claude`.
fn runs_claude(command: &str) -> bool {
    command.split_whitespace().next() == Some("claude")
}

/// The command that brings back the conversation a claude window's `command` held in its
/// worktree: a session the reboot killed (task 444) and a claude window tmux-resurrect restored
/// as a shell (task 449) both run it.
fn resumed_command(command: &str) -> String {
    format!("{command} --continue")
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

/// What the claude of the task waits for: the marker's content, or the question an Esc left
/// (task 425), when the task is Awaiting (its tmux session exists), else none.
fn waiting_on(
    app: &App,
    tmux: &dyn Multiplexer,
    project: &Project,
    task: &Task,
) -> Result<Option<Asked>> {
    if iter_core::agent::state::task_state(&app.db, tmux, task)? != TaskState::Awaiting {
        return Ok(None);
    }
    Ok(iter_core::agent::taskdir::of(&app.db, project, task)?.waiting())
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
fn claude_window() -> Option<WindowConfig> {
    iter_core::config::config()
        .session
        .windows
        .iter()
        .find(|w| w.command.as_deref().is_some_and(runs_claude))
        .cloned()
}

/// `iter session say`: sends to the claude of the task's session whenever it idles at its
/// input. With a message, pastes it into the claude window and presses Enter once it shows;
/// with none, presses Enter on a prompt pasted there but unsent (iter's own lost-Enter marker,
/// or the box showing `[Pasted text`). Enter is checked and pressed once more when lost (a
/// twice-lost one leaves the marker and fails); sent, the marker goes, so the same answer is
/// never sent twice. A claude window that runs only its shell (tmux-resurrect restored it), or
/// that is missing (`iter internal restore` started the session again bare), in a session whose
/// worktree lives gets claude back first, resumed ([`resume_in_shell`]). Refused, with nothing
/// typed, when the session is gone, a dialog is open (typed letters would pick a choice), no
/// window runs claude or claude no longer runs in it (or its window is missing) and its worktree
/// is gone (the text would run in its shell), a message would be added to an unsent paste, or
/// there is nothing to send.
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
    let target = iter_core::tmux::window_target(&session, &window.name);
    let current = tmux.pane_command(&target);
    if !program_runs(current.as_deref()) {
        // the session lives (checked above), so no answer is no such window: `iter internal
        // restore` started the session again bare (task 452); an answer is a shell
        // tmux-resurrect restored there (task 449). Either way claude comes back in a worktree
        // that lives, else the text would go nowhere or run in the shell
        let missing = current.is_none();
        return match live_worktree(app, &task)? {
            Some(worktree) => {
                let resumed = Resumed {
                    project: &project,
                    task: &task,
                    label: &label,
                    window: &window,
                    target: &target,
                    worktree: &worktree,
                    missing,
                };
                resume_in_shell(app, tmux, &session, &resumed, message)
            }
            None if missing => Err(refused(format!(
                "'{session}' has no claude window ('{target}') and its worktree is gone, so claude cannot be resumed there: nothing was sent"
            ))),
            None => Err(refused(format!(
                "claude no longer runs in '{target}': the text would run in its shell, so nothing was sent"
            ))),
        };
    }
    let dir = iter_core::agent::taskdir::of(&app.db, &project, &task)?;
    let before = tmux.capture_pane(&target);
    let unsent = unsent(asked.as_ref(), before.as_deref());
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
            enter_taken(tmux, &target, &dir)?,
            format!("sent the pasted prompt to {label}"),
        ),
        (false, Some(text)) => {
            let buffer = format!("iter-say-{}", task.id());
            (
                send_text(tmux, &target, &buffer, text, before, &dir)?,
                format!("sent to {label}"),
            )
        }
    };
    if !entered.taken {
        return Err(not_sent(app, &project, &task, &label, &target)?);
    }
    dir.set_awaiting(None)?;
    // answered: an Esc before it no longer counts (task 425), before the prompt's hook says so
    dir.restamp_transcript()?;
    Ok(done)
}

/// The worktree of the task's session row, when it names one that is there.
fn live_worktree(app: &App, task: &Task) -> Result<Option<String>> {
    Ok(app
        .db
        .find_session_config_by_task(task.id())?
        .and_then(|c| c.worktree_path)
        .filter(|path| std::path::Path::new(path).is_dir()))
}

/// The note `iter internal restore` prints for the tmux session `session` of `task` when its
/// worktree lives and its claude window runs only its shell (task 449) or is missing (task 452:
/// restore started the session again bare): which window, and the `iter session say` that
/// resumes claude there. Nothing is typed: a restore never starts claude in many sessions at
/// once without the user asking.
pub(crate) fn restored_note(
    app: &App,
    tmux: &dyn Multiplexer,
    project: &Project,
    task: &Task,
    session: &str,
) -> Result<Option<String>> {
    let Some(window) = claude_window() else {
        return Ok(None);
    };
    let target = iter_core::tmux::window_target(session, &window.name);
    // the caller saw the session live, so no answer is no such window
    let current = tmux.pane_command(&target);
    if program_runs(current.as_deref()) || live_worktree(app, task)?.is_none() {
        return Ok(None);
    }
    let say = format!(
        "iter session say {}",
        iter_core::process::shell_word(&task.label(project).to_string())
    );
    let command = resumed_command(window.command.as_deref().unwrap_or("claude"));
    Ok(Some(match current {
        Some(_) => {
            format!("note: claude is not running in '{target}': `{say}` resumes it ({command})")
        }
        None => format!("note: '{session}' has no claude window: `{say}` creates it ({command})"),
    }))
}

/// A claude window tmux-resurrect restored as a shell (task 449), or missing from a session
/// `iter internal restore` started again bare (task 452), in a session whose worktree lives.
struct Resumed<'a> {
    project: &'a Project,
    task: &'a Task,
    label: &'a str,
    window: &'a WindowConfig,
    target: &'a str,
    worktree: &'a str,
    /// No such window in the session: it is created, not respawned.
    missing: bool,
}

/// `session say` to a claude window that runs only its shell (task 449) or is not there (task
/// 452): replaces the shell with, or opens the window running, the window's command resumed
/// (`claude --continue`, as a session the reboot killed runs it) in the worktree, waits for
/// claude and its input box, then pastes ONE prompt, the `resume` instruction with `message`
/// after it (a blank line between), and sends it as `say` sends.
fn resume_in_shell(
    app: &App,
    tmux: &dyn Multiplexer,
    session: &str,
    resumed: &Resumed,
    message: Option<&str>,
) -> Result<String> {
    let Resumed {
        project,
        task,
        label,
        window,
        target,
        worktree,
        missing,
    } = *resumed;
    // rendered first: an instruction that will not render leaves the shell as it was
    let resume =
        iter_core::agent::task_prompt::prompt_text(app, Some(label), "resume", None, true)?;
    let text = match message {
        Some(message) => format!("{}\n\n{message}", resume.trim_end()),
        None => resume.trim_end().to_string(),
    };
    let command = resumed_command(window.command.as_deref().unwrap_or("claude"));
    let dir = iter_core::agent::taskdir::of(&app.db, project, task)?;
    let how = if missing {
        tmux.new_window(session, &window.name, worktree, Some(&command))?;
        format!("created the missing window '{target}' and resumed claude there")
    } else {
        tmux.respawn_window(target, worktree, &command)?;
        format!("resumed claude in '{target}'")
    };
    send::wait_for_program(tmux, target, &window.name, "resume")?;
    let before = send::wait_for_box(tmux, target);
    let buffer = format!("iter-say-{}", task.id());
    let entered = send_text(tmux, target, &buffer, &text, before, &dir)?;
    if !entered.taken {
        return Err(not_sent(app, project, task, label, target)?);
    }
    dir.set_awaiting(None)?;
    dir.restamp_transcript()?;
    Ok(match message {
        Some(_) => {
            format!("{how} ({command}) and sent it the resume prompt and the message for {label}")
        }
        None => format!("{how} ({command}) and sent it the resume prompt for {label}"),
    })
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
    use super::send::paste;
    use super::test_support::*;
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

    // ---- task 444: restart a session after a reboot ----

    /// A task's row as a reboot leaves it: it names the tmux session `web/<id> login` (gone with
    /// the server) and a worktree holding an uncommitted file. The project wants branches, so a
    /// `session new` that made a fresh workspace would call git on `base_path` (no repository).
    /// Gives back the app, the task id, the worktree and the uncommitted file.
    fn rebooted(tag: &str) -> (App, i64, std::path::PathBuf, std::path::PathBuf) {
        let worktree = fixtures::scratch(tag);
        std::fs::create_dir_all(&worktree).unwrap();
        let file = worktree.join("half-done.rs");
        std::fs::write(&file, "fn wip() {}\n").unwrap();
        let app = App::with_db(fixtures::db());
        let project = Project {
            github: true,
            tmux: true,
            auto_branch: true,
            base_path: fixtures::scratch(&format!("{tag}-base"))
                .display()
                .to_string(),
            ..fixtures::project("web")
        };
        let project_id = app.db.insert(&project).unwrap();
        let task_id = fixtures::add_task(&app.db, project_id, "login");
        app.db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: Some(format!("web/{task_id} login")),
                github_branch: Some(format!("feat/{task_id}-login")),
                worktree_path: Some(worktree.display().to_string()),
            })
            .unwrap();
        (app, task_id, worktree, file)
    }

    /// R1, R2, R4 of task 444: the reboot killed the tmux server; the row names a session that
    /// is gone (`has-session` fails) and a worktree that is there. `session new -d` adopts the
    /// row (same id, branch and worktree), starts the tmux session in the worktree, names it in
    /// the row, moves the task to Wip and leaves the uncommitted file as it was; on stderr it
    /// says it resumes the session and why. Run again in a child of the test binary (scratch
    /// HOME and config, no TMUX) so its stderr can be read. Fails today: SessionAlreadyExists.
    #[test]
    fn session_new_resumes_a_session_the_reboot_killed() {
        const CHILD: &str = "ITER_TEST_444_RESUMED_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let home = fixtures::scratch("session-resume-home");
            std::fs::create_dir_all(home.join("config")).unwrap();
            let module = module_path!().split_once("::").map_or("", |(_, m)| m);
            let test = format!("{module}::session_new_resumes_a_session_the_reboot_killed");
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join("config"))
                .env("TMUX_TMPDIR", &home)
                .env_remove("TMUX")
                .output()
                .expect("the test binary runs");
            let _ = std::fs::remove_dir_all(&home);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success() && stdout.contains("1 passed"),
                "the child failed:\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
            );
            let note = stderr
                .lines()
                .find(|l| l.starts_with("note: resuming 'web/login'"))
                .unwrap_or_else(|| panic!("no resume note on stderr:\n{stderr}"));
            for piece in ["tmux session 'web/", "is gone", "worktree", "kept"] {
                assert!(note.contains(piece), "`{piece}` in {note}");
            }
            assert!(
                stderr
                    .lines()
                    .any(|l| l.starts_with("session 'web/") && l.contains("again")),
                "the started line says it was started again:\n{stderr}"
            );
            return;
        }

        let (app, task_id, worktree, file) = rebooted("session-resume");
        let before = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .unwrap();
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");

        let name = session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            true,
            true,
        )
        .expect("a row whose tmux session is gone and whose worktree lives is resumed");

        let session = format!("web/{task_id} login");
        assert_eq!(name.as_deref(), Some(session.as_str()));
        let calls = runner.calls();
        let new_session = format!("tmux new-session -d -s {session} -c {}", worktree.display());
        assert!(calls.contains(&new_session), "{calls:?}");
        let stored = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .expect("the row is kept");
        assert_eq!(stored.id, before.id, "the same row, adopted");
        assert_eq!(stored.github_branch, before.github_branch);
        assert_eq!(stored.worktree_path, before.worktree_path);
        assert_eq!(stored.tmux_session_name.as_deref(), Some(session.as_str()));
        assert_eq!(
            std::fs::read_to_string(&file).expect("the uncommitted file survives"),
            "fn wip() {}\n"
        );
        let task: Task = app.db.get(task_id).unwrap().unwrap();
        assert_eq!(task.status, TaskStatus::Wip);
        let _ = std::fs::remove_dir_all(&worktree);
    }

    /// R3 of task 444: with the default windows, a resumed session's claude window runs
    /// `claude --continue` (the conversation in that worktree comes back) and its paste worker
    /// pastes the short `resume` instruction, not `complete`. In a scratch config: the default
    /// windows, never the user's. Fails today: the row is refused.
    #[test]
    fn a_resumed_session_continues_claude_and_pastes_resume() {
        if fixtures::in_scratch_config(
            module_path!(),
            "a_resumed_session_continues_claude_and_pastes_resume",
            None,
        ) {
            return;
        }
        let (app, task_id, worktree, _) = rebooted("session-resume-claude");
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");
        PASTERS.with(|p| p.borrow_mut().clear());

        session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            true,
            true,
        )
        .expect("resumed");

        let session = format!("web/{task_id} login");
        let calls = runner.calls();
        let claude = format!(
            "tmux new-window -t ={session}: -n claude -c {} claude --continue",
            worktree.display()
        );
        assert!(calls.contains(&claude), "{calls:?}");
        assert_eq!(
            PASTERS.with(|p| p.borrow().clone()),
            [[session.as_str(), "claude", "resume"].map(String::from)]
        );
        let _ = std::fs::remove_dir_all(&worktree);
    }

    /// R6 of task 444: a row whose tmux session is still alive is still refused, and nothing is
    /// started nor the worktree touched; a row whose tmux session and worktree are both gone is
    /// still dropped, and the new session gets a fresh row.
    #[test]
    fn a_live_session_is_still_refused_and_a_dead_one_still_dropped() {
        // alive: `has-session` succeeds
        let (app, task_id, worktree, file) = rebooted("session-resume-live");
        let before = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .unwrap();
        let runner = FakeRunner::default();
        let e = session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            false,
            true,
        )
        .unwrap_err();
        assert!(matches!(e, IterError::SessionAlreadyExists(_)), "{e}");
        let calls = runner.calls();
        assert!(
            !calls.iter().any(|c| c.starts_with("tmux new-session")),
            "{calls:?}"
        );
        let after = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .unwrap();
        assert_eq!(after.id, before.id);
        assert_eq!(after.tmux_session_name, before.tmux_session_name);
        assert!(file.exists(), "the worktree is left alone");
        let _ = std::fs::remove_dir_all(&worktree);

        // both gone: the stale row is dropped and the session made afresh (no branches here,
        // so no git)
        let app = App::with_db(fixtures::db());
        let base = fixtures::scratch("session-resume-gone-base");
        let project_id = app
            .db
            .insert(&Project {
                github: false,
                tmux: true,
                base_path: base.display().to_string(),
                ..fixtures::project("web")
            })
            .unwrap();
        let task_id = fixtures::add_task(&app.db, project_id, "login");
        let stale = app
            .db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: Some(format!("web/{task_id} login")),
                github_branch: None,
                worktree_path: Some(
                    fixtures::scratch("session-resume-gone")
                        .display()
                        .to_string(),
                ),
            })
            .unwrap();
        let runner = FakeRunner::default();
        runner.fail("tmux has-session");
        session_new(
            &app,
            &TmuxClient::new(&runner, false),
            "web/login",
            None,
            false,
            false,
            true,
        )
        .expect("the stale row is dropped");
        let fresh = app
            .db
            .find_session_config_by_task(task_id)
            .unwrap()
            .unwrap();
        assert_ne!(fresh.id, Some(stale), "a fresh row");
        assert_eq!(fresh.worktree_path, None);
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

    const QUESTION: &str = "question\nShall I use Postgres or SQLite?\nSay which.";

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

    /// Task 425: the task's claude was interrupted with Esc (no hook fired): its recorded
    /// transcript ends on the interrupt entry, written after the last hook.
    fn interrupt(a: &Arranged, tag: &str) {
        let path = fixtures::scratch(tag).join("session.jsonl");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let prompt = r#"{"type":"user","message":{"role":"user","content":"Write an essay."}}"#;
        std::fs::write(&path, format!("{prompt}\n")).unwrap();
        a.dir.record_transcript(&path).unwrap();
        let after = [
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Rivers"}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},"rowSource":"harness"}"#,
            r#"{"type":"last-prompt"}"#,
            r#"{"type":"mode"}"#,
        ];
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str(&(after.join("\n") + "\n"));
        std::fs::write(&path, text).unwrap();
    }

    /// Task 425 R2: an interrupted claude waits for the user though no marker was written:
    /// `session last` says it waits with nothing recorded, not that it is not waiting. Fails
    /// today: only the marker is read.
    #[test]
    fn session_last_says_an_interrupted_claude_is_waiting() {
        let a = arrange_here("last-interrupted", None, "claude", true);
        interrupt(&a, "last-interrupted-transcript");
        let out = session_last(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
        )
        .unwrap();
        let out = out.trim();
        assert_ne!(out, format!("{} is not waiting.", a.label));
        assert!(out.to_lowercase().contains("nothing"), "{out:?}");
    }

    /// Task 425 R2, R5: Esc on a dialog leaves its notice behind (no hook fires); the interrupt
    /// makes it a question, so `session last` no longer says a dialog is open and `session say`
    /// sends instead of refusing. Fails today: the stale notice refuses.
    #[test]
    fn session_say_sends_to_a_claude_interrupted_on_a_dialog() {
        let marker = "notice\nClaude asks permission to use Bash:\ntouch made.txt";
        let a = arrange_here("say-interrupted", Some(marker), "claude", true);
        interrupt(&a, "say-interrupted-transcript");
        hook_on_enter(&a, 1);
        let tmux = TmuxClient::new(&a.runner, false);
        let last = session_last(&a.app, &tmux, Some("app/Fix it")).unwrap();
        assert!(!last.to_lowercase().contains("dialog"), "{last:?}");
        let out = session_say(&a.app, &tmux, Some("app/Fix it"), Some("Go on.")).unwrap();
        assert_eq!(out.trim_end(), format!("sent to {}", a.label));
        assert!(
            a.runner
                .calls()
                .iter()
                .any(|c| c.starts_with("tmux paste-buffer")),
            "{:?}",
            a.runner.calls()
        );
    }

    /// Decision 4: the answer is pasted bracketed into the `claude` window of exactly that
    /// session and submitted with Enter, in that order; a text starting with `-` and holding
    /// two lines arrives whole; the marker is removed. (Task 412: a second `say` is no longer
    /// refused, claude idling at its input takes a message; the pane may be read after Enter.)
    #[test]
    fn session_say_pastes_the_answer_and_presses_enter_once() {
        let a = arrange_here("say-goes", Some(QUESTION), "claude", true);
        hook_on_enter(&a, 1);
        let tmux = TmuxClient::new(&a.runner, false);
        let text = "-yes, use SQLite\nand keep the tests";
        let out = session_say(&a.app, &tmux, Some("app/Fix it"), Some(text)).unwrap();
        assert_eq!(out.trim_end(), format!("sent to {}", a.label));

        let calls = a.runner.calls();
        let target = iter_core::tmux::window_target(&a.session, "claude");
        assert!(
            calls.iter().any(|c| c.ends_with(" #{pane_current_command}")
                && c.contains(&format!(" -t {target} "))),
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

    /// Task 429, R7: `say -m` whose Enter claude took (the hook fired) reports sent and clears
    /// the marker, even though the pane still shows the unsent text when it is read (claude
    /// has not redrawn): one Enter, never "Enter was pressed twice". Fails today: an unchanged
    /// pane is a lost Enter, pressed again and then an error.
    #[test]
    fn session_say_with_a_hook_is_sent_whatever_the_pane_shows() {
        for after in [FX_MESSAGE, FX_WORKING_START] {
            let a = arrange_here("say-429-hook", Some(QUESTION), "claude", true);
            pane_after_enters(&a.runner, FX_EMPTY, FX_MESSAGE, 1, after);
            hook_on_enter(&a, 1);
            let tmux = TmuxClient::new(&a.runner, false);
            let out = session_say(&a.app, &tmux, Some("app/Fix it"), Some("Reply with YES."));

            let calls = a.runner.calls();
            assert_eq!(out.ok(), Some(format!("sent to {}", a.label)), "{calls:?}");
            assert_eq!(positions(&calls, "tmux send-keys").len(), 1, "{calls:?}");
            assert!(!a.dir.awaiting_path().exists(), "the marker is cleared");
        }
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
        hook_on_enter(&a, 1);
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

    // ---- task 449: a session tmux-resurrect restored with a shell where claude was ----

    /// A task whose tmux session lives (tmux-resurrect restored it) and whose row names a
    /// worktree, there when `worktree_lives`. The `claude` pane runs `pane` until a
    /// `respawn-pane` replaces it, then `claude`; claude takes the first Enter (its hook fires).
    /// An empty `pane` is a session with NO claude window (task 452: `iter internal restore`
    /// recreated it bare): as tmux 3.7b does, `list-panes` and `respawn-pane` on it fail
    /// ("can't find window") while `display-message` answers another pane's `zsh`, and only a
    /// `new-window` brings a pane running `claude`.
    /// The `resume` instruction is installed with the shipped ones. Gives back the task and the
    /// worktree.
    fn restored(tag: &str, pane: &'static str, worktree_lives: bool) -> (Arranged, String) {
        let notes = fixtures::scratch(tag);
        fixtures::install_instructions(&notes);
        std::fs::write(
            notes.join("instructions").join("resume.md"),
            fixtures::shipped("resume"),
        )
        .unwrap();
        let a = arrange(
            App::with_db(fixtures::db()),
            &notes,
            Some(QUESTION),
            pane,
            true,
        );
        let worktree = fixtures::scratch(&format!("{tag}-worktree"));
        if worktree_lives {
            std::fs::create_dir_all(&worktree).unwrap();
        }
        let worktree = worktree.display().to_string();
        let mut config = a
            .app
            .db
            .find_session_config_by_task(a.task_id)
            .unwrap()
            .unwrap();
        config.worktree_path = Some(worktree.clone());
        a.app.db.update(config.id.unwrap(), &config).unwrap();
        let missing = pane.is_empty();
        let started = move |calls: &[String]| {
            calls.iter().any(|c| {
                c.starts_with("tmux new-window")
                    || (!missing && c.starts_with("tmux respawn-pane"))
            })
        };
        if missing {
            a.runner.fail("tmux respawn-pane");
            // tmux 3.7b: list-panes on a missing window fails ("can't find window")...
            a.runner
                .fail_while("tmux list-panes", move |calls| !started(calls));
        }
        // ...but display-message falls back to another pane of the session, exit 0: the shell
        // of the window the bare session came with
        let answer = move |calls: &[String]| {
            match started(calls) {
                true => "claude",
                false if missing => "zsh",
                false => pane,
            }
            .to_string()
        };
        a.runner.reply_with("tmux display-message -p -t", answer);
        a.runner.reply_with("tmux list-panes", answer);
        hook_on_enter(&a, 1);
        (a, worktree)
    }

    /// R1, R5 of task 449: the claude window runs only a shell and the worktree lives. `say -m`
    /// replaces the shell with `claude --continue` in the worktree (`respawn-pane -k -c`, the
    /// command #444's resumed windows run), then pastes ONE prompt, the `resume` instruction and
    /// the message after it, and sends it with Enter; the marker goes. In a scratch config (the
    /// default windows: the command is `claude`). Fails today: refused, "claude no longer runs".
    #[test]
    fn session_say_resumes_claude_in_a_shell_window() {
        if fixtures::in_scratch_config(
            module_path!(),
            "session_say_resumes_claude_in_a_shell_window",
            None,
        ) {
            return;
        }
        let (a, worktree) = restored("say-449-resume", "zsh", true);
        let message = "Ship the fix.";
        let out = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some(message),
        );
        let calls = a.runner.calls();
        let out = out.unwrap_or_else(|e| panic!("{e}: {calls:?}"));
        assert!(out.to_lowercase().contains("resum"), "{out:?}");

        let target = iter_core::tmux::window_target(&a.session, "claude");
        let respawn = format!("tmux respawn-pane -k -t {target} -c {worktree} claude --continue");
        let respawned = calls
            .iter()
            .position(|c| *c == respawn)
            .unwrap_or_else(|| panic!("{respawn}: {calls:?}"));
        let sets = positions(&calls, "tmux set-buffer");
        assert_eq!(sets.len(), 1, "one prompt: {calls:?}");
        let set = &calls[sets[0]];
        assert!(
            respawned < sets[0],
            "claude starts before the paste: {calls:?}"
        );
        let resume = set
            .find("restarted")
            .unwrap_or_else(|| panic!("the resume instruction: {set}"));
        assert!(set.contains("Fix it"), "rendered for the task: {set}");
        assert!(
            set.ends_with(&format!("\n\n{message}")) && resume < set.len() - message.len(),
            "the message after the resume instruction, a blank line between: {set}"
        );
        let pasted = positions(&calls, "tmux paste-buffer");
        assert_eq!(pasted.len(), 1, "{calls:?}");
        assert!(
            calls[pasted[0]].ends_with(&format!("-t {target}")),
            "{calls:?}"
        );
        assert_eq!(
            typed(&calls).last().map(|c| c.as_str()),
            Some(format!("tmux send-keys -t {target} Enter").as_str()),
            "sent with Enter: {calls:?}"
        );
        assert!(!a.dir.awaiting_path().exists(), "the marker is cleared");
        let _ = std::fs::remove_dir_all(&worktree);
    }

    /// R1 of task 449: without -m, the resumed claude gets the `resume` instruction alone, sent;
    /// not "nothing to send". Fails today: refused, "claude no longer runs".
    #[test]
    fn session_say_without_a_message_resumes_with_resume_alone() {
        if fixtures::in_scratch_config(
            module_path!(),
            "session_say_without_a_message_resumes_with_resume_alone",
            None,
        ) {
            return;
        }
        let (a, worktree) = restored("say-449-bare", "zsh", true);
        let out = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            None,
        );
        let calls = a.runner.calls();
        out.unwrap_or_else(|e| panic!("{e}: {calls:?}"));
        assert_eq!(positions(&calls, "tmux respawn-pane").len(), 1, "{calls:?}");
        let sets = positions(&calls, "tmux set-buffer");
        assert_eq!(sets.len(), 1, "{calls:?}");
        assert!(calls[sets[0]].contains("restarted"), "{}", calls[sets[0]]);
        assert!(
            typed(&calls).last().is_some_and(|c| c.ends_with("Enter")),
            "sent with Enter: {calls:?}"
        );
        assert!(!a.dir.awaiting_path().exists(), "the marker is cleared");
        let _ = std::fs::remove_dir_all(&worktree);
    }

    /// R2 of task 449: a window that runs claude is sent to as before, though the worktree
    /// lives: no respawn, and the buffer holds the message alone (no resume instruction).
    #[test]
    fn session_say_to_a_running_claude_does_not_resume() {
        let (a, worktree) = restored("say-449-running", "claude", true);
        let out = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some("Ship the fix."),
        )
        .unwrap();
        assert_eq!(out.trim_end(), format!("sent to {}", a.label));
        let calls = a.runner.calls();
        assert!(
            positions(&calls, "tmux respawn-pane").is_empty(),
            "{calls:?}"
        );
        let sets = positions(&calls, "tmux set-buffer");
        assert_eq!(sets.len(), 1, "{calls:?}");
        assert!(
            calls[sets[0]].ends_with(" -- Ship the fix."),
            "{}",
            calls[sets[0]]
        );
        let _ = std::fs::remove_dir_all(&worktree);
    }

    /// R3 of task 449: a shell in the claude window and the worktree gone: refused as before,
    /// nothing respawned nor typed, still waiting. (Guard: passes today.)
    #[test]
    fn session_say_to_a_shell_with_its_worktree_gone_is_refused() {
        let (a, _) = restored("say-449-gone", "zsh", false);
        let e = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some("Ship the fix."),
        )
        .unwrap_err();
        assert!(one_line(&e).contains("claude no longer runs"), "{e}");
        let calls = a.runner.calls();
        assert!(
            positions(&calls, "tmux respawn-pane").is_empty(),
            "{calls:?}"
        );
        assert!(typed(&calls).is_empty(), "{calls:?}");
        assert!(a.dir.is_awaiting());
    }

    // ---- task 452: a restored session with no claude window at all ----

    /// R1 of task 452: the session lives but has NO claude window (`iter internal restore`
    /// recreated it bare) and the worktree lives. `say -m x` opens the window with `new-window
    /// -t =<session>: -n claude -c <worktree> claude --continue`, no respawn-pane, then pastes
    /// ONE prompt, the `resume` instruction and x after a blank line, into that window and sends
    /// it with Enter; the output says it created the window. Fails today: `respawn-pane` on the
    /// missing window, tmux's "can't find window" (#451).
    #[test]
    fn session_say_creates_a_missing_claude_window() {
        if fixtures::in_scratch_config(
            module_path!(),
            "session_say_creates_a_missing_claude_window",
            None,
        ) {
            return;
        }
        let (a, worktree) = restored("say-452-missing", "", true);
        let message = "Ship the fix.";
        let out = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some(message),
        );
        let calls = a.runner.calls();
        let out = out.unwrap_or_else(|e| panic!("{e}: {calls:?}"));
        assert!(
            out.contains("created"),
            "says the window was created: {out:?}"
        );
        assert!(out.to_lowercase().contains("resum"), "{out:?}");

        let new_window = format!(
            "tmux new-window -t ={}: -n claude -c {worktree} claude --continue",
            a.session
        );
        let created = calls
            .iter()
            .position(|c| *c == new_window)
            .unwrap_or_else(|| panic!("{new_window}: {calls:?}"));
        assert_eq!(positions(&calls, "tmux new-window").len(), 1, "{calls:?}");
        assert!(
            positions(&calls, "tmux respawn-pane").is_empty(),
            "no respawn of a window that is not there: {calls:?}"
        );
        let sets = positions(&calls, "tmux set-buffer");
        assert_eq!(sets.len(), 1, "one prompt: {calls:?}");
        assert!(
            created < sets[0],
            "claude starts before the paste: {calls:?}"
        );
        let set = &calls[sets[0]];
        let resume = set
            .find("restarted")
            .unwrap_or_else(|| panic!("the resume instruction: {set}"));
        assert!(set.contains("Fix it"), "rendered for the task: {set}");
        assert!(
            set.ends_with(&format!("\n\n{message}")) && resume < set.len() - message.len(),
            "the message after the resume instruction, a blank line between: {set}"
        );
        let target = iter_core::tmux::window_target(&a.session, "claude");
        let pasted = positions(&calls, "tmux paste-buffer");
        assert_eq!(pasted.len(), 1, "{calls:?}");
        assert!(
            calls[pasted[0]].ends_with(&format!("-t {target}")),
            "{calls:?}"
        );
        assert_eq!(
            typed(&calls).last().map(|c| c.as_str()),
            Some(format!("tmux send-keys -t {target} Enter").as_str()),
            "sent with Enter: {calls:?}"
        );
        assert!(!a.dir.awaiting_path().exists(), "the marker is cleared");
        let _ = std::fs::remove_dir_all(&worktree);
    }

    /// R2 of task 452: without -m, the created window's claude gets the `resume` instruction
    /// alone, sent. Fails today: `respawn-pane` on the missing window fails.
    #[test]
    fn session_say_without_a_message_creates_the_window_with_resume_alone() {
        if fixtures::in_scratch_config(
            module_path!(),
            "session_say_without_a_message_creates_the_window_with_resume_alone",
            None,
        ) {
            return;
        }
        let (a, worktree) = restored("say-452-bare", "", true);
        let out = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            None,
        );
        let calls = a.runner.calls();
        out.unwrap_or_else(|e| panic!("{e}: {calls:?}"));
        assert_eq!(positions(&calls, "tmux new-window").len(), 1, "{calls:?}");
        assert!(
            positions(&calls, "tmux respawn-pane").is_empty(),
            "{calls:?}"
        );
        let sets = positions(&calls, "tmux set-buffer");
        assert_eq!(sets.len(), 1, "{calls:?}");
        let set = &calls[sets[0]];
        assert!(set.contains("restarted"), "{set}");
        assert!(
            !set.contains("\n\nShip"),
            "no message was given, none is added: {set}"
        );
        assert!(
            typed(&calls).last().is_some_and(|c| c.ends_with("Enter")),
            "sent with Enter: {calls:?}"
        );
        assert!(!a.dir.awaiting_path().exists(), "the marker is cleared");
        let _ = std::fs::remove_dir_all(&worktree);
    }

    /// R3 of task 452 (closes #451): no claude window and the worktree gone: refused with a
    /// message that names the missing window, not tmux's raw "can't find window"; nothing
    /// created, respawned nor typed; still waiting. Fails today: refused as "claude no longer
    /// runs in ...", which reads as if a window were there.
    #[test]
    fn session_say_to_a_missing_window_with_its_worktree_gone_is_refused() {
        let (a, _) = restored("say-452-gone", "", false);
        let e = session_say(
            &a.app,
            &TmuxClient::new(&a.runner, false),
            Some("app/Fix it"),
            Some("Ship the fix."),
        )
        .unwrap_err();
        let said = one_line(&e);
        assert!(said.contains("no claude window"), "{said}");
        assert!(!said.contains("can't find window"), "{said}");
        let calls = a.runner.calls();
        for kind in ["tmux new-window", "tmux respawn-pane"] {
            assert!(positions(&calls, kind).is_empty(), "{kind}: {calls:?}");
        }
        assert!(typed(&calls).is_empty(), "{calls:?}");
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

    // ---- task 412, revision 1: `session say` sends whenever claude idles at its input ----

    /// R7/R8: no marker (claude idles at an empty input box after its turn): a message is
    /// pasted and sent, read back as R6 does (the pane before the paste, and after Enter), and
    /// `sent to <label>` is printed. Fails today: refused, "not waiting".
    #[test]
    fn say_sends_to_an_idle_claude_that_is_not_waiting() {
        let a = arrange_here("say-412-idle", None, "claude", true);
        pane_taking(&a.runner, EMPTY_BOX, "> Use SQLite.", 1);
        hook_on_enter(&a, 1);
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
        hook_on_enter(&a, 1);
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
        hook_on_enter(&a, 3);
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
