//! R5 of task 340: `iter session new` merges into `<cwd>/.claude/settings.local.json` the Claude
//! Code hooks that tell iter when claude waits for the user and when it works again: `Stop`
//! and `Notification` run `iter internal agent <task-id> awaiting`, `UserPromptSubmit` and
//! `PreToolUse` run `... working`. What the file held is kept, a second run adds nothing, and a
//! file that will not parse is left alone with a warning.
//!
//! The API these tests assume: `claude_hooks::install(cwd: &Path, task_id: i64) ->
//! Option<String>`: `None` once merged, `Some(warning)` when the file was left as it was.
//! Fails today: there is no `claude_hooks`.

use crate::claude_hooks::install;
use iter_core::fixtures;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const AWAITING: [&str; 2] = ["Stop", "Notification"];
const WORKING: [&str; 2] = ["UserPromptSubmit", "PreToolUse"];

fn settings(cwd: &Path) -> PathBuf {
    cwd.join(".claude").join("settings.local.json")
}

fn read(cwd: &Path) -> Value {
    let text = std::fs::read_to_string(settings(cwd)).expect("the settings file is there");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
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

/// The hooks of iter for `task` under `event`: `… internal agent <task> <word>`.
fn ours(settings: &Value, event: &str, task: i64, word: &str) -> usize {
    commands(settings, event)
        .iter()
        .filter(|c| c.contains("internal agent") && c.ends_with(&format!("{task} {word}")))
        .count()
}

fn assert_installed(settings: &Value, task: i64) {
    for event in AWAITING {
        assert_eq!(
            ours(settings, event, task, "awaiting"),
            1,
            "{event}: {settings:#}"
        );
        assert_eq!(
            ours(settings, event, task, "working"),
            0,
            "{event}: {settings:#}"
        );
    }
    for event in WORKING {
        assert_eq!(
            ours(settings, event, task, "working"),
            1,
            "{event}: {settings:#}"
        );
        assert_eq!(
            ours(settings, event, task, "awaiting"),
            0,
            "{event}: {settings:#}"
        );
    }
}

fn cwd(tag: &str) -> PathBuf {
    let dir = fixtures::scratch(&format!("hooks340-{tag}"));
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

/// No `.claude` folder yet: it is made, with the four hooks.
#[test]
fn hooks_are_written_where_there_were_none() {
    let cwd = cwd("none");
    assert_eq!(install(&cwd, 42), None);
    assert_installed(&read(&cwd), 42);
}

/// An empty settings file is a file with nothing in it yet, not a broken one.
#[test]
fn an_empty_file_gets_the_hooks() {
    let cwd = cwd("empty");
    std::fs::create_dir_all(cwd.join(".claude")).expect("the folder");
    std::fs::write(settings(&cwd), "").expect("an empty file");
    assert_eq!(install(&cwd, 7), None);
    assert_installed(&read(&cwd), 7);
}

/// The user's own keys and hooks stay: other settings, a hook of theirs under an event iter
/// also uses, an event iter does not use.
#[test]
fn the_users_settings_and_hooks_are_kept() {
    let cwd = cwd("kept");
    std::fs::create_dir_all(cwd.join(".claude")).expect("the folder");
    let theirs = json!({
        "permissions": { "allow": ["Bash(ls:*)"] },
        "hooks": {
            "Stop": [ { "hooks": [ { "type": "command", "command": "say done" } ] } ],
            "PostToolUse": [ { "matcher": "Edit", "hooks": [ { "type": "command", "command": "cargo fmt" } ] } ]
        }
    });
    std::fs::write(settings(&cwd), theirs.to_string()).expect("their settings");
    assert_eq!(install(&cwd, 3), None);
    let now = read(&cwd);
    assert_installed(&now, 3);
    assert_eq!(now["permissions"], theirs["permissions"], "{now:#}");
    assert_eq!(
        commands(&now, "Stop")
            .iter()
            .filter(|c| *c == "say done")
            .count(),
        1,
        "{now:#}"
    );
    assert_eq!(commands(&now, "PostToolUse"), ["cargo fmt"], "{now:#}");
    assert_eq!(now["hooks"]["PostToolUse"][0]["matcher"], "Edit", "{now:#}");
}

/// A second `session new` (a restart, the adopted workspace of an agent) adds no duplicates.
#[test]
fn running_it_twice_adds_nothing() {
    let cwd = cwd("twice");
    assert_eq!(install(&cwd, 5), None);
    let once = read(&cwd);
    assert_eq!(install(&cwd, 5), None);
    let twice = read(&cwd);
    assert_installed(&twice, 5);
    assert_eq!(once, twice);
}

/// A file that will not parse is the user's to fix: left byte for byte, and a warning said,
/// so `session new` goes on.
#[test]
fn a_file_that_will_not_parse_is_left_alone_with_a_warning() {
    let cwd = cwd("corrupt");
    std::fs::create_dir_all(cwd.join(".claude")).expect("the folder");
    let broken = "{ \"permissions\": { \"allow\": [ \n";
    std::fs::write(settings(&cwd), broken).expect("a broken file");
    let warning = install(&cwd, 9).expect("a warning");
    assert!(!warning.trim().is_empty());
    assert_eq!(
        std::fs::read_to_string(settings(&cwd)).expect("still there"),
        broken
    );
}
