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
