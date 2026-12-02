//! R5 of task 340: `iter session new` merges into `<cwd>/.claude/settings.local.json` the Claude
//! Code hooks that tell iter when claude waits for the user and when it works again: `Stop`
//! and `Notification` run `iter internal agent awaiting`, `UserPromptSubmit` and `PreToolUse`
//! run `... working`. What the file held is kept, a second run adds nothing, and a file that
//! will not parse is left alone with a warning.
//!
//! Task 343: the file is shared by every session of a folder with no worktree, so the hooks
//! name no task (R1, R2: the task is found like `locate::current_task`), leave with the last
//! session (R3), are kept out of git through the repository's `info/exclude` (R4), and the
//! file keeps its key order (R5).
//!
//! Task 342 R1: `PostToolUse` and `PostToolUseFailure` run `... working` too, so the marker a
//! permission prompt set goes as soon as the approved tool finishes; the user's own PostToolUse
//! hooks (matcher included) stay beside ours. Fails today: neither event gets a hook.
//!
//! The API these tests assume, in `iter_core::workspace::claude_hooks` (moved from the cli so
//! `workspace::teardown` can take the hooks out):
//! - `install(cwd: &Path) -> Option<String>`: `None` once merged (or already there),
//!   `Some(warning)` when the file was left as it was.
//! - `remove(cwd: &Path) -> Option<String>`: takes iter's hooks out; `None` when done (or
//!   nothing to do), `Some(warning)` when the file was left as it was.
//!
//! Fails today: there is no `iter_core::workspace::claude_hooks`.

use super::claude_hooks::{install, remove};
use crate::fixtures;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const AWAITING: [&str; 2] = ["Stop", "Notification"];
const WORKING: [&str; 4] = [
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
];

fn settings(cwd: &Path) -> PathBuf {
    cwd.join(".claude").join("settings.local.json")
}

fn raw(cwd: &Path) -> String {
    std::fs::read_to_string(settings(cwd)).expect("the settings file is there")
}

fn read(cwd: &Path) -> Value {
    let text = raw(cwd);
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

fn put(cwd: &Path, text: &str) {
    std::fs::create_dir_all(cwd.join(".claude")).expect("the folder");
    std::fs::write(settings(cwd), text).expect("the settings file");
}

/// The commands of every hook under `event`, in the file's shape: `hooks.<event>` is a list of
/// matcher groups, each with its own `hooks` list of `{type: command, command}`.
fn commands(settings: &Value, event: &str) -> Vec<String> {
    settings["hooks"][event]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group["hooks"].as_array().into_iter().flatten())
        .filter(|hook| hook["type"] == "command")
        .filter_map(|hook| hook["command"].as_str().map(String::from))
        .collect()
}

/// Every command of iter's under any event: `… internal agent …`.
fn all_ours(settings: &Value) -> Vec<String> {
    AWAITING
        .iter()
        .chain(WORKING.iter())
        .flat_map(|event| commands(settings, event))
        .filter(|c| c.contains(" internal agent "))
        .collect()
}

/// The hooks of iter under `event` that run `… internal agent <word>`, with no task.
fn ours(settings: &Value, event: &str, word: &str) -> usize {
    commands(settings, event)
        .iter()
        .filter(|c| c.ends_with(&format!(" internal agent {word}")))
        .count()
}

/// The six hooks, each once, none naming a task.
fn assert_installed(settings: &Value) {
    for event in AWAITING {
        assert_eq!(
            ours(settings, event, "awaiting"),
            1,
            "{event}: {settings:#}"
        );
        assert_eq!(ours(settings, event, "working"), 0, "{event}: {settings:#}");
    }
    for event in WORKING {
        assert_eq!(ours(settings, event, "working"), 1, "{event}: {settings:#}");
        assert_eq!(
            ours(settings, event, "awaiting"),
            0,
            "{event}: {settings:#}"
        );
    }
    assert_eq!(all_ours(settings).len(), 6, "only the six: {settings:#}");
}

fn cwd(tag: &str) -> PathBuf {
    let dir = fixtures::scratch(&format!("hooks343-{tag}"));
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

// ---- task 340: installing ----

/// No `.claude` folder yet: it is made, with the six hooks.
#[test]
fn hooks_are_written_where_there_were_none() {
    let cwd = cwd("none");
    assert_eq!(install(&cwd), None);
    assert_installed(&read(&cwd));
}

/// An empty settings file is a file with nothing in it yet, not a broken one.
#[test]
fn an_empty_file_gets_the_hooks() {
    let cwd = cwd("empty");
    put(&cwd, "");
    assert_eq!(install(&cwd), None);
    assert_installed(&read(&cwd));
}

/// The user's own keys and hooks stay: other settings, hooks of theirs under events iter also
/// uses (`Stop`, and since task 342 `PostToolUse`, whose `Edit` matcher group stays as it was
/// beside ours), an event iter does not use. A second install leaves the file byte for byte.
#[test]
fn the_users_settings_and_hooks_are_kept() {
    let cwd = cwd("kept");
    let theirs = json!({
        "permissions": { "allow": ["Bash(ls:*)"] },
        "hooks": {
            "Stop": [ { "hooks": [ { "type": "command", "command": "say done" } ] } ],
            "PostToolUse": [ { "matcher": "Edit", "hooks": [ { "type": "command", "command": "cargo fmt" } ] } ],
            "SessionStart": [ { "hooks": [ { "type": "command", "command": "echo hi" } ] } ]
        }
    });
    put(&cwd, &theirs.to_string());
    assert_eq!(install(&cwd), None);
    let now = read(&cwd);
    assert_installed(&now);
    assert_eq!(now["permissions"], theirs["permissions"], "{now:#}");
    assert_eq!(
        commands(&now, "Stop")
            .iter()
            .filter(|c| *c == "say done")
            .count(),
        1,
        "{now:#}"
    );
    assert_eq!(
        now["hooks"]["PostToolUse"][0], theirs["hooks"]["PostToolUse"][0],
        "the user's PostToolUse group is kept as it was: {now:#}"
    );
    assert_eq!(
        commands(&now, "PostToolUse")
            .iter()
            .filter(|c| *c == "cargo fmt")
            .count(),
        1,
        "{now:#}"
    );
    assert_eq!(
        now["hooks"]["SessionStart"],
        theirs["hooks"]["SessionStart"]
    );
    let once = raw(&cwd);
    assert_eq!(install(&cwd), None);
    assert_eq!(raw(&cwd), once, "a second install changes nothing");
}

/// A file that will not parse is the user's to fix: left byte for byte, and a warning said,
/// so `session new` goes on.
#[test]
fn a_file_that_will_not_parse_is_left_alone_with_a_warning() {
    let cwd = cwd("corrupt");
    let broken = "{ \"permissions\": { \"allow\": [ \n";
    put(&cwd, broken);
    let warning = install(&cwd).expect("a warning");
    assert!(!warning.trim().is_empty());
    assert_eq!(raw(&cwd), broken);
}

// ---- R2: two sessions on one folder ----

/// R2 of task 343: a second `session new` on the same folder (another task, no worktree) finds
/// the very hooks it would write and leaves the file byte for byte: nothing to rewrite, and
/// nothing that names the first task for the second to replace. Fails today: the hooks carry
/// the task id, so the second session rewrites them for its own task.
#[test]
fn a_second_install_on_a_shared_folder_changes_nothing() {
    let cwd = cwd("twice");
    assert_eq!(install(&cwd), None);
    let once = raw(&cwd);
    assert_eq!(install(&cwd), None);
    assert_eq!(raw(&cwd), once, "the file is left as it was");
    assert_installed(&read(&cwd));
}

/// R2 of task 343: the hooks an older iter wrote, `… internal agent 7 awaiting` (and those of
/// another binary), are replaced by the form with no task, not kept beside it: a claude
/// restarted in another session would else still report to task 7. The user's hook stays.
/// Fails today: the new form carries the id, and an old one under the same id stays.
#[test]
fn the_old_hooks_with_a_task_id_are_replaced() {
    let cwd = cwd("old-form");
    let old = |bin: &str, word: &str| {
        json!({ "hooks": [ { "type": "command",
            "command": format!("trap 'exit 0' EXIT; exec >/dev/null 2>&1; {bin} internal agent 7 {word}") } ] })
    };
    let before = json!({
        "hooks": {
            "Stop": [ old("/old/iter", "awaiting"), { "hooks": [ { "type": "command", "command": "say done" } ] } ],
            "Notification": [ old("iter", "awaiting") ],
            "UserPromptSubmit": [ old("/old/iter", "working") ],
            "PreToolUse": [ old("iter", "working") ]
        }
    });
    put(&cwd, &before.to_string());
    assert_eq!(install(&cwd), None);
    let now = read(&cwd);
    assert_installed(&now);
    assert!(
        !raw(&cwd).contains("agent 7 "),
        "no hook names task 7: {now:#}"
    );
    assert!(
        commands(&now, "Stop").contains(&"say done".to_string()),
        "{now:#}"
    );
}

// ---- R3: taking the hooks out ----

/// R3 of task 343: `remove` takes iter's six hooks out and nothing else: the user's keys, their
/// hook under an event iter uses, an event iter does not use. An event left with no group goes,
/// and so does a group left with no hook. Fails today: there is no `remove`.
#[test]
fn remove_takes_out_only_iters_hooks() {
    let cwd = cwd("remove-kept");
    put(
        &cwd,
        &json!({
            "permissions": { "allow": ["Bash(ls:*)"] },
            "hooks": {
                "Stop": [ { "hooks": [ { "type": "command", "command": "say done" } ] } ],
                "PostToolUse": [ { "matcher": "Edit", "hooks": [ { "type": "command", "command": "cargo fmt" } ] } ]
            }
        })
        .to_string(),
    );
    assert_eq!(install(&cwd), None);
    assert_eq!(remove(&cwd), None);
    let now = read(&cwd);
    assert!(all_ours(&now).is_empty(), "iter's hooks are gone: {now:#}");
    assert_eq!(now["permissions"]["allow"][0], "Bash(ls:*)", "{now:#}");
    assert_eq!(commands(&now, "Stop"), ["say done"], "{now:#}");
    assert_eq!(
        now["hooks"]["Stop"].as_array().map(Vec::len),
        Some(1),
        "no empty group is left: {now:#}"
    );
    assert_eq!(commands(&now, "PostToolUse"), ["cargo fmt"], "{now:#}");
    let hooks = now["hooks"].as_object().expect("the user's hooks");
    for event in [
        "Notification",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUseFailure",
    ] {
        assert!(
            !hooks.contains_key(event),
            "{event} left empty goes: {now:#}"
        );
    }
}

/// R3 of task 343: a `hooks` that holds nothing once iter's are out goes; the rest stays.
#[test]
fn remove_drops_a_hooks_key_left_empty() {
    let cwd = cwd("remove-hooks-key");
    put(&cwd, r#"{"permissions":{"allow":["Bash(ls:*)"]}}"#);
    assert_eq!(install(&cwd), None);
    assert_eq!(remove(&cwd), None);
    let now = read(&cwd);
    assert_eq!(
        now,
        json!({"permissions":{"allow":["Bash(ls:*)"]}}),
        "{now:#}"
    );
}

/// R3 of task 343: a file iter made and nobody added to is `{}` once the hooks are out: it is
/// deleted, so no stray settings file stays in the user's folder.
#[test]
fn remove_deletes_a_file_left_empty() {
    let cwd = cwd("remove-empty");
    assert_eq!(install(&cwd), None);
    assert_eq!(remove(&cwd), None);
    assert!(!settings(&cwd).exists(), "the file is gone");
}

/// R3 of task 343: a file that will not parse is left byte for byte, with a warning; no file at
/// all is nothing to do (none is made).
#[test]
fn remove_leaves_a_broken_file_alone_and_makes_none() {
    let cwd = cwd("remove-broken");
    let broken = "{ \"hooks\": { \n";
    put(&cwd, broken);
    let warning = remove(&cwd).expect("a warning");
    assert!(!warning.trim().is_empty());
    assert_eq!(raw(&cwd), broken);

    let bare = self::cwd("remove-none");
    assert_eq!(remove(&bare), None);
    assert!(!settings(&bare).exists(), "no file is made");
}

/// R3 of task 343: the old form (`internal agent 7 awaiting`) is iter's too and goes.
#[test]
fn remove_takes_out_the_old_form_too() {
    let cwd = cwd("remove-old");
    put(
        &cwd,
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"trap 'exit 0' EXIT; exec >/dev/null 2>&1; /old/iter internal agent 7 awaiting"}]}]}}"#,
    );
    assert_eq!(remove(&cwd), None);
    assert!(!settings(&cwd).exists(), "nothing else was there: deleted");
}

// ---- R4: kept out of git ----

/// `git <args>` in `dir`: whether it succeeded.
fn git_ok(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs")
        .status
        .success()
}

/// A scratch repository that ignores nothing of the user's: their global excludes file could
/// already ignore `.claude/settings.local.json` and hide what iter does.
fn repo(tag: &str) -> PathBuf {
    let repo = fixtures::git_repo(&format!("hooks343-{tag}"));
    fixtures::git_in(&repo, &["config", "core.excludesFile", "/dev/null"]);
    repo
}

fn exclude(repo: &Path) -> String {
    std::fs::read_to_string(repo.join(".git").join("info").join("exclude")).unwrap_or_default()
}

const LINE: &str = "/.claude/settings.local.json";

/// R4 of task 343: in a repository that does not ignore the file, installing adds
/// `/.claude/settings.local.json` to `.git/info/exclude` (never to a `.gitignore`, which is
/// tracked), so an agent's `git add -A` cannot commit it; a second install adds it no second
/// time. Fails today: nothing is ignored.
#[test]
fn the_file_is_kept_out_of_git_once() {
    let repo = repo("exclude");
    assert!(!git_ok(
        &repo,
        &["check-ignore", "-q", ".claude/settings.local.json"]
    ));
    assert_eq!(install(&repo), None);
    assert!(
        git_ok(
            &repo,
            &["check-ignore", "-q", ".claude/settings.local.json"]
        ),
        "ignored once installed; info/exclude:\n{}",
        exclude(&repo)
    );
    assert_eq!(install(&repo), None);
    assert_eq!(
        exclude(&repo).lines().filter(|l| l.trim() == LINE).count(),
        1,
        "once: {}",
        exclude(&repo)
    );
    assert!(!repo.join(".gitignore").exists(), "no .gitignore is made");
}

/// R4 of task 343: a repository that already ignores the file (its `.gitignore` says so) is
/// left as it is: neither `info/exclude` nor the `.gitignore` changes.
#[test]
fn a_file_already_ignored_changes_nothing_in_git() {
    let repo = repo("ignored");
    std::fs::write(repo.join(".gitignore"), ".claude/\n").expect("a .gitignore");
    let before = exclude(&repo);
    assert_eq!(install(&repo), None);
    assert_eq!(exclude(&repo), before, "info/exclude untouched");
    assert_eq!(
        std::fs::read_to_string(repo.join(".gitignore")).expect("the .gitignore"),
        ".claude/\n"
    );
}

/// R4 of task 343: in a worktree, the exclude is the repository's (`git rev-parse --git-path
/// info/exclude` points to the main `.git`, shared by every worktree), and the file is ignored
/// there.
#[test]
fn in_a_worktree_the_file_is_ignored_through_the_repositorys_exclude() {
    let repo = repo("exclude-wt");
    let wt = repo.join(".iter-worktrees").join("1-x");
    fixtures::git_in(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "x",
            &wt.display().to_string(),
        ],
    );
    assert_eq!(install(&wt), None);
    assert!(
        git_ok(&wt, &["check-ignore", "-q", ".claude/settings.local.json"]),
        "ignored in the worktree; info/exclude:\n{}",
        exclude(&repo)
    );
    assert!(exclude(&repo).lines().any(|l| l.trim() == LINE));
}

/// R4 of task 343: a folder outside any repository gets the hooks and nothing else.
#[test]
fn outside_a_repository_the_hooks_are_installed_all_the_same() {
    let cwd = cwd("no-repo");
    assert!(
        !git_ok(&cwd, &["rev-parse", "--git-dir"]),
        "the scratch folder is in no repository"
    );
    assert_eq!(install(&cwd), None);
    assert_installed(&read(&cwd));
}

// ---- R5: key order ----

/// R5 of task 343: the file keeps the user's key order through an install and a removal (a
/// `serde_json` without `preserve_order` sorts keys, rewriting every line of a file the user
/// keeps by hand). Fails today: `alpha` comes before `zeta` once installed.
#[test]
fn the_users_key_order_is_kept() {
    let cwd = cwd("order");
    put(
        &cwd,
        r#"{"zeta":1,"alpha":2,"hooks":{"Stop":[],"PostToolUse":[]}}"#,
    );
    let order = |text: &str| {
        let at = |key: &str| {
            text.find(&format!("\"{key}\""))
                .unwrap_or_else(|| panic!("{key} in {text}"))
        };
        (at("zeta") < at("alpha"), at("Stop") < at("PostToolUse"))
    };
    assert_eq!(install(&cwd), None);
    assert_eq!(order(&raw(&cwd)), (true, true), "installed: {}", raw(&cwd));
    assert_eq!(remove(&cwd), None);
    let text = raw(&cwd);
    let at = |key: &str| text.find(&format!("\"{key}\"")).expect("kept");
    assert!(at("zeta") < at("alpha"), "removed: {text}");
}
