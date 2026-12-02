//! Task 240 R7: the task edit form's "When done" choice: for a task not yet done that has a
//! worktree, keep it (the default), merge its branch, pick commits of it, or discard it, applied
//! when the save makes the task done.
//!
//! Like `task_note_tests`, each test runs again in a child process whose config folder and
//! database are a scratch folder. The task's worktree is a real one on a scratch repository; its
//! session config names no tmux session, so the teardown never asks tmux.

use super::testutil::{Answer, get, isolated_in, post};
use iter_core::{
    config::config,
    db::Db,
    fixtures,
    models::{Project, SessionConfig, Task, TaskStatus},
};
use std::path::{Path, PathBuf};
use topcoat::router::StatusCode;

/// Runs git in `dir` as a committer; its trimmed standard output. Panics on a failure.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?} in {dir:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, subject: &str) -> String {
    std::fs::write(dir.join(file), format!("{subject}\n")).expect("the file is written");
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", subject]);
    git(dir, &["rev-parse", "HEAD"])
}

/// Project 1 on a scratch repository on `main`; task 1 `a task`, wip, with the worktree `wt` on
/// `feat/x` holding the commits `A`, `B`, `C` (their shas, in that order); task 2 `bare`, wip,
/// with no worktree.
struct World {
    db: Db,
    base: PathBuf,
    worktree: PathBuf,
    commits: [String; 3],
    root: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn world(tag: &str) -> World {
    let db = Db::open(config().db_path().expect("a scratch database path")).expect("opens");
    let root = fixtures::scratch(&format!("web-finish-{tag}"));
    let (base, worktree, notes) = (root.join("repo"), root.join("wt"), root.join("notes"));
    std::fs::create_dir_all(&base).expect("the repo folder");
    std::fs::create_dir_all(&notes).expect("the notes folder");
    git(&base, &["init", "-q", "-b", "main"]);
    git(&base, &["config", "user.name", "t"]);
    git(&base, &["config", "user.email", "t@t"]);
    git(&base, &["config", "commit.gpgsign", "false"]);
    commit(&base, "f.txt", "base");
    let wt = worktree.to_str().unwrap();
    git(&base, &["worktree", "add", "-q", "-b", "feat/x", wt]);
    let commits = ["A", "B", "C"].map(|s| commit(&worktree, &format!("{s}.txt"), s));

    let project_id = db
        .insert(&Project {
            tmux: false,
            auto_branch: false,
            github: true,
            default_branch: "main".into(),
            base_path: base.display().to_string(),
            notes_path: notes.display().to_string(),
            ..fixtures::project("app")
        })
        .expect("the project");
    for name in ["a task", "bare"] {
        db.insert(&Task {
            status: TaskStatus::Wip,
            ..fixtures::task(project_id, name)
        })
        .expect("the task");
    }
    db.insert(&SessionConfig {
        id: None,
        task_id: 1,
        tmux_session_name: None,
        github_branch: Some("feat/x".into()),
        worktree_path: Some(wt.to_string()),
    })
    .expect("the session config");
    World {
        db,
        base,
        worktree,
        commits,
        root,
    }
}

impl World {
    fn status(&self) -> TaskStatus {
        let task: Task = self.db.get(1).expect("reads").expect("the task");
        task.status
    }

    fn has_session_config(&self) -> bool {
        self.db
            .find_session_config_by_task(1)
            .expect("reads")
            .is_some()
    }
}

/// Task 1's edit form saved as done, with `extra` (`&finish=...&pick=...`) after its fields.
fn save_done(extra: &str) -> Answer {
    post(
        "/task/1/edit",
        &format!(
            "name=a+task&description=&github_issue=&status=done&branch_prefix=&start_time=\
             &duration=&tags=&move_to=1{extra}"
        ),
        "navigate",
        Some("http://127.0.0.1:3000/task/1/edit"),
    )
}

/// The edit form of a task with a worktree offers the four ways to end it and a checkbox per
/// commit of its branch not on `main`, oldest first, by short sha and subject; a task with no
/// worktree has no such choice.
#[test]
fn the_edit_form_of_a_task_with_a_worktree_offers_the_choice() {
    if isolated_in(
        module_path!(),
        "the_edit_form_of_a_task_with_a_worktree_offers_the_choice",
        None,
    ) {
        return;
    }
    let w = world("form");
    let page = get("/task/1/edit");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let body = &page.body;
    assert!(body.contains(r#"name="finish""#), "the choice: {body}");
    for value in ["keep", "merge", "pick", "discard"] {
        assert!(
            body.contains(&format!(r#"value="{value}""#)),
            "the {value} option: {body}"
        );
    }
    assert!(body.contains("When done"), "the choice's title: {body}");
    assert!(
        body.contains(r#"name="pick""#),
        "the commit checkboxes: {body}"
    );
    let mut at = Vec::new();
    for (sha, subject) in w.commits.iter().zip(["A", "B", "C"]) {
        // the full sha is on the page only as its checkbox's value; the renderer orders a
        // tag's attributes as it likes, so `name="pick"` is checked apart, not next to it
        let found = body.find(&format!(r#"value="{sha}""#));
        assert!(found.is_some(), "a checkbox for {subject}: {body}");
        assert!(body.contains(&sha[..7]), "{subject}'s short sha: {body}");
        at.push(found.unwrap());
    }
    assert!(at.is_sorted(), "oldest first, newest last: {at:?}");

    let bare = get("/task/2/edit");
    assert_eq!(bare.status, StatusCode::OK, "{}", bare.body);
    assert!(
        !bare.body.contains(r#"name="finish""#),
        "no choice without a worktree: {}",
        bare.body
    );
}

/// Saved as done with "keep the worktree": the task is done and its session config and
/// worktree stay.
#[test]
fn done_in_the_form_with_keep_leaves_the_worktree() {
    if isolated_in(
        module_path!(),
        "done_in_the_form_with_keep_leaves_the_worktree",
        None,
    ) {
        return;
    }
    let w = world("keep");
    let saved = save_done("&finish=keep");
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    assert_eq!(w.status(), TaskStatus::Done);
    assert!(w.has_session_config(), "the session config stays");
    assert!(w.worktree.is_dir(), "the worktree stays");
}

/// Saved as done with "discard": the task is done and its workspace torn down.
#[test]
fn done_in_the_form_with_discard_tears_the_worktree_down() {
    if isolated_in(
        module_path!(),
        "done_in_the_form_with_discard_tears_the_worktree_down",
        None,
    ) {
        return;
    }
    let w = world("discard");
    let saved = save_done("&finish=discard");
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    assert_eq!(w.status(), TaskStatus::Done);
    assert!(!w.has_session_config(), "the session config is gone");
    assert!(!w.worktree.exists(), "the worktree is removed");
}

/// Saved as done with picked commits (the repeated `pick` field): they land on `main` before
/// the row is saved, the unpicked one does not, and the workspace is torn down. A pick of a
/// commit not on the branch is a form error, and the task stays as it was.
#[test]
fn done_in_the_form_with_picks_lands_them_or_is_refused() {
    if isolated_in(
        module_path!(),
        "done_in_the_form_with_picks_lands_them_or_is_refused",
        None,
    ) {
        return;
    }
    let w = world("pick");
    let main = git(&w.base, &["rev-parse", "main"]);

    let refused = save_done(&format!("&finish=pick&pick={main}"));
    assert_ne!(refused.status, StatusCode::SEE_OTHER, "{}", refused.body);
    assert_eq!(w.status(), TaskStatus::Wip, "not done");
    assert!(w.has_session_config(), "not torn down");
    assert_eq!(git(&w.base, &["rev-parse", "main"]), main, "main not moved");

    let [a, _, c] = &w.commits;
    let saved = save_done(&format!("&finish=pick&pick={c}&pick={a}"));
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    assert_eq!(w.status(), TaskStatus::Done);
    assert!(w.base.join("A.txt").is_file() && w.base.join("C.txt").is_file());
    assert!(!w.base.join("B.txt").exists(), "the unpicked B stays out");
    assert!(!w.has_session_config(), "torn down");
}

/// Task 436 R1: the row write and the landing are one transaction, the write first. A done save
/// with picks whose row write fails (a trigger on the scratch database refuses a task made done)
/// is a form error that lands nothing: `main` is not moved and the task stays wip with its
/// worktree. Fails before 436: the picks land on `main`, then the write is refused.
#[test]
fn a_done_save_whose_write_fails_lands_nothing() {
    if isolated_in(
        module_path!(),
        "a_done_save_whose_write_fails_lands_nothing",
        None,
    ) {
        return;
    }
    let w = world("write-fails");
    let main = git(&w.base, &["rev-parse", "main"]);
    let path = config().db_path().expect("a scratch database path");
    rusqlite::Connection::open(path)
        .expect("the scratch database opens")
        .execute_batch(
            "CREATE TRIGGER refuse_done BEFORE UPDATE ON tasks WHEN NEW.status = 'done' \
             BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;",
        )
        .expect("the trigger is made");

    let [a, _, c] = &w.commits;
    let refused = save_done(&format!("&finish=pick&pick={a}&pick={c}"));
    assert_ne!(refused.status, StatusCode::SEE_OTHER, "{}", refused.body);
    assert_eq!(git(&w.base, &["rev-parse", "main"]), main, "main not moved");
    assert!(!w.base.join("A.txt").exists(), "A did not land");
    assert_eq!(w.status(), TaskStatus::Wip, "not done");
    assert!(w.has_session_config(), "not torn down");
    assert!(w.worktree.is_dir(), "the worktree stays");
}

/// Task 436 R2: the web's done save finishes through the same core path as `iter task done`,
/// so it closes the task's open clock session as the CLI does. Fails before 436: the form saves
/// the row and never closes the session.
#[test]
fn a_done_save_closes_the_open_clock_session() {
    if isolated_in(
        module_path!(),
        "a_done_save_closes_the_open_clock_session",
        None,
    ) {
        return;
    }
    let w = world("clock");
    fixtures::add_session(&w.db, 1, fixtures::dt("2026-09-01 09:00"), None);

    let saved = save_done("&finish=keep");
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    assert_eq!(w.status(), TaskStatus::Done);
    assert!(
        w.db.open_session_for_task(1).expect("reads").is_none(),
        "the open clock session is closed"
    );
}
