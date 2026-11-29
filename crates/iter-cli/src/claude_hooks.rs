//! The Claude Code hooks `iter session new` merges into `<cwd>/.claude/settings.local.json`, so
//! the claude in a task's session tells iter when it waits for the user and when it works again
//! (task 340): `Stop` and `Notification` run `iter internal agent <task> awaiting`,
//! `UserPromptSubmit` and `PreToolUse` run `... working`. The file is only ever merged into:
//! the user's keys and hooks stay, a second run adds nothing, and a file that will not parse is
//! left alone.

use iter_core::agent::taskdir::{Asked, AskedKind};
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

// ---- what a hook's payload says was asked (task 344, round 5, decisions 2 and 7) ----

/// What the `awaiting` marker should hold after a hook with `payload` (its JSON on standard
/// input), given what it holds `now`; none to leave it as it is.
/// - `Stop`: claude's last message, a question.
/// - `Notification`: a dialog, a notice, read off the pending tool call in the transcript (a
///   menu's questions and options, the command a permission is asked for), else its `message`.
///   It never replaces a recorded question: a minute after a stop comes "Claude is waiting for
///   your input". That idle one is no dialog: alone it is a question with nothing recorded.
/// - anything else (no payload, garbage, another event): waiting, nothing recorded, and what
///   is already recorded stays.
pub fn asked(payload: &str, now: Option<&Asked>) -> Option<Asked> {
    let payload: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
    let field = |name: &str| payload.get(name).and_then(Value::as_str);
    let nothing = || match now {
        Some(_) => None,
        None => Some(Asked::new(AskedKind::Question, "")),
    };
    match field("hook_event_name") {
        Some("Stop") => {
            let text = match field("last_assistant_message") {
                Some(text) => text.to_string(),
                None => transcript(field("transcript_path"))
                    .and_then(|entries| last_reply(&entries))
                    .unwrap_or_default(),
            };
            Some(Asked::new(AskedKind::Question, text.trim()))
        }
        Some("Notification") if field("notification_type") == Some("idle_prompt") => nothing(),
        Some("Notification") => {
            if now.is_some_and(|a| a.kind == AskedKind::Question) {
                return None;
            }
            let text = transcript(field("transcript_path"))
                .and_then(|entries| pending_call(&entries))
                .map(|call| describe_call(&call))
                .unwrap_or_else(|| field("message").unwrap_or_default().to_string());
            Some(Asked::new(AskedKind::Notice, text.trim()))
        }
        _ => nothing(),
    }
}

/// How much of a transcript's end is read: enough for the last turn, bounded for a long session.
const TRANSCRIPT_TAIL: u64 = 8 * 1024 * 1024;

/// The entries (JSONL) of the transcript at `path`, its last [`TRANSCRIPT_TAIL`] bytes; lines
/// that do not parse are skipped.
fn transcript(path: Option<&str>) -> Option<Vec<Value>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path?).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TRANSCRIPT_TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // a tail starts in the middle of a line: that line is dropped
    let text = match start {
        0 => &text[..],
        _ => text.split_once('\n').map_or("", |(_, rest)| rest),
    };
    Some(
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect(),
    )
}

/// The content blocks of an entry of type `kind` (`user`, `assistant`); a plain string is one
/// text block.
fn blocks(entry: &Value, kind: &str) -> Option<Vec<Value>> {
    if entry["type"] != kind {
        return None;
    }
    match &entry["message"]["content"] {
        Value::String(text) => Some(vec![json!({"type": "text", "text": text})]),
        Value::Array(blocks) => Some(blocks.clone()),
        _ => None,
    }
}

/// Whether a `user` entry is the user's prompt (not only the results of tool calls).
fn is_prompt(blocks: &[Value]) -> bool {
    !blocks.iter().any(|b| b["type"] == "tool_result")
}

/// The text of the last assistant entry that comes after the user's last prompt; none when the
/// turn has no text yet. In an interactive claude the transcript does not yet hold the reply
/// when `Stop` runs (trial s37): its last assistant text would be the previous turn's question.
fn last_reply(entries: &[Value]) -> Option<String> {
    let mut reply = None;
    for entry in entries {
        if blocks(entry, "user").is_some_and(|b| is_prompt(&b)) {
            reply = None;
        }
        if let Some(blocks) = blocks(entry, "assistant") {
            let texts: Vec<&str> = blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect();
            if !texts.is_empty() {
                reply = Some(texts.join("\n"));
            }
        }
    }
    reply.filter(|text| !text.trim().is_empty())
}

/// The last tool call of the current turn that has no result yet: what an open dialog is about.
fn pending_call(entries: &[Value]) -> Option<Value> {
    let mut pending: Vec<Value> = Vec::new();
    for entry in entries {
        if let Some(blocks) = blocks(entry, "user") {
            if is_prompt(&blocks) {
                pending.clear();
            }
            for result in blocks.iter().filter(|b| b["type"] == "tool_result") {
                pending.retain(|call| call["id"] != result["tool_use_id"]);
            }
        }
        if let Some(blocks) = blocks(entry, "assistant") {
            pending.extend(blocks.into_iter().filter(|b| b["type"] == "tool_use"));
        }
    }
    pending.pop()
}

/// The longest a menu option's description is kept: it is read aloud.
const DESCRIPTION_MAX: usize = 120;

/// `text` cut to `max` characters, with `...` when cut.
fn short(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}...", text[..at].trim_end()),
        None => text.to_string(),
    }
}

/// A pending call in words: a menu's questions, each followed by its options; for any other
/// tool, the permission asked and what it would do.
fn describe_call(call: &Value) -> String {
    let name = call["name"].as_str().unwrap_or("a tool");
    let input = &call["input"];
    if name == "AskUserQuestion" {
        let mut out = vec!["A menu is open in the session:".to_string()];
        for question in input["questions"].as_array().into_iter().flatten() {
            let several = match question["multiSelect"].as_bool() {
                Some(true) => " (several can be chosen)",
                _ => "",
            };
            out.push(String::new());
            out.push(format!(
                "{}{several}",
                question["question"].as_str().unwrap_or_default()
            ));
            for option in question["options"].as_array().into_iter().flatten() {
                let label = option["label"].as_str().unwrap_or_default();
                match option["description"].as_str().map(str::trim) {
                    Some(d) if !d.is_empty() => {
                        out.push(format!("- {label}: {}", short(d, DESCRIPTION_MAX)))
                    }
                    _ => out.push(format!("- {label}")),
                }
            }
        }
        return out.join("\n");
    }
    let what = [
        "command",
        "file_path",
        "notebook_path",
        "url",
        "path",
        "pattern",
    ]
    .iter()
    .find_map(|key| input[*key].as_str())
    .map(str::to_string)
    .unwrap_or_else(|| short(&input.to_string(), 500));
    let mut out = format!("Claude asks permission to use {name}:\n{what}");
    if let Some(description) = input["description"].as_str().filter(|d| !d.is_empty()) {
        out.push_str(&format!("\n({})", short(description, DESCRIPTION_MAX)));
    }
    out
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
