//! Typing into a session's claude: the paste worker (`iter internal paste`) and the send that
//! `paste --send` and `session say` share (paste, wait for it to show, Enter, check, retry).

use iter_core::agent::taskdir::{Asked, AskedKind, TaskDir};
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
pub(super) fn wait_for_program(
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
/// when the first paste was lost (claude idle at an empty input box after Enter, seen so on
/// [`LOST_POLLS`] more reads: sessions 345 and 424 sat so). Sent at neither try, the task is left
/// the question [`not_sent`] leaves (the paste is still in the box) or, lost twice, the one
/// [`lost_twice`] leaves.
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
    let dir = iter_core::agent::taskdir::of(&app.db, project, task)?;
    // read before the paste, so the paste can be seen landing; claude's box is waited for first
    let before = wait_for_box(tmux, target);
    let mut entered = send_text(tmux, target, &buffer, text, before, &dir)?;
    let mut outcome = Outcome::Sent;
    if !entered.taken && lost(tmux, target, entered.pane.as_deref()) {
        entered = send_text(tmux, target, &buffer, text, entered.pane, &dir)?;
        outcome = Outcome::SentAgain;
        if !entered.taken && lost(tmux, target, entered.pane.as_deref()) {
            let label = task.label(project).to_string();
            return Err(lost_twice(app, project, task, &label, target)?);
        }
    }
    if !entered.taken {
        let label = task.label(project).to_string();
        return Err(not_sent(app, project, task, &label, target)?);
    }
    Ok(outcome)
}

/// How many reads the first paste waits for claude's input box (15 s).
const BOX_POLLS: usize = 60;

/// Reads the pane until it shows claude's empty input box (the splash and the trust dialog show
/// none), at most [`BOX_POLLS`] reads: a paste into a claude still booting is lost or typed into
/// a dialog. Gives back the last pane read (none: it cannot be read, so nothing is waited for);
/// the box never showing, the paste comes anyway.
pub(super) fn wait_for_box(tmux: &dyn Multiplexer, target: &str) -> Option<String> {
    let mut pane = tmux.capture_pane(target);
    for _ in 0..BOX_POLLS {
        if pane.as_deref().is_none_or(input_box_is_empty) {
            break;
        }
        std::thread::sleep(SEND_POLL);
        pane = tmux.capture_pane(target);
    }
    pane
}

/// How many more reads after Enter's last one must show the box empty and claude idle before
/// the paste counts as lost (1 s): a box empty for a read while claude starts is not.
const LOST_POLLS: usize = 4;

/// Whether the paste was lost: `pane`, the last read after Enter, shows an empty input box with
/// claude idle, and so do [`LOST_POLLS`] further reads. Any read showing claude working, a paste
/// or typed text (or none) says it was not; only a pane already looking lost is read again.
fn lost(tmux: &dyn Multiplexer, target: &str, pane: Option<&str>) -> bool {
    pane.is_some_and(input_box_is_empty)
        && (0..LOST_POLLS).all(|_| {
            std::thread::sleep(SEND_POLL);
            tmux.capture_pane(target)
                .as_deref()
                .is_some_and(input_box_is_empty)
        })
}

/// How often the pane is read while a paste lands and after Enter.
const SEND_POLL: std::time::Duration = if cfg!(test) {
    std::time::Duration::ZERO
} else {
    std::time::Duration::from_millis(250)
};
/// How many reads a paste is given to show and hold still (10 s), before Enter is pressed anyway.
const SETTLE_POLLS: usize = 40;
/// How many reads claude is given to fire a hook after an Enter (5 s; a real one fires in
/// ~50 ms, UserPromptSubmit).
const HOOK_POLLS: usize = 20;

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
    dir: &TaskDir,
) -> Result<Entered> {
    tmux.set_buffer(buffer, text)?;
    tmux.paste_buffer(buffer, target)?;
    if let Some(before) = before {
        paste_shown(tmux, target, &before);
    }
    enter_taken(tmux, target, dir)
}

/// What the task's transcript record says now: its text and when it was written. Every iter
/// hook rewrites it, UserPromptSubmit the first, ~50 ms after Enter.
fn record_stamp(dir: &TaskDir) -> (Option<String>, Option<std::time::SystemTime>) {
    let path = dir.transcript_record_path();
    (
        std::fs::read_to_string(&path).ok(),
        std::fs::metadata(&path).and_then(|m| m.modified()).ok(),
    )
}

/// Presses Enter in `target` and checks claude took it: a hook rewrote the task's transcript
/// record within [`HOOK_POLLS`] reads. A pane change alone is not taken (a redraw of the
/// pasted prompt is one). No hook, Enter is pressed once more, unless the pane shows an empty
/// idle box (the paste is gone, Enter would do nothing); still none, not taken.
pub(super) fn enter_taken(tmux: &dyn Multiplexer, target: &str, dir: &TaskDir) -> Result<Entered> {
    let mut pane = None;
    for _ in 0..2 {
        let stamp = record_stamp(dir);
        tmux.press_enter(target)?;
        for _ in 0..HOOK_POLLS {
            std::thread::sleep(SEND_POLL);
            pane = tmux.capture_pane(target);
            if record_stamp(dir) != stamp {
                return Ok(Entered { taken: true, pane });
            }
        }
        if record_stamp(dir) != stamp {
            return Ok(Entered { taken: true, pane });
        }
        if pane.as_deref().is_some_and(input_box_is_empty) {
            break;
        }
    }
    Ok(Entered { taken: false, pane })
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

/// A paste lost twice (claude idle at an empty input box after each): the task is marked waiting
/// on a question saying the prompt was lost and that `session say -m` sends a message. It does
/// not start with [`UNSENT`], so `say` with no message refuses (nothing is in the box to send)
/// rather than pressing Enter on an empty box. And the error saying so.
fn lost_twice(
    app: &App,
    project: &Project,
    task: &Task,
    label: &str,
    target: &str,
) -> Result<IterError> {
    let say = format!(
        "iter session say {} -m \"<text>\"",
        iter_core::process::shell_word(label)
    );
    let note = format!(
        "iter: the prompt pasted into '{target}' was lost twice: claude's input box is empty and claude idle; `{say}` sends a message"
    );
    iter_core::agent::taskdir::of(&app.db, project, task)?
        .set_awaiting(Some(&Asked::new(AskedKind::Question, &note)))?;
    Ok(IterError::CommandFailed(format!(
        "the prompt pasted into '{target}' was lost (pasted twice, claude's input box stayed empty): `{say}` sends a message"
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
/// prompt mark (`>` or `❯`, maybe inside the box's `│ … │`), or the mark and Claude Code's
/// placeholder (`Try "…`), and claude does not work ([`claude_works`]: its box is empty then
/// too). Strict: anything else, a pane with no such line included, is not empty.
fn input_box_is_empty(pane: &str) -> bool {
    let tail = tail(pane);
    let bare = |line: &&str| {
        let line = line.trim().trim_matches('│').trim();
        line.strip_prefix('>')
            .or_else(|| line.strip_prefix('❯'))
            .map(str::trim)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("Try \""))
    };
    tail.iter().any(bare) && !claude_works(pane)
}

/// Whether claude works: one of the last lines is its spinner, `<glyph> <Word>…`
/// (`✶ Razzle-dazzling… (1s · ↓ 38 tokens)`), shown above the box. Claude Code 2.1.334 prints no
/// `esc to interrupt`. A finished turn's line (`✻ Churned for 1s`) has no ellipsis.
fn claude_works(pane: &str) -> bool {
    tail(pane).iter().any(|line| {
        let mut chars = line.trim().chars();
        let (Some(glyph), Some(' ')) = (chars.next(), chars.next()) else {
            return false;
        };
        let word = chars.as_str().split_whitespace().next().unwrap_or("");
        let word = word.strip_suffix('…').or_else(|| word.strip_suffix("..."));
        !glyph.is_alphanumeric()
            && !matches!(glyph, '>' | '❯' | '│')
            && word
                .is_some_and(|w| !w.is_empty() && w.chars().all(|c| c.is_alphabetic() || c == '-'))
    })
}

/// The last lines of the claude pane: its input box and the status under it.
fn tail(pane: &str) -> Vec<&str> {
    let lines: Vec<&str> = pane.lines().collect();
    lines[lines.len().saturating_sub(PANE_TAIL)..].to_vec()
}

/// How many last lines of the claude pane [`tail`] gives.
const PANE_TAIL: usize = 10;

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;
    use iter_core::process::fake::FakeRunner;
    use iter_core::tmux::TmuxClient;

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
        for send in [false, true] {
            let a = arrange_paste(&format!("session-paste-send-{send}"));
            // claude takes the Enter: its UserPromptSubmit hook fires (task 429)
            hook_on_enter(&a, 1);
            let runner = &a.runner;
            runner.reply("tmux display", "claude\n");
            runner.reply("tmux list-panes", "claude\n");
            let tmux = TmuxClient::new(runner, false);
            let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", send).unwrap();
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
        let a = arrange_paste("session-paste");
        let task: Task = a.app.db.get(a.task_id).unwrap().unwrap();
        let task = Task {
            description: "Paste me, do not send me.".into(),
            ..task
        };
        a.app.db.update(a.task_id, &task).unwrap();
        let wanted = iter_core::agent::task_prompt::prompt_text(
            &a.app,
            Some(&a.label),
            "complete",
            None,
            true,
        )
        .unwrap();
        assert!(wanted.contains("Paste me, do not send me."));
        let session = &a.session;
        let runner = FakeRunner::default();
        runner.reply("tmux display", "claude\n");
        runner.reply("tmux list-panes", "claude\n");

        paste(
            &a.app,
            &TmuxClient::new(&runner, false),
            session,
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
    }

    // ---- task 412: `--send` presses Enter once the paste shows, checks, retries once ----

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
        hook_on_enter(&a, 1);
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
        hook_on_enter(&a, 2);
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
        assert!(
            is_unsent_note(&asked),
            "a paste still in the box keeps the unsent marker (R10): {asked:?}"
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
        hook_after(&a, "tmux send-keys", |calls| {
            positions(calls, "tmux paste-buffer").len() == 2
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
        assert!(text.contains("lost"), "says the prompt was lost: {text}");
        let asked = a.dir.asked().expect("the task waits for the user");
        assert_eq!(asked.kind, AskedKind::Question, "{asked:?}");
        assert!(asked.text.contains("iter session say"), "{asked:?}");
        // R10 (round 2): the marker is honest: the prompt was lost, the box is empty, `-m`
        // sends a message; it is not the unsent-paste marker, on which `say` presses Enter
        assert!(asked.text.contains("lost"), "{asked:?}");
        assert!(
            asked.text.contains("-m"),
            "says -m sends a message: {asked:?}"
        );
        assert!(
            !asked.text.trim_start().starts_with(UNSENT),
            "nothing unsent is in the box: {asked:?}"
        );
        let log = paste_log(&a);
        assert_eq!(log.len(), 1, "{log:?}");
        assert!(log[0].contains("lost"), "the error: {log:?}");

        // R10: `say` with no message has nothing to send into an empty box, and types nothing
        let typed_before = typed(&a.runner.calls()).len();
        let e = super::super::session_say(&a.app, &tmux, Some(&a.label), None)
            .expect_err("no Enter on an empty box");
        assert!(e.to_string().contains("nothing to send"), "{e}");
        assert_eq!(
            typed(&a.runner.calls()).len(),
            typed_before,
            "nothing typed: {:?}",
            a.runner.calls()
        );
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
        hook_after(&a, "tmux send-keys", |calls| {
            positions(calls, "tmux paste-buffer").len() == 2
        });
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true).unwrap();

        assert_eq!(outcome, Outcome::SentAgain);
        let calls = a.runner.calls();
        assert_eq!(positions(&calls, "tmux paste-buffer").len(), 2, "{calls:?}");
        assert!(!a.dir.is_awaiting());
    }

    /// R8 (round 2): the Enter is taken, the box shows empty for one read while claude starts,
    /// then claude works: the paste was sent, so it is not pasted again (that would run the
    /// prompt twice). Fails today: one empty read is enough to paste again.
    #[test]
    fn a_box_empty_for_one_read_then_working_is_sent_once() {
        let a = arrange_paste("paste-419-empty-once");
        a.runner.reply_with("tmux capture-pane", |calls| {
            let entered = calls.iter().position(|c| c.starts_with("tmux send-keys"));
            let pasted = calls.iter().any(|c| c.starts_with("tmux paste-buffer"));
            match entered {
                None if pasted => PASTED,
                None => EMPTY_BOX,
                Some(e) if positions(&calls[e..], "tmux capture-pane").len() <= 1 => EMPTY_BOX,
                Some(_) => WORKING,
            }
            .to_string()
        });
        hook_on_enter(&a, 1);
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        let calls = a.runner.calls();
        assert_eq!(
            positions(&calls, "tmux paste-buffer").len(),
            1,
            "a box empty only while claude starts is not a lost paste: {calls:?}"
        );
        assert_eq!(outcome.ok(), Some(Outcome::Sent));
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

    /// R9 (round 2): Claude Code shows a placeholder (`Try "..."`) in an empty box; it counts
    /// as empty. Text that only starts with `Try` and no quote is typed text. Fails today: only
    /// a bare prompt mark is empty.
    #[test]
    fn claude_codes_placeholder_counts_as_an_empty_box() {
        for pane in [
            "> Try \"refactor <filepath>\"",
            "│ > Try \"fix lint errors\" │",
        ] {
            assert!(input_box_is_empty(pane), "empty: {pane:?}");
        }
        assert!(
            !input_box_is_empty("> Try harder"),
            "typed text is not the placeholder"
        );
    }

    // ---- task 429: taken = a hook fired, panes are the real ones ----

    /// R4: the pane predicates over the panes captured from a real Claude Code. Fails today:
    /// a working claude has an empty box (and no `esc to interrupt`), so it reads as empty and
    /// idle.
    #[test]
    fn the_pane_predicates_match_what_real_claude_code_shows() {
        // (name, pane, box empty and idle, unsent paste)
        let panes = [
            ("trust-dialog", FX_TRUST, false, false),
            ("booting", FX_BOOTING, true, false),
            ("empty-box", FX_EMPTY, true, false),
            ("pasted-unsent", FX_PASTED, false, true),
            ("message-unsent", FX_MESSAGE, false, false),
            ("working-start", FX_WORKING_START, false, false),
            ("working", FX_WORKING, false, false),
            ("working-tip", FX_WORKING_TIP, false, false),
            ("idle-after-turn", FX_IDLE, true, false),
        ];
        for (name, pane, empty, unsent) in panes {
            assert_eq!(
                input_box_is_empty(pane),
                empty,
                "{name}: box empty and idle"
            );
            assert_eq!(shows_an_unsent_paste(pane), unsent, "{name}: unsent paste");
        }
    }

    /// The task's paste.log lines.
    fn log_of(a: &Arranged) -> Vec<String> {
        std::fs::read_to_string(a.dir.root().join("paste.log"))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    /// R1/R2: the pane changes after Enter (claude working) but no hook ever fires: that is not
    /// taken. The worker fails, paste.log says `error:` and never `sent`. Fails today: any pane
    /// change counts as taken, so Ok and `sent`.
    #[test]
    fn a_pane_change_without_a_hook_is_not_sent() {
        let a = arrange_paste("paste-429-nohook");
        // the box holds other text after Enter: the pane changed, claude is not idle at an
        // empty box (so not a lost paste either), and no hook fired
        pane_after_enters(&a.runner, FX_EMPTY, FX_PASTED, 1, FX_MESSAGE);
        let tmux = TmuxClient::new(&a.runner, false);
        let result = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        assert!(result.is_err(), "no hook, no sent: {result:?}");
        let log = log_of(&a);
        assert_eq!(log.len(), 1, "{log:?}");
        assert!(log[0].contains("error:"), "{log:?}");
        assert!(!log[0].ends_with(": sent"), "never says sent: {log:?}");
    }

    /// R1/R2/R3: the hook fires on the first Enter and the pane afterwards shows what a claude
    /// that took the prompt shows, an empty box with a spinner, or idle after a short turn. One
    /// paste, one Enter, `sent`, no marker. Fails today: the empty box with claude "idle" reads
    /// as a lost paste and the prompt is pasted again (SentAgain).
    #[test]
    fn a_claude_that_took_the_prompt_is_never_pasted_again() {
        for (name, after) in [
            ("working-start", FX_WORKING_START),
            ("working", FX_WORKING),
            ("working-tip", FX_WORKING_TIP),
            ("idle-after-turn", FX_IDLE),
        ] {
            let a = arrange_paste(&format!("paste-429-took-{name}"));
            pane_after_enters(&a.runner, FX_EMPTY, FX_PASTED, 1, after);
            hook_on_enter(&a, 1);
            let tmux = TmuxClient::new(&a.runner, false);
            let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

            let calls = a.runner.calls();
            assert_eq!(outcome.ok(), Some(Outcome::Sent), "{name}: {calls:?}");
            assert_eq!(positions(&calls, "tmux paste-buffer").len(), 1, "{name}");
            assert_eq!(positions(&calls, "tmux send-keys").len(), 1, "{name}");
            assert!(!a.dir.is_awaiting(), "{name}");
            let log = log_of(&a);
            assert_eq!(log.len(), 1, "{log:?}");
            assert!(log[0].ends_with(": sent"), "{name}: {log:?}");
        }
    }

    /// R1: the hook fired but the pane still shows the unsent text (claude took it, and
    /// redrew nothing yet): taken all the same, one Enter. This is the false "Enter was pressed
    /// twice" seen live. Fails today: an unchanged pane is a lost Enter.
    #[test]
    fn a_hook_with_an_unchanged_pane_is_taken() {
        let a = arrange_paste("paste-429-unchanged");
        pane_after_enters(&a.runner, FX_EMPTY, FX_PASTED, 99, FX_PASTED);
        hook_on_enter(&a, 1);
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        let calls = a.runner.calls();
        assert_eq!(outcome.ok(), Some(Outcome::Sent), "{calls:?}");
        assert_eq!(positions(&calls, "tmux send-keys").len(), 1, "{calls:?}");
    }

    /// R5: with `--send` the first paste waits for the empty input box: the pane shows the
    /// trust dialog, then booting twice, then the box. Fails today: pasted at once.
    #[test]
    fn the_first_paste_waits_for_the_input_box() {
        let a = arrange_paste("paste-429-wait-box");
        a.runner.reply_with("tmux capture-pane", |calls| {
            let reads = positions(calls, "tmux capture-pane").len();
            match positions(calls, "tmux paste-buffer").last() {
                Some(_) => FX_PASTED,
                None if reads <= 1 => FX_TRUST,
                None if reads <= 3 => FX_BOOTING_NO_BOX,
                None => FX_EMPTY,
            }
            .to_string()
        });
        hook_on_enter(&a, 1);
        let tmux = TmuxClient::new(&a.runner, false);
        paste(&a.app, &tmux, &a.session, "claude", "complete", true).unwrap();

        let calls = a.runner.calls();
        let pasted = positions(&calls, "tmux paste-buffer");
        assert_eq!(pasted.len(), 1, "{calls:?}");
        assert!(
            positions(&calls[..pasted[0]], "tmux capture-pane").len() >= 4,
            "pasted only after a read showed the box: {calls:?}"
        );
    }

    /// The booting pane before its box is drawn: the splash with no input box line.
    const FX_BOOTING_NO_BOX: &str = "\n  Welcome to Claude Code\n";

    /// R5: no box ever shows (the trust dialog stays): the paste still comes, once, and the
    /// worker does not hang. Fails today: nothing waits, so it passes only for the paste; the
    /// hook makes it `sent`.
    #[test]
    fn a_box_that_never_shows_does_not_hang_the_first_paste() {
        let a = arrange_paste("paste-429-no-box");
        pane_after_enters(&a.runner, FX_TRUST, FX_TRUST, 99, FX_TRUST);
        hook_on_enter(&a, 1);
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        let calls = a.runner.calls();
        assert_eq!(outcome.ok(), Some(Outcome::Sent), "{calls:?}");
        assert_eq!(positions(&calls, "tmux paste-buffer").len(), 1, "{calls:?}");
        assert!(
            positions(&calls, "tmux capture-pane").len() >= 2,
            "the box was looked for before pasting: {calls:?}"
        );
    }

    /// R6: the first Enter takes nothing (the paste stays in the box, no hook); the second does
    /// (the hook fires on it). Two Enters, one paste, `sent`. Fails today: the pane never
    /// changes after the first Enter... and the hook is ignored, so after two Enters, an error.
    #[test]
    fn a_lost_enter_is_pressed_once_more_when_no_hook_fired() {
        let a = arrange_paste("paste-429-enter-again");
        pane_after_enters(&a.runner, FX_EMPTY, FX_PASTED, 99, FX_PASTED);
        hook_on_enter(&a, 2);
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        let calls = a.runner.calls();
        assert_eq!(outcome.ok(), Some(Outcome::Sent), "{calls:?}");
        assert_eq!(positions(&calls, "tmux send-keys").len(), 2, "{calls:?}");
        assert_eq!(positions(&calls, "tmux paste-buffer").len(), 1, "{calls:?}");
        assert!(!a.dir.is_awaiting());
    }

    /// R6: no hook after two Enters and the paste still in the box: not sent; the unsent
    /// marker, paste.log `error:`, one paste, two Enters. Fails today only through the pane
    /// change rule: the real pane stays as it is, which already fails; kept to pin R6 with the
    /// real pasted-unsent fixture and the log.
    #[test]
    fn no_hook_and_the_paste_still_there_leaves_the_unsent_marker() {
        let a = arrange_paste("paste-429-unsent");
        pane_after_enters(&a.runner, FX_EMPTY, FX_PASTED, 99, FX_PASTED);
        let tmux = TmuxClient::new(&a.runner, false);
        let result = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        let calls = a.runner.calls();
        assert!(result.is_err(), "{calls:?}");
        assert_eq!(positions(&calls, "tmux send-keys").len(), 2, "{calls:?}");
        assert_eq!(positions(&calls, "tmux paste-buffer").len(), 1, "{calls:?}");
        let asked = a.dir.asked().expect("the task waits");
        assert!(is_unsent_note(&asked), "{asked:?}");
        let log = log_of(&a);
        assert!(log.len() == 1 && log[0].contains("error:"), "{log:?}");
    }

    /// R6: no hook and the real empty box (claude idle) after Enter: the paste was lost, it is
    /// pasted once more; the hook fires on the Enter after the second paste: SentAgain, two
    /// pastes. Fails today: the hook is not what decides, and the pane here is not "working".
    #[test]
    fn no_hook_and_an_empty_idle_box_pastes_again_once() {
        let a = arrange_paste("paste-429-lost-real");
        pane_after_enters(&a.runner, FX_EMPTY, FX_PASTED, 1, FX_EMPTY);
        hook_after(&a, "tmux send-keys", |calls| {
            positions(calls, "tmux paste-buffer").len() == 2
        });
        let tmux = TmuxClient::new(&a.runner, false);
        let outcome = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        let calls = a.runner.calls();
        assert_eq!(outcome.ok(), Some(Outcome::SentAgain), "{calls:?}");
        assert_eq!(positions(&calls, "tmux paste-buffer").len(), 2, "{calls:?}");
        assert!(!a.dir.is_awaiting());
    }

    /// R6: no hook, the box empty and idle after both pastes: two pastes, then the lost-twice
    /// error and marker (not the unsent one), paste.log `error:`.
    #[test]
    fn no_hook_and_an_empty_idle_box_twice_is_lost_twice() {
        let a = arrange_paste("paste-429-lost-twice-real");
        pane_after_enters(&a.runner, FX_EMPTY, FX_PASTED, 1, FX_EMPTY);
        let tmux = TmuxClient::new(&a.runner, false);
        let result = paste(&a.app, &tmux, &a.session, "claude", "complete", true);

        let calls = a.runner.calls();
        assert!(result.is_err(), "{calls:?}");
        assert_eq!(positions(&calls, "tmux paste-buffer").len(), 2, "{calls:?}");
        let asked = a.dir.asked().expect("the task waits");
        assert!(!is_unsent_note(&asked), "{asked:?}");
        assert!(asked.text.contains("lost"), "{asked:?}");
        assert!(log_of(&a)[0].contains("error:"));
    }
}
