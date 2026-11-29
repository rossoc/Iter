//! The Claude Code hooks `iter session new` merges into `<cwd>/.claude/settings.local.json`, so
//! the claude in a task's session tells iter when it waits for the user and when it works again
//! (task 340): `Stop` and `Notification` run `iter internal agent <task> awaiting`,
//! `UserPromptSubmit` and `PreToolUse` run `... working`. The file is only ever merged into:
//! the user's keys and hooks stay, a second run adds nothing, and a file that will not parse is
//! left alone.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// Each hook event iter uses and the word its command ends with.
const EVENTS: [(&str, &str); 4] = [
    ("Stop", "awaiting"),
    ("Notification", "awaiting"),
    ("UserPromptSubmit", "working"),
    ("PreToolUse", "working"),
];

/// What marks a command as one of iter's hooks.
const MARK: &str = " internal agent ";

fn settings_path(cwd: &Path) -> PathBuf {
    cwd.join(".claude").join("settings.local.json")
}

/// What every hook command starts with: whatever iter does (a later build without `internal
/// agent` exits 2, a missing binary 127), the shell exits 0, because Claude Code reads exit 2
/// from PreToolUse, UserPromptSubmit or Stop as "block". Silenced, so it shows no hook error.
const NEVER_BLOCK: &str = "trap 'exit 0' EXIT; exec >/dev/null 2>&1; ";

/// The command a hook runs: this binary, `internal agent <task> <word>`, never blocking claude.
fn command(task_id: i64, word: &str) -> String {
    let bin = iter_core::process::host()
        .map(|p| iter_core::process::shell_word(&p.display().to_string()))
        .unwrap_or_else(|_| "iter".to_string());
    format!("{NEVER_BLOCK}{bin}{MARK}{task_id} {word}")
}

/// Whether `cmd` is a hook of iter's (any binary, any task).
fn is_ours(cmd: &str) -> bool {
    cmd.contains(MARK) && (cmd.ends_with(" awaiting") || cmd.ends_with(" working"))
}

/// Merges the hooks for `task_id` into the settings of `cwd`. `None` once merged (or already
/// there); `Some(warning)` when the file was left as it was.
pub fn install(cwd: &Path, task_id: i64) -> Option<String> {
    let path = settings_path(cwd);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Some(format!("couldn't read {}: {e}", path.display())),
    };
    let mut settings: Value = if text.trim().is_empty() {
        json!({})
    } else {
        match serde_json::from_str(&text) {
            Ok(v @ Value::Object(_)) => v,
            Ok(_) => return Some(format!("{} is not a JSON object", path.display())),
            Err(e) => return Some(format!("couldn't parse {}: {e}", path.display())),
        }
    };
    if !merge(&mut settings, task_id) && !text.trim().is_empty() {
        return None;
    }
    let mut out = serde_json::to_string_pretty(&settings).expect("JSON serializes");
    out.push('\n');
    write(&path, &out).err()
}

/// Puts iter's hooks for `task_id` into `settings`; whether anything changed. A hook of iter's
/// for another task or binary under the same event is replaced, the rest is kept.
fn merge(settings: &mut Value, task_id: i64) -> bool {
    let Some(root) = settings.as_object_mut() else {
        return false;
    };
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    if !hooks.is_object() {
        *hooks = Value::Object(Map::new());
    }
    let hooks = hooks.as_object_mut().expect("an object");
    let mut changed = false;
    for (event, word) in EVENTS {
        let wanted = command(task_id, word);
        let groups = hooks
            .entry(event)
            .or_insert_with(|| Value::Array(Vec::new()));
        if !groups.is_array() {
            *groups = Value::Array(Vec::new());
        }
        let groups = groups.as_array_mut().expect("an array");
        let commands = |g: &Value| -> Vec<String> {
            g["hooks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|h| h["command"].as_str().map(String::from))
                .collect()
        };
        if groups.iter().any(|g| commands(g).contains(&wanted)) {
            continue;
        }
        // a stale hook of iter's (another task, another binary): taken out, then ours added
        groups.retain_mut(|group| {
            let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            let before = list.len();
            list.retain(|h| !h["command"].as_str().is_some_and(is_ours));
            // a group left empty by taking ours out goes too
            !(list.is_empty() && before > 0)
        });
        groups.push(json!({ "hooks": [ { "type": "command", "command": wanted } ] }));
        changed = true;
    }
    changed
}

/// Writes `text` through a file beside `path`, renamed over, so claude never reads half of it.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("couldn't write {}: {e}", path.display());
    let dir = path.parent().expect("a settings file has a folder");
    std::fs::create_dir_all(dir).map_err(fail)?;
    let tmp = dir.join(format!(".settings.local.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        fail(e)
    })
}
