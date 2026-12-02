//! What a Claude Code hook's payload says claude asked (task 344): `iter internal agent awaiting`
//! records it in the task's `awaiting` marker. The hooks themselves are installed by
//! [`iter_core::workspace::claude_hooks`]. A hook run by a headless claude (`claude -p` or the
//! SDK in the same folder, task 342) leaves the marker alone: see [`headless`].

use iter_core::agent::taskdir::{Asked, AskedKind};
use serde_json::{Value, json};

// ---- which claude runs the hook (task 342) ----

/// The variable Claude Code sets in a hook's environment for how it was started.
pub const ENTRYPOINT: &str = "CLAUDE_CODE_ENTRYPOINT";

/// Whether a hook runs under a headless claude, from its [`ENTRYPOINT`] value: `sdk-cli`
/// (`claude -p`), `sdk-ts`, `sdk-py`. Nobody watches one: a `claude -p` in the task's folder
/// reads the same settings, and must not mark the task. An interactive claude sets `cli`;
/// unset (an older claude, a hand-run command) acts as interactive.
pub fn headless(entrypoint: Option<&str>) -> bool {
    entrypoint.is_some_and(|e| e.starts_with("sdk-"))
}

// ---- the transcript a hook's claude writes (task 425) ----

/// The payload's `transcript_path`: the transcript the hook's claude writes; none when the
/// payload names none (or is no JSON).
pub fn transcript_path(payload: &str) -> Option<std::path::PathBuf> {
    let payload: Value = serde_json::from_str(payload).ok()?;
    payload
        .get("transcript_path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from)
}

// ---- what a hook's payload says was asked (task 344, round 5, decisions 2 and 7) ----

/// What the `awaiting` marker should hold after a hook with `payload` (its JSON on standard
/// input), given what it holds `now`; none to leave it as it is.
/// - `Stop`: claude's last message, a question.
/// - `Notification`: a dialog, a notice, read off the pending tool call in the transcript (a
///   menu's questions and options, the command a permission is asked for), else its `message`.
///   It never replaces a recorded question: a minute after a stop comes "Claude is waiting for
///   your input". That idle one replaces a recorded notice only once the transcript has no
///   pending tool call: the dialog went (Esc on a menu, a denied permission; task 342), so the
///   notice is stale and gives way, like no marker at all, to a question with nothing
///   recorded. A call still pending means the dialog is still open (it idles too): the notice
///   stays.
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
        Some("Notification") if field("notification_type") == Some("idle_prompt") => match now {
            Some(asked) if asked.kind == AskedKind::Question => None,
            Some(_)
                if transcript(field("transcript_path"))
                    .and_then(|entries| pending_call(&entries))
                    .is_some() =>
            {
                None
            }
            _ => Some(Asked::new(AskedKind::Question, "")),
        },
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
