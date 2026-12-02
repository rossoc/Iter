//! The Claude Code hooks `iter session new` merges into `<cwd>/.claude/settings.local.json`, so
//! the claude in a task's session tells iter when it waits for the user and when it works again
//! (task 340): `Stop` and `Notification` run `iter internal agent awaiting`; `UserPromptSubmit`,
//! `PreToolUse`, `PostToolUse` and `PostToolUseFailure` run `... working`. The last two (task
//! 342) clear the marker a permission prompt set as soon as the approved tool finishes, so a
//! long tool keeps the task Awaiting until it ends. A user's own hooks under the same events
//! (a `PostToolUse` formatter, say) stay beside iter's.
//!
//! With no worktree the file is the project folder's, shared by every session there (task 343):
//! so a hook names no task (`internal agent` finds it like every command, through `ITER_TASK`,
//! the worktree or the tmux session), a second session leaves the file as it is, and
//! [`remove`] takes the hooks out when the last session of the folder is torn down. The file is
//! only ever merged into, in its own key order: the user's keys and hooks stay, and a file that
//! will not parse is left alone. In a repository it is kept out of git through `info/exclude`.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// Each hook event iter uses and the word its command ends with.
const EVENTS: [(&str, &str); 6] = [
    ("Stop", "awaiting"),
    ("Notification", "awaiting"),
    ("UserPromptSubmit", "working"),
    ("PreToolUse", "working"),
    ("PostToolUse", "working"),
    ("PostToolUseFailure", "working"),
];

/// What marks a command as one of iter's hooks.
const MARK: &str = " internal agent ";

/// The settings file, relative to the folder claude runs in.
const FILE: &str = ".claude/settings.local.json";

fn settings_path(cwd: &Path) -> PathBuf {
    cwd.join(".claude").join("settings.local.json")
}

/// What every hook command starts with: whatever iter does (a later build without `internal
/// agent` exits 2, a missing binary 127), the shell exits 0, because Claude Code reads exit 2
/// from PreToolUse, UserPromptSubmit or Stop as "block". Silenced, so it shows no hook error.
const NEVER_BLOCK: &str = "trap 'exit 0' EXIT; exec >/dev/null 2>&1; ";

/// The command a hook runs: this binary, `internal agent <word>`, never blocking claude. It
/// names no task: the file may be shared by several sessions.
fn command(word: &str) -> String {
    let bin = crate::process::host()
        .map(|p| crate::process::shell_word(&p.display().to_string()))
        .unwrap_or_else(|_| "iter".to_string());
    format!("{NEVER_BLOCK}{bin}{MARK}{word}")
}

/// Whether `cmd` is a hook of iter's: any binary, with a task id (before task 343) or without.
fn is_ours(cmd: &str) -> bool {
    cmd.contains(MARK) && (cmd.ends_with(" awaiting") || cmd.ends_with(" working"))
}

/// The settings in `path`: `Ok(None)` when there is no file or it is empty, `Err(warning)` when
/// it cannot be read or is not a JSON object.
fn read(path: &Path) -> Result<Option<Value>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("couldn't read {}: {e}", path.display())),
    };
    if text.trim().is_empty() {
        return Ok(None);
    }
    match serde_json::from_str(&text) {
        Ok(v @ Value::Object(_)) => Ok(Some(v)),
        Ok(_) => Err(format!("{} is not a JSON object", path.display())),
        Err(e) => Err(format!("couldn't parse {}: {e}", path.display())),
    }
}

/// Merges iter's hooks into the settings of `cwd`. `None` once merged (or already there);
/// `Some(warning)` when the file was left as it was. In a repository that does not ignore the
/// file yet, it is added to the repository's `info/exclude`; failing that is only said.
pub fn install(cwd: &Path) -> Option<String> {
    let path = settings_path(cwd);
    let mut settings = match read(&path) {
        Ok(Some(settings)) => settings,
        Ok(None) => json!({}),
        Err(warning) => return Some(warning),
    };
    // a file with none of the hooks (none at all, or empty) always changes
    if merge(&mut settings)
        && let Err(warning) = write(&path, &settings)
    {
        return Some(warning);
    }
    // also when the hooks were already there: an older iter wrote them without this
    if let Err(e) = crate::git::exclude(&cwd.display().to_string(), FILE) {
        eprintln!("warning: couldn't keep {FILE} out of git: {e}");
    }
    None
}

/// Puts iter's hooks into `settings`; whether anything changed. A hook of iter's in another
/// form (a task id, another binary) under the same event is replaced, the rest is kept.
fn merge(settings: &mut Value) -> bool {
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
        let wanted = command(word);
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
        let mine = |g: &Value| commands(g).iter().filter(|c| is_ours(c)).count();
        // exactly the wanted hook, once: nothing to do
        if groups.iter().any(|g| commands(g).contains(&wanted))
            && groups.iter().map(mine).sum::<usize>() == 1
        {
            continue;
        }
        strip_groups(groups);
        groups.push(json!({ "hooks": [ { "type": "command", "command": wanted } ] }));
        changed = true;
    }
    changed
}

/// Takes iter's hooks out of an event's matcher groups; whether any went. A group left with no
/// hook by that goes too.
fn strip_groups(groups: &mut Vec<Value>) -> bool {
    let mut changed = false;
    groups.retain_mut(|group| {
        let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        let before = list.len();
        list.retain(|h| !h["command"].as_str().is_some_and(is_ours));
        if list.len() == before {
            return true;
        }
        changed = true;
        !list.is_empty()
    });
    changed
}

/// Takes iter's hooks (with a task id or without) out of the settings of `cwd`, for the
/// teardown of the last session working there. The user's keys and hooks stay; an event, the
/// `hooks` key, or the file itself left empty by it goes. `None` when done or nothing to do;
/// `Some(warning)` when the file was left as it was.
pub fn remove(cwd: &Path) -> Option<String> {
    let path = settings_path(cwd);
    let mut settings = match read(&path) {
        Ok(Some(settings)) => settings,
        Ok(None) => return None,
        Err(warning) => return Some(warning),
    };
    if !strip(&mut settings) {
        return None;
    }
    if settings.as_object().is_some_and(Map::is_empty) {
        return std::fs::remove_file(&path)
            .err()
            .map(|e| format!("couldn't delete {}: {e}", path.display()));
    }
    write(&path, &settings).err()
}

/// Takes iter's hooks out of `settings`; whether any went.
fn strip(settings: &mut Value) -> bool {
    let Some(root) = settings.as_object_mut() else {
        return false;
    };
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return false;
    };
    let mut changed = false;
    // `retain` keeps the order (`remove` would swap the last key into the gap)
    hooks.retain(|_, groups| {
        let Some(list) = groups.as_array_mut() else {
            return true;
        };
        if !strip_groups(list) {
            return true;
        }
        changed = true;
        !list.is_empty()
    });
    if changed && hooks.is_empty() {
        root.retain(|key, _| key != "hooks");
    }
    changed
}

/// Writes `settings` through a file beside `path`, renamed over, so claude never reads half of
/// it.
fn write(path: &Path, settings: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(settings).expect("JSON serializes");
    text.push('\n');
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
