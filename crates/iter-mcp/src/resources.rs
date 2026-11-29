//! Resources: the scopes of the tasks, named by uri (`iter://all`, `iter://org/<name>`,
//! `iter://board/<name>`, `iter://project/<name>`, `iter://task/<id>`). Reading one gives its
//! tasks, as `task_list` does; subscribing to one pushes `notifications/resources/updated` when
//! something in it changes.

use crate::rpc::{Cx, INTERNAL_ERROR, RpcError, invalid};
use iter_core::agent::task as tasks;
use iter_core::models::{Board, Organization, Project};
use iter_core::observe::{self, Scope};
use serde_json::{Value, json};
use std::collections::HashSet;

const PREFIX: &str = "iter://";

/// The scope a uri names; none when it is not one of ours.
pub(crate) fn scope_of(uri: &str) -> Option<Scope> {
    let rest = uri.strip_prefix(PREFIX)?;
    if rest == "all" {
        return Some(Scope::All);
    }
    let (kind, name) = rest.split_once('/')?;
    let name = unescape(name)?;
    if name.is_empty() {
        return None;
    }
    match kind {
        "org" => Some(Scope::Org(name)),
        "board" => Some(Scope::Board(name)),
        "project" => Some(Scope::Project(name)),
        // an id, or a title as `iter task` reads it
        "task" => Some(Scope::Task(match name.parse::<i64>() {
            Ok(id) => format!("#{id}"),
            Err(_) => name,
        })),
        _ => None,
    }
}

/// The uri of a scope.
pub(crate) fn uri_of(scope: &Scope) -> String {
    let named = |kind: &str, name: &str| format!("{PREFIX}{kind}/{}", escape(name));
    match scope {
        Scope::All => format!("{PREFIX}all"),
        Scope::Org(name) => named("org", name),
        Scope::Board(name) => named("board", name),
        Scope::Project(name) => named("project", name),
        Scope::Task(text) => named("task", text.trim_start_matches('#')),
    }
}

/// Everything but letters, digits and `-_.~` as `%XX`, so a name with a space or a slash is one
/// segment of the uri.
fn escape(name: &str) -> String {
    let mut out = String::new();
    for byte in name.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn unescape(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let hex = text.get(at + 1..at + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 3;
            }
            byte => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn uri_param(params: &Value) -> Result<(String, Scope), RpcError> {
    let uri = params
        .get("uri")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("a `uri` is needed"))?;
    let scope = scope_of(uri).ok_or_else(|| invalid(format!("'{uri}' is not a scope of iter")))?;
    Ok((uri.to_string(), scope))
}

fn resource(scope: &Scope, name: String, description: &str) -> Value {
    json!({
        "uri": uri_of(scope),
        "name": name,
        "description": description,
        "mimeType": "application/json"
    })
}

pub(crate) fn list(cx: &Cx) -> Result<Value, RpcError> {
    let app = cx
        .ctx
        .app()
        .map_err(|e| RpcError(INTERNAL_ERROR, e.to_string()))?;
    let db = &app.db;
    let internal = |e: iter_core::error::IterError| RpcError(INTERNAL_ERROR, e.to_string());
    let mut found = vec![resource(
        &Scope::All,
        "everything".into(),
        "Every task of every project",
    )];
    for name in db.names::<Organization>().map_err(internal)? {
        found.push(resource(
            &Scope::Org(name.clone()),
            format!("organization {name}"),
            "The tasks of the projects of an organization",
        ));
    }
    for name in db.names::<Board>().map_err(internal)? {
        found.push(resource(
            &Scope::Board(name.clone()),
            format!("board {name}"),
            "The tasks of the projects on a board",
        ));
    }
    for name in db.names::<Project>().map_err(internal)? {
        found.push(resource(
            &Scope::Project(name.clone()),
            format!("project {name}"),
            "The tasks of a project",
        ));
    }
    Ok(json!({"resources": found}))
}

/// The tasks of the scope the uri names, as `task_list` gives them.
pub(crate) fn read(cx: &Cx, params: &Value) -> Result<Value, RpcError> {
    let (uri, scope) = uri_param(params)?;
    let app = cx
        .ctx
        .app()
        .map_err(|e| RpcError(INTERNAL_ERROR, e.to_string()))?;
    let mux = cx.ctx.mux();
    // a scope that names nothing is the caller's mistake
    let held: HashSet<i64> = observe::snapshot(&app.db, &*mux, &scope)
        .map_err(|e| invalid(e.to_string()))?
        .into_keys()
        .collect();
    let rows: Vec<_> = tasks::list(&app.db, &*mux, None, &[])
        .map_err(|e| RpcError(INTERNAL_ERROR, e.to_string()))?
        .into_iter()
        .filter(|row| held.contains(&row.id))
        .collect();
    let text = serde_json::to_string(&rows).map_err(|e| RpcError(INTERNAL_ERROR, e.to_string()))?;
    Ok(json!({"contents": [{"uri": uri, "mimeType": "application/json", "text": text}]}))
}

pub(crate) fn subscribe(cx: &Cx, params: &Value) -> Result<Value, RpcError> {
    let (uri, scope) = uri_param(params)?;
    cx.observer.subscribe(scope, &uri).map_err(invalid)?;
    Ok(json!({}))
}

pub(crate) fn unsubscribe(cx: &Cx, params: &Value) -> Result<Value, RpcError> {
    let (_, scope) = uri_param(params)?;
    cx.observer.unsubscribe(&scope);
    Ok(json!({}))
}
