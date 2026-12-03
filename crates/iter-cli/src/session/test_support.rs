//! What the tests of `session` and `session::send` share: a task with a tmux session over a
//! fake tmux, and the panes claude shows.

use iter_core::agent::taskdir::TaskDir;
use iter_core::app::App;
use iter_core::fixtures;
use iter_core::models::{Project, SessionConfig, Task, TaskStatus};
use iter_core::process::fake::FakeRunner;

/// A task with a tmux session, as [`arrange`] sets it up.
pub(super) struct Arranged {
    pub(super) app: App,
    pub(super) task_id: i64,
    pub(super) runner: FakeRunner,
    pub(super) session: String,
    pub(super) dir: TaskDir,
    pub(super) label: String,
}

/// Task `app/Fix it` (wip) in a project keeping its notes in `notes`; with `tmux_name` a
/// session config naming the tmux session `app/<id> Fix it`, which the fake tmux lists; the
/// marker `marker` written in its folder as is; every pane runs `pane`.
pub(super) fn arrange(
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
    runner.reply("tmux list-panes", &format!("{pane}\n"));
    let (project, task) = app.db.task_with_project(task_id).unwrap().unwrap();
    let label = task.label(&project).to_string();
    Arranged {
        app,
        task_id,
        runner,
        session,
        dir,
        label,
    }
}

/// [`arrange`] over an in-memory database with the default config (`claude` window).
pub(super) fn arrange_here(
    tag: &str,
    marker: Option<&str>,
    pane: &str,
    tmux_name: bool,
) -> Arranged {
    let notes = fixtures::scratch(tag);
    arrange(
        App::with_db(fixtures::db()),
        &notes,
        marker,
        pane,
        tmux_name,
    )
}

pub(super) fn typed(calls: &[String]) -> Vec<&String> {
    calls
        .iter()
        .filter(|c| {
            c.starts_with("tmux send-keys")
                || c.starts_with("tmux set-buffer")
                || c.starts_with("tmux paste-buffer")
        })
        .collect()
}

/// What the pane shows before the paste, and once the paste has landed (Claude Code shows a
/// long paste folded, not its text), and once claude works on the prompt.
pub(super) const EMPTY_BOX: &str = "> ";
pub(super) const PASTED: &str = "> [Pasted text #1 +40 lines]";
pub(super) const WORKING: &str = "* Working... (esc to interrupt)";

/// [`arrange`] with the instructions installed, so `paste` can build the `complete` prompt;
/// the `claude` pane runs `claude` at once.
pub(super) fn arrange_paste(tag: &str) -> Arranged {
    let notes = fixtures::scratch(tag);
    fixtures::install_instructions(&notes);
    arrange(App::with_db(fixtures::db()), &notes, None, "claude", true)
}

/// Where each call starting with `prefix` is in `calls`.
pub(super) fn positions(calls: &[String], prefix: &str) -> Vec<usize> {
    calls
        .iter()
        .enumerate()
        .filter(|(_, c)| c.starts_with(prefix))
        .map(|(i, _)| i)
        .collect()
}

/// A pane that shows what was typed into it: `before` until paste-buffer, `typed` after it
/// until the `taken`-th Enter, then claude working.
pub(super) fn pane_taking(
    runner: &FakeRunner,
    before: &'static str,
    typed: &'static str,
    taken: usize,
) {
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

/// Panes captured from a real Claude Code 2.1.334 in a scratch tmux server (task 429).
pub(super) const FX_TRUST: &str = include_str!("panes/trust-dialog.txt");
pub(super) const FX_BOOTING: &str = include_str!("panes/booting.txt");
pub(super) const FX_EMPTY: &str = include_str!("panes/empty-box.txt");
pub(super) const FX_PASTED: &str = include_str!("panes/pasted-unsent.txt");
pub(super) const FX_MESSAGE: &str = include_str!("panes/message-unsent.txt");
pub(super) const FX_WORKING_START: &str = include_str!("panes/working-start.txt");
pub(super) const FX_WORKING: &str = include_str!("panes/working.txt");
pub(super) const FX_WORKING_TIP: &str = include_str!("panes/working-tip.txt");
pub(super) const FX_IDLE: &str = include_str!("panes/idle-after-turn.txt");

/// A hook of claude firing: once, after the first tmux call starting with `prefix` for which
/// `when` holds (given the calls so far), it appends an entry to the task's transcript and
/// records it as every iter hook does (the record is `<taskdir>/transcript`).
pub(super) fn hook_after(a: &Arranged, prefix: &str, when: impl Fn(&[String]) -> bool + 'static) {
    let root = a.dir.root().to_path_buf();
    let fired = std::cell::Cell::new(false);
    a.runner.on_call(prefix, move |calls| {
        if fired.get() || !when(calls) {
            return;
        }
        fired.set(true);
        use std::io::Write;
        let transcript = root.join("session.jsonl");
        std::fs::create_dir_all(&root).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&transcript)
            .unwrap();
        writeln!(file, r#"{{"type":"user","message":{{"content":"hi"}}}}"#).unwrap();
        TaskDir::new(root.clone())
            .record_transcript(&transcript)
            .unwrap();
    });
}

/// The hook fires as the `n`-th Enter is pressed (UserPromptSubmit, ~50 ms after it).
pub(super) fn hook_on_enter(a: &Arranged, n: usize) {
    hook_after(a, "tmux send-keys", move |calls| {
        positions(calls, "tmux send-keys").len() >= n
    });
}

/// A pane that shows `before` until paste-buffer, `pasted` after it, and, once `enters` Enters
/// were pressed since the last paste, `after`.
pub(super) fn pane_after_enters(
    runner: &FakeRunner,
    before: &'static str,
    pasted: &'static str,
    enters: usize,
    after: &'static str,
) {
    runner.reply_with("tmux capture-pane", move |calls| {
        let paste = positions(calls, "tmux paste-buffer").last().copied();
        match paste {
            None => before,
            Some(p) if positions(&calls[p..], "tmux send-keys").len() >= enters => after,
            Some(_) => pasted,
        }
        .to_string()
    });
}
