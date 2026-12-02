//! Task 425: Esc interrupting claude fires no hook (no Stop, no PostToolUseFailure, no
//! idle_prompt), so the task stayed Live while claude waited for the user. Every hook now records
//! the transcript its claude writes, and where it stood (`TaskDir::record_transcript`); the
//! readers of the waiting state count a transcript that ends on an interrupt entry written after
//! the last hook as a question with nothing recorded.
//!
//! The entries are shaped like the ones trial s1 (sketch `test`, claude 2.1.334) saw: the interrupt
//! is a `user` entry whose one text block is `[Request interrupted by user]` (`... for tool use`
//! after Esc on a dialog, following the rejected calls' `tool_result`s), and bookkeeping entries
//! (`last-prompt`, `ai-title`, `mode`, ...) come after it.
//!
//! The API these tests assume, in `iter_core::agent::taskdir::TaskDir`:
//! - `record_transcript(&self, path: &Path) -> std::io::Result<()>`: what a hook does with its
//!   payload's `transcript_path`: remembers the path and where the transcript ends now;
//! - `transcript(&self) -> Option<PathBuf>`: the path recorded;
//! - `waiting(&self) -> Option<Asked>`: what claude waits for: the marker, or (interrupted after
//!   the last record) a question, empty unless the marker holds one.
//!
//! Task 430: `waiting` settles the interrupt it finds: it writes the question into the marker
//! (through `set_awaiting`, so the bus is told) and moves the record's mark to where the
//! transcript ends, so every reader of the marker (`orchestrate --wait`, the bus) sees the Esc.
//! The record is read with `iter_core::claude_transcript::{Mark, RECORD}` (`Mark::read` of
//! `<taskdir>/transcript`), so these tests need no `TaskDir` helper beyond the hooks' own.
//!
//! An integration test, so it fails to compile alone and leaves the crate's unit tests running.

use iter_core::agent::orchestrator::{Orchestrator, next_event};
use iter_core::agent::state::{awaiting_count, task_states};
use iter_core::agent::taskdir::{self, Asked, AskedKind, TaskDir};
use iter_core::claude_transcript::{Mark, RECORD};
use iter_core::db::{Db, Table};
use iter_core::fixtures;
use iter_core::models::{Project, SessionConfig, Task, TaskState, TaskStatus};
use iter_core::process::fake::FakeRunner;
use iter_core::tmux::TmuxClient;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

// ---- the transcript entries trial s1 saw -------------------------------------------------------

fn prompt(text: &str) -> Value {
    json!({"type":"user","message":{"role":"user","content":text},"timestamp":"2026-12-02T05:35:52.001Z"})
}

fn attachment() -> Value {
    json!({"type":"attachment","timestamp":"2026-12-02T05:35:51.998Z"})
}

fn thinking() -> Value {
    json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":""}]}})
}

fn reply(text: &str) -> Value {
    json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":text}]}})
}

/// What Esc on a streaming reply writes at once (the file's mtime was the Esc's second).
fn interrupt() -> Value {
    json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},
           "rowSource":"harness","interruptedMessageId":"msg_011","timestamp":"2026-12-02T05:35:59.189Z"})
}

/// What Esc on a permission dialog writes after the rejected calls' results.
fn interrupt_for_tool_use() -> Value {
    json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]},
           "rowSource":"harness","timestamp":"2026-12-02T05:36:35.044Z"})
}

fn tool_use(id: &str, command: &str) -> Value {
    json!({"type":"assistant","message":{"role":"assistant","content":[
        {"type":"tool_use","id":id,"name":"Bash","input":{"command":command,"description":"Create the file"}}]}})
}

/// A call the user turned down (Esc on its dialog, or a second call of the same message).
fn rejected(id: &str) -> Value {
    json!({"type":"user","message":{"role":"user","content":[
        {"type":"tool_result","tool_use_id":id,"is_error":true,
         "content":"The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed."}]},
        "toolUseResult":"User rejected tool use","toolDenialKind":"user-rejected","toolDenialBeforeRun":true})
}

/// The bookkeeping claude appends after an interrupt, and around every prompt.
fn bookkeeping() -> Vec<Value> {
    [
        "last-prompt",
        "ai-title",
        "mode",
        "permission-mode",
        "session-owner",
    ]
    .into_iter()
    .map(|kind| json!({"type": kind}))
    .collect()
}

/// The next prompt's API request copy: a `user`-role blob that repeats the interrupt text. It
/// is not the user's entry and must not read as a new interrupt.
fn request_blob(text: &str) -> Value {
    json!({"type":"api-request-blob","message":{"role":"user","content":[
        {"type":"text","text":"[Request interrupted by user]"},{"type":"text","text":text}]}})
}

/// A transcript file at `path` (made with its folder) holding `entries`.
fn transcript(path: &Path, entries: &[Value]) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, "").expect("the transcript");
    append(path, entries);
}

/// `entries` appended to the transcript at `path`, one JSON line each, as claude writes them.
fn append(path: &Path, entries: &[Value]) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .expect("the transcript opens");
    for entry in entries {
        writeln!(file, "{entry}").expect("appended");
    }
}

fn question(text: &str) -> Option<Asked> {
    Some(Asked {
        kind: AskedKind::Question,
        text: text.into(),
    })
}

/// The record's mark: the transcript's length when a hook (or a settle) last ran.
fn mark(dir: &TaskDir) -> Option<Mark> {
    Mark::read(&dir.root().join(RECORD))
}

/// The transcript's length now.
fn length(path: &Path) -> u64 {
    std::fs::metadata(path).expect("the transcript").len()
}

/// What a `working` hook does (the user's next prompt, a tool): records the transcript and
/// clears the marker.
fn working_hook(dir: &TaskDir, path: &Path) {
    dir.record_transcript(path).expect("recorded");
    dir.set_awaiting(None).expect("cleared");
}

fn notice(text: &str) -> Asked {
    Asked {
        kind: AskedKind::Notice,
        text: text.into(),
    }
}

/// A task folder and a transcript beside it, the transcript recorded after `before` (what a
/// UserPromptSubmit hook does), then the reply streaming.
fn streaming(tag: &str) -> (TaskDir, PathBuf) {
    let root = fixtures::scratch(tag);
    let dir = TaskDir::new(root.join("notes").join("tasks").join("7"));
    dir.ensure().expect("the folder");
    let path = root.join("claude").join("session.jsonl");
    transcript(&path, &[prompt("Write an essay about rivers.")]);
    dir.record_transcript(&path).expect("recorded");
    append(
        &path,
        &[
            attachment(),
            thinking(),
            reply("The Long Argument of Rivers"),
        ],
    );
    (dir, path)
}

// ---- R2, R3: the task folder's waiting state ---------------------------------------------------

/// Esc on a streaming reply: the transcript ends on the interrupt entry (bookkeeping after it),
/// written after the last hook, so claude waits: a question with nothing recorded. Before the
/// Esc it does not wait.
///
/// Task 430 R1: the read settles the interrupt: the marker is on disk holding the question, and
/// the record's mark moved to the transcript's end, so the next read finds no interrupt past
/// it and the marker alone answers. Fails before 430: `waiting` wrote nothing.
#[test]
fn an_interrupt_after_the_last_hook_is_a_question() {
    let (dir, path) = streaming("t425-interrupt");
    assert_eq!(mark(&dir).map(|m| m.path), Some(path.clone()));
    assert_eq!(dir.waiting(), None, "claude streams its reply");
    assert!(!dir.is_awaiting(), "no interrupt: nothing written");
    let mut after = vec![interrupt()];
    after.extend(bookkeeping());
    append(&path, &after);
    assert_eq!(dir.waiting(), question(""), "Esc: claude waits");
    assert_eq!(
        dir.asked(),
        question(""),
        "R1: the marker holds the question"
    );
    assert_eq!(
        mark(&dir).map(|m| m.len),
        Some(length(&path)),
        "R1: the mark moved to the transcript's end"
    );
    assert_eq!(
        dir.waiting(),
        question(""),
        "the marker answers from now on"
    );
}

/// With a marker, an interrupt keeps a recorded question as it is, and turns a stale notice (a
/// dialog's, the dialog went with the Esc) into a question with nothing recorded. Task 430 R1:
/// either way the marker on disk is what was returned.
#[test]
fn an_interrupt_keeps_a_question_and_ends_a_notice() {
    let (dir, path) = streaming("t425-interrupt-marker");
    append(&path, &[interrupt()]);
    dir.set_awaiting(question("Shall I go on?").as_ref())
        .expect("the marker");
    assert_eq!(dir.waiting(), question("Shall I go on?"));
    assert_eq!(dir.asked(), question("Shall I go on?"), "R1: kept on disk");
    dir.record_transcript(&path).expect("Notification");
    dir.set_awaiting(Some(&notice(
        "Claude asks permission to use Bash:\ntouch made.txt",
    )))
    .expect("the marker");
    append(&path, &[interrupt()]);
    assert_eq!(dir.waiting(), question(""), "the notice is stale");
    assert_eq!(
        dir.asked(),
        question(""),
        "R1: the notice is gone from disk"
    );
}

/// R5: Esc on a permission dialog, as the trial saw it: the Notification hook recorded the
/// notice (and the transcript, ending on the pending call), then Esc wrote the rejected result
/// and `[Request interrupted by user for tool use]`. No hook fired after it (none in 104 s), so
/// only the transcript says the dialog went: a question with nothing recorded, not a dialog.
#[test]
fn esc_on_a_dialog_ends_its_notice() {
    let root = fixtures::scratch("t425-dialog");
    let dir = TaskDir::new(root.join("notes").join("tasks").join("7"));
    dir.ensure().expect("the folder");
    let path = root.join("claude").join("session.jsonl");
    transcript(
        &path,
        &[prompt("Run touch made.txt"), attachment(), thinking()],
    );
    dir.record_transcript(&path).expect("UserPromptSubmit");
    append(&path, &[tool_use("toolu_1", "touch made.txt")]);
    dir.record_transcript(&path).expect("PreToolUse");
    let open = notice("Claude asks permission to use Bash:\ntouch made.txt");
    dir.set_awaiting(Some(&open)).expect("Notification");
    dir.record_transcript(&path).expect("Notification");
    assert_eq!(dir.waiting(), Some(open), "the dialog is open");
    let mut esc = vec![rejected("toolu_1"), attachment(), interrupt_for_tool_use()];
    esc.extend(bookkeeping());
    append(&path, &esc);
    assert_eq!(dir.waiting(), question(""), "the dialog went with the Esc");
}

/// R3: a `working` hook after the interrupt (the user's next prompt, a tool) ends it at once,
/// though the transcript lags and still ends on the interrupt; nor does the next request's copy
/// of the interrupt text, once it comes, read as a new interrupt.
#[test]
fn a_hook_after_the_interrupt_ends_it() {
    let (dir, path) = streaming("t425-after");
    let mut after = vec![interrupt()];
    after.extend(bookkeeping());
    append(&path, &after);
    assert_eq!(dir.waiting(), question(""));
    working_hook(&dir, &path);
    assert_eq!(
        dir.waiting(),
        None,
        "the next prompt ends it before it shows"
    );
    append(
        &path,
        &[
            prompt("Shorter, please."),
            attachment(),
            request_blob("Shorter, please."),
            thinking(),
        ],
    );
    assert_eq!(dir.waiting(), None, "claude works on the next prompt");
}

/// Nothing recorded, or a recorded transcript that is gone: the marker alone, as before.
#[test]
fn without_a_readable_transcript_the_marker_alone_counts() {
    let root = fixtures::scratch("t425-none");
    let dir = TaskDir::new(root.join("tasks").join("7"));
    dir.ensure().expect("the folder");
    assert_eq!(mark(&dir), None);
    assert_eq!(dir.waiting(), None);
    dir.set_awaiting(question("Which?").as_ref())
        .expect("the marker");
    assert_eq!(dir.waiting(), question("Which?"));
    let path = root.join("gone.jsonl");
    transcript(&path, &[prompt("x")]);
    working_hook(&dir, &path);
    append(&path, &[interrupt()]);
    std::fs::remove_file(&path).expect("removed");
    assert_eq!(dir.waiting(), None, "a missing transcript is no interrupt");
    assert!(!dir.is_awaiting(), "and nothing is settled");
}

// ---- 430 R4: the read past the mark is a 64 KiB window -----------------------------------------

/// Task 430 R4: the window shrinks to 64 KiB. An interrupt behind an entry of more than 64 KiB is
/// still found (the window starts inside the big entry, whose cut line is dropped); a last reply
/// of more than 64 KiB, after an interrupt the mark already passed, is not read as one (the
/// window cuts into the reply, and the interrupt before it is behind the mark anyway). The bound
/// itself is `claude_transcript::TAIL` (unit test in the module). Passes today with the 1 MiB
/// window; it guards the cut-line logic as the window shrinks.
#[test]
fn the_window_finds_an_interrupt_behind_a_big_entry_and_no_interrupt_in_a_big_reply() {
    let big = "r".repeat(100 * 1024);
    let (dir, path) = streaming("t430-big-entry");
    let mut after = vec![reply(&big), interrupt()];
    after.extend(bookkeeping());
    append(&path, &after);
    assert_eq!(dir.waiting(), question(""), "found behind a big entry");

    let (dir, path) = streaming("t430-big-reply");
    append(&path, &[interrupt()]);
    working_hook(&dir, &path);
    append(&path, &[prompt("Again."), thinking(), reply(&big)]);
    append(&path, &bookkeeping());
    assert_eq!(dir.waiting(), None, "a big last reply is no interrupt");
    assert!(!dir.is_awaiting());
}

// ---- R2: the task's state, and the badge's count ----------------------------------------------

struct World {
    db: Db,
    project: Project,
    root: PathBuf,
}

impl World {
    fn new(tag: &str) -> World {
        let w = fixtures::world(tag);
        let project = w.db.get(w.project_id).expect("reads").expect("the project");
        World {
            db: w.db,
            project,
            root: w.notes,
        }
    }

    fn task(&self, name: &str) -> Task {
        let id = self
            .db
            .insert(&Task {
                status: TaskStatus::Wip,
                ..fixtures::task(self.project.id(), name)
            })
            .expect("task inserts");
        self.db.get(id).expect("reads").expect("the task")
    }

    fn session(&self, task: &Task, session: &str) {
        self.db
            .insert(&SessionConfig {
                id: None,
                task_id: task.id(),
                tmux_session_name: Some(session.into()),
                github_branch: None,
                worktree_path: None,
            })
            .expect("session config inserts");
    }

    /// The task's claude was interrupted: its recorded transcript ends on the interrupt.
    fn interrupted(&self, task: &Task) {
        let dir = taskdir::of(&self.db, &self.project, task).expect("the task folder");
        dir.ensure().expect("the folder");
        let path = self
            .root
            .join("claude")
            .join(format!("{}.jsonl", task.id()));
        transcript(&path, &[prompt("Write an essay."), attachment()]);
        dir.record_transcript(&path).expect("recorded");
        append(&path, &[thinking(), reply("Rivers"), interrupt()]);
        append(&path, &bookkeeping());
    }
}

fn tmux_with(sessions: &[&str]) -> FakeRunner {
    let runner = FakeRunner::default();
    runner.reply("tmux list-sessions", &sessions.join("\n"));
    runner
}

/// R2: an interrupted task with no marker is Awaiting while its tmux session exists, and not
/// once it is gone; the AI button's badge counts it. Fails today: only the marker counts.
#[test]
fn an_interrupted_task_is_awaiting_while_its_session_exists() {
    let w = World::new("t425-state");
    let waits = w.task("waits");
    let gone = w.task("gone");
    w.session(&waits, "app/s waits");
    w.session(&gone, "app/s gone");
    w.interrupted(&waits);
    w.interrupted(&gone);
    let runner = tmux_with(&["app/s waits"]);
    let tmux = TmuxClient::new(&runner, false);
    let got = task_states(&w.db, &tmux, &[waits.clone(), gone.clone()]).expect("the states");
    assert_eq!(got.get(&waits.id()), Some(&TaskState::Awaiting));
    assert_eq!(
        got.get(&gone.id()),
        Some(&TaskState::Wip),
        "no tmux session"
    );
    assert_eq!(awaiting_count(&w.db, &tmux), 1);
}

/// Task 430 R2: `orchestrate --wait` sees an Esc. A live task whose claude was interrupted after
/// its last hook (no marker before) is the event `awaiting <id>`, once: the next call reports
/// nothing. A later interrupt, after a working hook cleared the marker and moved the mark, is
/// reported again. Fails before 430: `next_event` only stamps the marker, and nothing wrote it.
#[test]
fn orchestrate_wait_reports_an_interrupt_once() {
    let w = World::new("t430-wait");
    let task = w.task("waits");
    w.session(&task, "app/s waits");
    let runner = tmux_with(&["app/s waits"]);
    let tmux = TmuxClient::new(&runner, false);
    let orchestrator = Orchestrator::of(&w.db, &w.project).expect("the orchestrator");
    let next = || next_event(&w.db, &tmux, &w.project, &orchestrator).expect("the next event");
    assert_eq!(next(), None, "claude works");
    w.interrupted(&task);
    let id = task.id();
    assert_eq!(next(), Some(format!("awaiting {id}")), "the Esc");
    assert_eq!(next(), None, "reported once");
    let dir = taskdir::of(&w.db, &w.project, &task).expect("the task folder");
    let path = mark(&dir).expect("recorded").path;
    working_hook(&dir, &path);
    assert_eq!(next(), None, "the next prompt");
    append(&path, &[prompt("Shorter."), thinking(), interrupt()]);
    assert_eq!(next(), Some(format!("awaiting {id}")), "a second Esc");
}

// ---- R4: the live version ---------------------------------------------------------------------

/// Set in the child of [`in_scratch_config`].
const CHILD: &str = "ITER_CORE_INTERRUPTED_TEST_CHILD";

/// Runs test `name` again in a child of this binary whose config folder and home are a scratch
/// one (the live version opens the config's database); `true` in the parent (the caller
/// returns), `false` in the child (the caller runs its body).
fn in_scratch_config(name: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let home = fixtures::scratch(&format!("cfg-{name}"));
    let config_home = home.join("config");
    std::fs::create_dir_all(config_home.join("iter")).expect("the scratch config");
    let out = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env("XDG_CONFIG_HOME", &config_home)
        .env("HOME", &home)
        .env("TMUX_TMPDIR", &home)
        .env_remove("TMUX")
        .output()
        .expect("the test binary runs");
    let _ = std::fs::remove_dir_all(&home);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{name} in a scratch config failed:\n{stdout}\n{stderr}"
    );
    true
}

/// R4: the pages' part of the live version moves when the task becomes interrupted and when a
/// hook ends it, and holds while claude only appends to its transcript and its hooks record
/// where it stands (no page churn while claude works). Fails today: the transcript is not
/// looked at, so the interrupt leaves the version.
#[test]
fn the_live_version_follows_the_interrupt_only() {
    if in_scratch_config("the_live_version_follows_the_interrupt_only") {
        return;
    }
    let app = iter_core::app::App::open().expect("the scratch app");
    let home = PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
    let notes = home.join("app");
    let project_id = app
        .db
        .insert(&Project {
            notes_path: notes.display().to_string(),
            ..fixtures::project("app")
        })
        .expect("project inserts");
    let task_id = fixtures::add_task(&app.db, project_id, "Fix it");
    let project: Project = app.db.get(project_id).expect("reads").expect("project");
    let task: Task = app.db.get(task_id).expect("reads").expect("task");
    let dir = taskdir::of(&app.db, &project, &task).expect("the folder");
    dir.ensure().expect("the folder");
    let path = home.join(".claude").join("projects").join("s.jsonl");
    transcript(&path, &[prompt("Write an essay.")]);
    dir.record_transcript(&path).expect("UserPromptSubmit");

    let version = iter_core::live::Version::open(&app).expect("the version");
    let pages = || version.parts().pages;
    let before = pages();
    append(&path, &[attachment(), thinking(), reply("Rivers")]);
    dir.record_transcript(&path).expect("PostToolUse");
    append(&path, &[reply("Rivers, again")]);
    assert_eq!(before, pages(), "claude working leaves the pages alone");

    let mut esc = vec![interrupt()];
    esc.extend(bookkeeping());
    append(&path, &esc);
    let interrupted = pages();
    assert_ne!(before, interrupted, "the interrupt moves the pages");
    assert_eq!(interrupted, pages(), "and holds");

    dir.record_transcript(&path).expect("UserPromptSubmit");
    let working = pages();
    assert_ne!(interrupted, working, "the next prompt moves it back");
    append(&path, &[prompt("Shorter."), thinking()]);
    assert_eq!(working, pages(), "and claude working leaves it");
}
