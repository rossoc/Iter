//! Typing into a session's claude: the paste worker (`iter internal paste`) and the send that
//! `paste --send` and `session say` share (paste, wait for it to show, Enter, check, retry).

use iter_core::agent::taskdir::{Asked, AskedKind};
use iter_core::app::App;
use iter_core::db::Table;
use iter_core::error::{IterError, Result};
use iter_core::models::{Project, Task};
use iter_core::tmux::Multiplexer;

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
pub(super) fn program_runs(current: Option<&str>) -> bool {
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

/// Pastes `text` into `target`; with `send`, sends it as [`send_text`] does, and pastes it once more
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
pub(super) struct Entered {
    pub(super) taken: bool,
    pane: Option<String>,
}

/// Puts `text` in `buffer`, pastes it bracketed into `target`, which showed `before` (none: not
/// read), and presses Enter once the paste shows, checked as [`enter_taken`] checks it.
pub(super) fn send_text(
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
pub(super) fn enter_taken(
    tmux: &dyn Multiplexer,
    target: &str,
    shown: Option<String>,
) -> Result<Entered> {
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
pub(super) fn not_sent(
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

/// Whether claude's input box holds a prompt pasted but not sent: the task's marker is the one
/// [`not_sent`] leaves, or the pane `pane` shows an unsent paste.
pub(super) fn unsent(asked: Option<&Asked>, pane: Option<&str>) -> bool {
    asked.is_some_and(is_unsent_note) || pane.is_some_and(shows_an_unsent_paste)
}

/// Whether the pane's input box holds a paste not yet sent: Claude Code folds one to
/// `[Pasted text #1 +N lines]` there. Only the last lines are looked at (the box and the status
/// under it), so an older paste further up the screen does not count.
fn shows_an_unsent_paste(pane: &str) -> bool {
    tail(pane).iter().any(|line| line.contains("[Pasted text"))
}

/// Whether the pane's input box is empty and claude idle: a line of its last ones is only the
/// prompt mark (`>` or `❯`, maybe inside the box's `│ … │`) and none says claude works (`esc to
/// interrupt`). Strict: anything else, a pane with no such line included, is not empty.
pub(super) fn input_box_is_empty(pane: &str) -> bool {
    let tail = tail(pane);
    let bare = |line: &&str| {
        let line = line.trim().trim_matches('│').trim();
        line == ">" || line == "❯"
    };
    !tail.iter().any(|line| line.contains("esc to interrupt")) && tail.iter().any(bare)
}

/// The last lines of the claude pane: its input box and the status under it.
fn tail(pane: &str) -> Vec<&str> {
    let lines: Vec<&str> = pane.lines().collect();
    lines[lines.len().saturating_sub(PANE_TAIL)..].to_vec()
}

/// How many last lines of the claude pane [`tail`] gives.
const PANE_TAIL: usize = 8;
