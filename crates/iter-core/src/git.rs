//! The git operations iter performs on a project: worktrees, branches, merges and clones, each a
//! thin call through [`Git`]; a failing probe answers "no" rather than erroring.

use crate::error::{IterError, Result};
use crate::process::{self, Git, Tool};
use std::path::Path;

/// Whether `path` has a `.git` entry (a directory in a repo, a file in a worktree checkout).
pub fn is_git_repo(path: &str) -> bool {
    Path::new(path).join(".git").exists()
}

pub fn create_worktree(base_path: &str, branch: &str, worktree_path: &str) -> Result<()> {
    Git(Some(base_path)).run(&["worktree", "add", "-b", branch, worktree_path])
}

/// `--force`: the task is done, so a stray untracked file must not block cleanup.
pub fn remove_worktree(base_path: &str, worktree_path: &str) -> Result<()> {
    Git(Some(base_path)).run(&["worktree", "remove", "--force", worktree_path])
}

/// A branch name starting with `-` would be read by git as an option.
fn refuse_option(name: &str) -> Result<()> {
    match name.starts_with('-') {
        true => Err(IterError::CommandFailed(format!(
            "invalid branch name '{name}'"
        ))),
        false => Ok(()),
    }
}

/// Whether every commit of `branch` is already in what `base_path` has checked out: merged, never
/// committed to, or each commit's change there by patch (cherry-picked, so under another sha: `git
/// cherry` marks none `+`). A failing probe says no, so nothing is deleted on a doubt.
pub fn is_merged(base_path: &str, branch: &str) -> bool {
    if refuse_option(branch).is_err() {
        return false;
    }
    let dir = Some(base_path);
    process::succeeds(
        Git::BIN,
        dir,
        &["merge-base", "--is-ancestor", branch, "HEAD"],
    ) || process::output(Git::BIN, dir, &["cherry", "HEAD", branch])
        .is_ok_and(|out| !out.lines().any(|line| line.starts_with('+')))
}

/// Deletes `branch` when [`is_merged`]; otherwise keeps it and says so, as `Ok(false)`: its commits
/// would survive only in the reflog. `-D` once checked, because `-d` also asks about an upstream.
/// Must run after the branch's worktree is removed: git refuses to delete a checked-out branch.
pub fn delete_branch(base_path: &str, branch: &str) -> Result<bool> {
    if !is_merged(base_path, branch) {
        return Ok(false);
    }
    Git(Some(base_path)).run(&["branch", "-D", "--", branch])?;
    Ok(true)
}

/// The branch checked out at `path`; `None` if detached or not a repo (the same answer to "is this
/// branch checked out").
pub fn current_branch(path: &str) -> Option<String> {
    Git(Some(path)).output_trimmed(&["symbolic-ref", "--quiet", "--short", "HEAD"])
}

/// Merges `branch` into what `dir` has checked out, git printing its own output; reports whether
/// it was clean. A `false` is not an error and nothing is rolled back: the half-done merge state
/// (`git status` in `dir`) is the point, and the caller stops and says where. `--no-edit`: the
/// landing runs while the database's write lock is held, so git must never wait on an editor for
/// the merge message (it would from a terminal); git's default message is kept.
pub fn merge(dir: &str, branch: &str) -> Result<bool> {
    refuse_option(branch)?;
    Git(Some(dir)).run_status(&["merge", "--no-edit", branch])
}

/// A commit of a branch: its full sha and its subject line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub subject: String,
}

/// The commits of `branch` not in `base`, oldest first, leaving out one whose change `base`
/// already has (picked there before: `--cherry-pick`), so a pick that stopped and was finished
/// by hand is not offered again, and the merge commits (a plain cherry-pick can't apply one).
/// A failing probe (no such branch, not a repo) answers none.
pub fn commits_ahead(dir: &str, base: &str, branch: &str) -> Vec<Commit> {
    if refuse_option(base).is_err() || refuse_option(branch).is_err() {
        return Vec::new();
    }
    let range = format!("{base}...{branch}");
    let Some(log) = Git(Some(dir)).output_trimmed(&[
        "log",
        "--reverse",
        "--right-only",
        "--cherry-pick",
        "--no-merges",
        "--format=%H%x09%s",
        &range,
        "--",
    ]) else {
        return Vec::new();
    };
    log.lines()
        .filter_map(|line| {
            let (sha, subject) = line.split_once('\t').unwrap_or((line, ""));
            (!sha.is_empty()).then(|| Commit {
                sha: sha.to_string(),
                subject: subject.to_string(),
            })
        })
        .collect()
}

/// The full sha of the commit `rev` names in `dir`, or `None` when it names none.
pub fn resolve_commit(dir: &str, rev: &str) -> Option<String> {
    refuse_option(rev).ok()?;
    Git(Some(dir)).output_trimmed(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("{rev}^{{commit}}"),
    ])
}

/// Cherry-picks `shas`, in the order given, onto what `dir` has checked out, git printing its own
/// output; reports whether every pick was clean. As with [`merge`], a `false` leaves the stopped
/// cherry-pick as git left it (`CHERRY_PICK_HEAD`, conflicted files) for the caller to point at.
pub fn cherry_pick(dir: &str, shas: &[String]) -> Result<bool> {
    for sha in shas {
        refuse_option(sha)?;
    }
    let mut args = vec!["cherry-pick"];
    args.extend(shas.iter().map(String::as_str));
    Git(Some(dir)).run_status(&args)
}

/// Keeps `file` (relative to `dir`) out of git without touching anything tracked: unless git
/// already ignores it, a line for it goes into the repository's `info/exclude`, which every
/// worktree of the repository shares. Outside a repository nothing is done.
pub fn exclude(dir: &str, file: &str) -> Result<()> {
    let git = Git(Some(dir));
    let Some(exclude) = git.output_trimmed(&["rev-parse", "--git-path", "info/exclude"]) else {
        return Ok(()); // not a repository (or no git): nothing to keep out
    };
    if process::succeeds(Git::BIN, Some(dir), &["check-ignore", "-q", "--", file]) {
        return Ok(());
    }
    // the line is anchored at the repository's top, `dir` may be below it
    let prefix = git
        .output_trimmed(&["rev-parse", "--show-prefix"])
        .unwrap_or_default();
    let line = format!("/{prefix}{file}");
    let exclude = Path::new(dir).join(exclude); // relative to `dir`, or absolute in a worktree
    let fail = |e: std::io::Error| {
        IterError::CommandFailed(format!("couldn't write {}: {e}", exclude.display()))
    };
    let before = match std::fs::read_to_string(&exclude) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(fail(e)),
    };
    if before.lines().any(|l| l.trim() == line) {
        return Ok(());
    }
    if let Some(parent) = exclude.parent() {
        std::fs::create_dir_all(parent).map_err(fail)?;
    }
    let mut text = before;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&line);
    text.push('\n');
    std::fs::write(&exclude, text).map_err(fail)
}

/// Clones like `git clone`: `source` is a URL or local path; `dest` must not exist or be empty.
pub fn clone_repo(source: &str, dest: &str) -> Result<()> {
    Git(None).run(&["clone", "--", source, dest])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs git in `dir` as a committer; whether it succeeded.
    fn git_in(dir: &Path, args: &[&str]) -> bool {
        std::process::Command::new("git")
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
            .is_ok_and(|o| o.status.success())
    }

    /// A throwaway repo with one commit on `main`; `None` when git is not installed.
    fn repo(name: &str) -> Option<std::path::PathBuf> {
        let dir = crate::fixtures::scratch(name);
        // `scratch` does not make the folder: without this, git fails and the test passes unrun
        std::fs::create_dir_all(&dir).ok()?;
        (git_in(&dir, &["init", "-q", "-b", "main"])
            && git_in(&dir, &["commit", "-q", "--allow-empty", "-m", "a"]))
        .then_some(dir)
    }

    fn run(dir: &Path, args: &[&str]) {
        assert!(git_in(dir, args), "git {args:?}");
    }

    #[test]
    fn a_branch_with_unmerged_commits_is_kept() {
        let Some(dir) = repo("git-unmerged") else {
            return;
        };
        let base = dir.to_str().unwrap();
        run(&dir, &["checkout", "-q", "-b", "feat/x"]);
        run(&dir, &["commit", "-q", "--allow-empty", "-m", "work"]);
        run(&dir, &["checkout", "-q", "main"]);

        assert!(!delete_branch(base, "feat/x").unwrap());
        assert!(exists("feat/x", base), "the branch is still there");

        run(&dir, &["merge", "-q", "feat/x"]);
        assert!(delete_branch(base, "feat/x").unwrap());
        assert!(!exists("feat/x", base));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_branch_with_no_commits_of_its_own_is_deleted() {
        let Some(dir) = repo("git-fresh") else { return };
        let base = dir.to_str().unwrap();
        run(&dir, &["branch", "feat/y"]);
        assert!(delete_branch(base, "feat/y").unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Task 436 R3: a branch whose commits are all on `main` by patch (cherry-picked, so with
    /// other shas) counts as merged and is deleted; one with a commit `main` lacks is kept.
    /// Fails before 436: `is_merged` asks only whether the branch's tip is an ancestor.
    #[test]
    fn a_branch_whose_commits_are_all_cherry_picked_is_deleted() {
        // not `repo`: it gives up (and the test passes) when the folder is missing
        let dir = crate::fixtures::git_repo("git-picked");
        let base = dir.to_str().unwrap();
        let commit = |file: &str| {
            std::fs::write(dir.join(file), file).unwrap();
            run(&dir, &["add", file]);
            run(&dir, &["commit", "-q", "-m", file]);
        };
        run(&dir, &["checkout", "-q", "-b", "feat/x"]);
        commit("a.txt");
        commit("b.txt");
        run(&dir, &["checkout", "-q", "main"]);
        // main moves on, so a pick gets a new parent and a new sha (in the same second, on the
        // same parent, git would make the very same commit, merged by ancestry)
        commit("m.txt");

        run(&dir, &["cherry-pick", "feat/x~1"]);
        assert!(!is_merged(base, "feat/x"), "b.txt is only on the branch");
        assert!(!delete_branch(base, "feat/x").unwrap());

        run(&dir, &["cherry-pick", "feat/x"]);
        assert!(
            is_merged(base, "feat/x"),
            "every commit is on main by patch"
        );
        assert!(delete_branch(base, "feat/x").unwrap());
        assert!(!exists("feat/x", base));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Task 436 R7: the landing merges while the database's write lock is held, so `merge` must
    /// never wait on an editor for the merge message. `GIT_MERGE_AUTOEDIT=yes` makes git ask the
    /// editor as it does from a terminal (`iter task done --save` in a shell), and
    /// `GIT_EDITOR=false` makes that editor fail: a merge without `--no-edit` stops "Not committing
    /// merge". The body runs in a child of the test binary, so the environment of the other tests
    /// is never changed. Fails before 436's `--no-edit`.
    #[test]
    fn merging_a_diverged_branch_never_opens_an_editor() {
        const CHILD: &str = "ITER_TEST_MERGE_EDITOR_CHILD";
        let name = "merging_a_diverged_branch_never_opens_an_editor";
        if std::env::var_os(CHILD).is_none() {
            let module = module_path!().split_once("::").map_or("", |(_, m)| m);
            let test = format!("{module}::{name}");
            let out = std::process::Command::new(std::env::current_exe().expect("the test binary"))
                .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env("GIT_MERGE_AUTOEDIT", "yes")
                .env("GIT_EDITOR", "false")
                // `merge` commits as whoever git is configured for: a committer, unsigned
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", "commit.gpgsign")
                .env("GIT_CONFIG_VALUE_0", "false")
                .output()
                .expect("the test binary runs");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success() && stdout.contains("1 passed"),
                "{test} with an editor that fails:\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
            );
            return;
        }

        let dir = crate::fixtures::git_repo("git-merge-no-editor");
        let base = dir.to_str().unwrap();
        let commit = |file: &str| {
            std::fs::write(dir.join(file), file).unwrap();
            run(&dir, &["add", file]);
            run(&dir, &["commit", "-q", "-m", file]);
        };
        run(&dir, &["checkout", "-q", "-b", "feat/x"]);
        commit("b.txt");
        run(&dir, &["checkout", "-q", "main"]);
        // main moves on: no fast-forward, so git makes a merge commit and wants its message
        commit("m.txt");

        let clean = merge(base, "feat/x").expect("git runs");
        assert!(clean, "the merge commits without asking an editor");
        assert!(dir.join("b.txt").is_file(), "the branch's work is on main");
        assert!(
            is_merged(base, "feat/x"),
            "the merge is committed, not left waiting"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn exists(branch: &str, base: &str) -> bool {
        process::succeeds(
            "git",
            Some(base),
            &["rev-parse", "--verify", "--quiet", branch],
        )
    }
}
