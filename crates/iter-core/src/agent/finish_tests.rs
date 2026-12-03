//! Task 240: how a task ends, [`task::Finish`]: keep the worktree, pick commits of the task's
//! branch onto the default branch, or merge it, before (or instead of) the teardown.
//!
//! Each test works on a scratch git repository with a real worktree on a branch `feat/x`, and a
//! fake multiplexer: the session config names no tmux session, so nothing asks tmux.

use super::task::{self, Finish, Land};
use crate::app::App;
use crate::db::Table;
use crate::fixtures::{self, commit, git};
use crate::models::{Project, SessionConfig, Task, TaskStatus};
use crate::process::fake::FakeRunner;
use crate::tmux::TmuxClient;
use std::path::PathBuf;

/// A project on a scratch repository on `main` (holding `f.txt`), with a wip task whose
/// session config has the worktree `wt` on the branch `feat/x`.
struct World {
    app: App,
    project: Project,
    task: Task,
    base: PathBuf,
    worktree: PathBuf,
    root: PathBuf,
}

impl World {
    fn new(tag: &str) -> World {
        let root = fixtures::scratch(&format!("finish-{tag}"));
        let (base, worktree) = fixtures::repo_with_worktree(&root);
        let notes = root.join("notes");
        std::fs::create_dir_all(&notes).expect("the notes folder");

        let app = App::with_db(fixtures::db());
        let project_id = app
            .db
            .insert(&Project {
                tmux: false,
                auto_branch: false,
                github: true,
                default_branch: "main".into(),
                base_path: base.display().to_string(),
                notes_path: notes.display().to_string(),
                ..fixtures::project("proj")
            })
            .expect("project inserts");
        let project: Project = app.db.get(project_id).unwrap().unwrap();
        let task_id = app
            .db
            .insert(&Task {
                status: TaskStatus::Wip,
                ..fixtures::task(project_id, "a task")
            })
            .expect("task inserts");
        app.db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: None,
                github_branch: Some("feat/x".into()),
                worktree_path: Some(worktree.display().to_string()),
            })
            .expect("session config inserts");
        let task: Task = app.db.get(task_id).unwrap().unwrap();
        World {
            app,
            project,
            task,
            base,
            worktree,
            root,
        }
    }

    /// [`task::done`] with `finish`; what it did is not looked at here.
    fn done(&self, finish: &Finish) -> crate::error::Result<()> {
        let runner = FakeRunner::default();
        let mux = TmuxClient::new(&runner, false);
        task::done(&self.app, &mux, &self.project, &self.task, finish).map(|_| ())
    }

    fn status(&self) -> TaskStatus {
        let task: Task = self.app.db.get(self.task.id()).unwrap().unwrap();
        task.status
    }

    fn has_session_config(&self) -> bool {
        self.app
            .db
            .find_session_config_by_task(self.task.id())
            .unwrap()
            .is_some()
    }

    fn main_head(&self) -> String {
        git(&self.base, &["rev-parse", "main"])
    }

    /// The subjects of `main`'s commits after `base`, oldest first.
    fn main_subjects(&self) -> Vec<String> {
        git(&self.base, &["log", "--reverse", "--format=%s", "main"])
            .lines()
            .skip(1)
            .map(str::to_string)
            .collect()
    }

    /// Nothing changed: the task is wip with its session config and worktree, `main` at `head`.
    fn assert_untouched(&self, head: &str, why: &str) {
        assert_eq!(self.status(), TaskStatus::Wip, "{why}: the task stays wip");
        assert!(self.has_session_config(), "{why}: the session config stays");
        assert!(self.worktree.is_dir(), "{why}: the worktree stays");
        assert_eq!(self.main_head(), head, "{why}: main is not moved");
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// R1: `--keep` makes the task done (status stored, open clock session closed) and leaves the
/// session config row, the worktree folder and the branch where they are.
#[test]
fn keep_marks_the_task_done_and_leaves_the_worktree() {
    let w = World::new("keep");
    commit(&w.worktree, "a.txt", "a\n", "A");
    let start = fixtures::dt("2026-09-01 09:00");
    fixtures::add_session(&w.app.db, w.task.id(), start, None);

    w.done(&Finish {
        land: Land::Nothing,
        keep: true,
    })
    .expect("done, kept");

    assert_eq!(w.status(), TaskStatus::Done);
    assert!(
        w.app
            .db
            .open_session_for_task(w.task.id())
            .unwrap()
            .is_none(),
        "the open session is closed"
    );
    assert!(w.has_session_config(), "the session config row stays");
    assert!(w.worktree.join("a.txt").is_file(), "the worktree stays");
    git(&w.base, &["rev-parse", "--verify", "feat/x"]);
}

/// R1/R5: `--keep` combines with `--save`: the branch lands on `main` and the worktree stays.
#[test]
fn keep_with_a_merge_lands_the_branch_and_leaves_the_worktree() {
    let w = World::new("keep-merge");
    commit(&w.worktree, "a.txt", "a\n", "A");

    w.done(&Finish {
        land: Land::Merge,
        keep: true,
    })
    .expect("merged, kept");

    assert_eq!(w.status(), TaskStatus::Done);
    assert!(w.base.join("a.txt").is_file(), "main has the branch's work");
    assert!(w.has_session_config(), "the session config row stays");
    assert!(w.worktree.is_dir(), "the worktree stays");
}

/// R2: the picked commits land on `main` in the branch's order (C and A given, A then C
/// applied), the unpicked B does not, and the task is done and torn down.
#[test]
fn pick_lands_the_given_commits_in_the_branchs_order() {
    let w = World::new("pick");
    let a = commit(&w.worktree, "a.txt", "a\n", "A");
    commit(&w.worktree, "b.txt", "b\n", "B");
    let c = commit(&w.worktree, "c.txt", "c\n", "C");

    w.done(&Finish {
        land: Land::Pick(vec![c, a]),
        keep: false,
    })
    .expect("picked");

    assert_eq!(w.main_subjects(), ["A", "C"]);
    assert!(w.base.join("a.txt").is_file() && w.base.join("c.txt").is_file());
    assert!(!w.base.join("b.txt").exists(), "the unpicked B stays out");
    assert_eq!(w.status(), TaskStatus::Done);
    assert!(!w.has_session_config(), "torn down");
    assert!(!w.worktree.exists(), "the worktree is removed");
}

/// R3: a commit already on `main`, an unknown sha, a pick with `main` not checked out in the
/// base path, and a task with no worktree are refused before anything is touched.
#[test]
fn pick_refuses_a_commit_not_on_the_branch_and_changes_nothing() {
    let w = World::new("pick-refused");
    let a = commit(&w.worktree, "a.txt", "a\n", "A");
    let on_main = w.main_head();

    for (shas, why) in [
        (vec![on_main.clone()], "a commit already on main"),
        (vec![a.clone(), on_main.clone()], "one of them on main"),
        (
            vec!["0123456789abcdef0123456789abcdef01234567".to_string()],
            "an unknown sha",
        ),
        (vec!["not-a-rev".to_string()], "not a revision"),
    ] {
        let refused = w.done(&Finish {
            land: Land::Pick(shas),
            keep: false,
        });
        assert!(refused.is_err(), "{why}: refused");
        w.assert_untouched(&on_main, why);
    }

    // `main` not checked out where the picks would land
    git(&w.base, &["checkout", "-q", "-b", "other"]);
    let refused = w
        .done(&Finish {
            land: Land::Pick(vec![a.clone()]),
            keep: false,
        })
        .expect_err("base path is not on main");
    assert!(refused.to_string().contains("main"), "{refused}");
    w.assert_untouched(&on_main, "base path not on main");
    git(&w.base, &["checkout", "-q", "main"]);

    // no worktree or branch to pick from
    let session_config = w
        .app
        .db
        .find_session_config_by_task(w.task.id())
        .unwrap()
        .unwrap();
    w.app
        .db
        .delete::<SessionConfig>(session_config.id.unwrap())
        .unwrap();
    let refused = w
        .done(&Finish {
            land: Land::Pick(vec![a]),
            keep: false,
        })
        .expect_err("nothing to pick from");
    assert!(refused.to_string().contains("a task"), "{refused}");
    assert_eq!(w.status(), TaskStatus::Wip);
    assert_eq!(w.main_head(), on_main);
}

/// R4: a pick that conflicts with `main` stops where git stops it (the cherry-pick waits in
/// the base path), the error names the base path, and the task is neither done nor torn down.
#[test]
fn a_conflicting_pick_is_left_for_the_user_and_the_task_stays() {
    let w = World::new("pick-conflict");
    let theirs = commit(&w.worktree, "f.txt", "branch\n", "branch edit");
    commit(&w.base, "f.txt", "main\n", "main edit");
    let head = w.main_head();

    let stopped = w
        .done(&Finish {
            land: Land::Pick(vec![theirs]),
            keep: false,
        })
        .expect_err("the pick conflicts");

    assert!(
        stopped.to_string().contains(&w.base.display().to_string()),
        "names where to finish it: {stopped}"
    );
    assert_eq!(w.status(), TaskStatus::Wip, "not done");
    assert!(w.has_session_config(), "not torn down");
    assert!(w.worktree.is_dir(), "the worktree stays");
    let pick_head = git(&w.base, &["rev-parse", "--git-path", "CHERRY_PICK_HEAD"]);
    assert!(
        w.base.join(pick_head).is_file(),
        "the stopped cherry-pick is left as git left it"
    );
    assert_eq!(w.main_head(), head, "nothing committed on main");
}

/// R9: a merge commit of the branch (here `main` merged into the worktree) is not pickable: it
/// is absent from [`task::pickable_commits`], and `--pick` of it is refused before anything
/// changes, as a commit the branch lacks is.
#[test]
fn a_merge_commit_is_not_pickable() {
    let w = World::new("pick-merge");
    let a = commit(&w.worktree, "a.txt", "a\n", "A");
    commit(&w.base, "m.txt", "m\n", "M");
    git(
        &w.worktree,
        &["merge", "-q", "--no-ff", "--no-edit", "main"],
    );
    let merge = git(&w.worktree, &["rev-parse", "HEAD"]);
    let head = w.main_head();

    let session_config = w
        .app
        .db
        .find_session_config_by_task(w.task.id())
        .unwrap()
        .unwrap();
    let pickable: Vec<String> = task::pickable_commits(&w.project, &session_config)
        .into_iter()
        .map(|c| c.sha)
        .collect();
    assert_eq!(
        pickable,
        std::slice::from_ref(&a),
        "only A is offered, not the merge"
    );

    for (shas, why) in [
        (vec![merge.clone()], "the merge commit"),
        (vec![a, merge], "A with the merge commit"),
    ] {
        let refused = w
            .done(&Finish {
                land: Land::Pick(shas),
                keep: false,
            })
            .expect_err("a merge commit is refused");
        assert!(
            matches!(refused, crate::error::IterError::NotAPick { .. }),
            "{why}: refused as not a pick: {refused}"
        );
        w.assert_untouched(&head, why);
    }
}

/// Task 436 R3: a pick of every commit of the branch leaves nothing of it unmerged by patch, so
/// the teardown deletes `feat/x` (no "unmerged" warning); a partial pick keeps it. Fails before
/// 436: cherry-picks get new shas, so `is_merged` says no and the fully picked branch is kept.
#[test]
fn a_pick_of_every_commit_deletes_the_branch_and_a_partial_one_keeps_it() {
    let branch_exists = |w: &World| !git(&w.base, &["branch", "--list", "feat/x"]).is_empty();

    let all = World::new("pick-all");
    let a = commit(&all.worktree, "a.txt", "a\n", "A");
    let b = commit(&all.worktree, "b.txt", "b\n", "B");
    // main moves on, so the picks get new shas (on the same parent in the same second, git would
    // make the very same commits, merged by ancestry)
    commit(&all.base, "m.txt", "m\n", "M");
    all.done(&Finish {
        land: Land::Pick(vec![a, b]),
        keep: false,
    })
    .expect("picked");
    assert_eq!(all.main_subjects(), ["M", "A", "B"]);
    assert!(
        !branch_exists(&all),
        "every commit picked: the branch is deleted"
    );

    let part = World::new("pick-part");
    let a = commit(&part.worktree, "a.txt", "a\n", "A");
    commit(&part.worktree, "b.txt", "b\n", "B");
    commit(&part.base, "m.txt", "m\n", "M");
    part.done(&Finish {
        land: Land::Pick(vec![a]),
        keep: false,
    })
    .expect("picked");
    assert_eq!(part.main_subjects(), ["M", "A"]);
    assert!(branch_exists(&part), "B is only on the branch: it is kept");
}

/// Task 436 R8: while a run of the task works, a plain keep (land nothing, keep the workspace)
/// changes nothing on disk, so it marks the task done; a pick and a discard would land work or
/// tear the worktree down under the agent, so they are refused and change nothing. Pins the one
/// behaviour change of 436: `iter task done --keep` used to be refused while a run worked.
#[test]
fn a_plain_keep_is_done_while_a_run_works_and_a_pick_is_refused() {
    use crate::agent::run::{Harness, RunRecord, Status};
    let w = World::new("keep-running");
    let a = commit(&w.worktree, "a.txt", "a\n", "A");
    let dir = crate::agent::taskdir::of(&w.app.db, &w.project, &w.task).expect("the task folder");
    dir.ensure().expect("the folder is made");
    dir.write_run(&RunRecord {
        n: 1,
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
        instruction: "develop".into(),
        wants_worktree: false,
        status: Status::Running,
        started: "2026-11-29 10:00:00".into(),
        ended: None,
        exit_code: None,
        branch: None,
        worktree: None,
        // this test process: alive while the test runs
        pid: Some(std::process::id()),
        subagent: false,
        permissions: None,
    })
    .expect("the working run");
    let head = w.main_head();

    for (finish, why) in [
        (
            Finish {
                land: Land::Pick(vec![a.clone()]),
                keep: false,
            },
            "a pick",
        ),
        (
            Finish {
                land: Land::Pick(vec![a.clone()]),
                keep: true,
            },
            "a pick that keeps",
        ),
        (Finish::DISCARD, "a discard"),
    ] {
        let refused = w.done(&finish).expect_err("a run works");
        assert!(
            refused.to_string().contains("still working"),
            "{why}: {refused}"
        );
        w.assert_untouched(&head, why);
    }

    w.done(&Finish {
        land: Land::Nothing,
        keep: true,
    })
    .expect("a plain keep is done while the run works");
    assert_eq!(w.status(), TaskStatus::Done);
    assert!(w.has_session_config(), "the session config row stays");
    assert!(w.worktree.join("a.txt").is_file(), "the worktree stays");
    assert_eq!(w.main_head(), head, "main is not moved");
}
