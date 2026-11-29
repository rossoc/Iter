//! JSON-RPC 2.0 over lines: framing, dispatch, the thread of each request, the one writer.

use crate::observe::Observer;
use crate::{resources, tools};
use iter_core::app::App;
use iter_core::tmux::Multiplexer;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::sync::{Arc, Condvar, Mutex};

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
pub(crate) const INVALID_PARAMS: i64 = -32602;
pub(crate) const INTERNAL_ERROR: i64 = -32603;

/// The protocol versions the server speaks, newest first; a client asking for another gets the
/// newest.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

type OpenFn = dyn Fn() -> iter_core::error::Result<App> + Send + Sync;
type MuxFn = dyn Fn() -> Box<dyn Multiplexer> + Send + Sync;

/// What a server needs from the outside: how to open an [`App`] (once per tool call) and how to
/// reach tmux (a call makes its own, where it needs one).
#[derive(Clone)]
pub struct Ctx {
    open: Arc<OpenFn>,
    mux: Arc<MuxFn>,
}

impl Ctx {
    pub fn new(
        open: impl Fn() -> iter_core::error::Result<App> + Send + Sync + 'static,
        mux: impl Fn() -> Box<dyn Multiplexer> + Send + Sync + 'static,
    ) -> Ctx {
        Ctx {
            open: Arc::new(open),
            mux: Arc::new(mux),
        }
    }

    /// A new app: its own database connection and its own `now`.
    pub(crate) fn app(&self) -> iter_core::error::Result<App> {
        (self.open)()
    }

    pub(crate) fn mux(&self) -> Box<dyn Multiplexer> {
        (self.mux)()
    }
}

/// The one writer: whole lines, one at a time.
#[derive(Clone)]
pub(crate) struct Out(Arc<Mutex<Box<dyn Write + Send>>>);

impl Out {
    fn new(writer: impl Write + Send + 'static) -> Out {
        Out(Arc::new(Mutex::new(Box::new(writer))))
    }

    pub(crate) fn send(&self, message: &Value) {
        let mut out = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(out, "{message}");
        let _ = out.flush();
    }

    pub(crate) fn notify(&self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }
}

/// A JSON-RPC error: its code and message.
pub(crate) struct RpcError(pub(crate) i64, pub(crate) String);

pub(crate) fn invalid(message: impl Into<String>) -> RpcError {
    RpcError(INVALID_PARAMS, message.into())
}

/// The order tool calls run in. A client that sends several calls without waiting for the
/// answers (a script, a relay) means them one after the other, so a call that follows the
/// creation of a task finds it: the tool calls take turns, in the order they were read. A `watch`
/// takes no turn (it waits for others), and neither does any other method: `ping` is answered at
/// once.
#[derive(Default)]
struct Turns {
    next: Mutex<u64>,
    changed: Condvar,
}

/// A turn that is given back, whatever happens while it is held.
struct Turn<'a>(&'a Turns);

impl Turns {
    fn wait(&self, ticket: u64) -> Turn<'_> {
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        while *next != ticket {
            next = self.changed.wait(next).unwrap_or_else(|e| e.into_inner());
        }
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self.0.next.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.0.changed.notify_all();
    }
}

/// Whether a line is a tool call that takes a turn: a request to `tools/call` of any tool but
/// `watch`.
fn takes_turn(line: &str) -> bool {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return false;
    };
    message.get("id").is_some()
        && message.get("method").and_then(Value::as_str) == Some("tools/call")
        && message.pointer("/params/name").and_then(Value::as_str) != Some("watch")
}

/// What a request handler works with.
pub(crate) struct Cx {
    pub(crate) ctx: Ctx,
    pub(crate) observer: Observer,
}

/// Reads requests (one per line) until the end of `input`, answers each on a thread of its own,
/// and returns once the requests still working have finished.
pub fn serve(
    input: impl BufRead + Send + 'static,
    output: impl Write + Send + 'static,
    ctx: Ctx,
) -> std::io::Result<()> {
    let out = Out::new(output);
    let cx = Arc::new(Cx {
        observer: Observer::new(ctx.clone(), out.clone()),
        ctx,
    });
    let turns = Arc::new(Turns::default());
    let mut issued = 0u64;
    let mut working = Vec::new();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let ticket = takes_turn(&line).then(|| {
            issued += 1;
            issued - 1
        });
        let (cx, out, turns) = (cx.clone(), out.clone(), turns.clone());
        working.push(std::thread::spawn(move || {
            let _turn = ticket.map(|ticket| turns.wait(ticket));
            handle(&cx, &out, &line)
        }));
        working.retain(|t: &std::thread::JoinHandle<()>| !t.is_finished());
    }
    // the client is gone: a watch that waits has nobody to answer
    cx.observer.stop();
    for thread in working {
        let _ = thread.join();
    }
    Ok(())
}

fn error_message(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// One line: answered with a result or an error when it is a request, and with nothing when it is
/// a notification (a message with no `id`, whatever its method).
fn handle(cx: &Cx, out: &Out, line: &str) {
    let message: Value = match serde_json::from_str(line) {
        Ok(message) => message,
        Err(e) => {
            out.send(&error_message(
                Value::Null,
                PARSE_ERROR,
                &format!("parse error: {e}"),
            ));
            return;
        }
    };
    let Some(object) = message.as_object() else {
        out.send(&error_message(
            Value::Null,
            INVALID_REQUEST,
            "a request is a JSON object",
        ));
        return;
    };
    let id = object.get("id").cloned();
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        // an answer to a request of ours (there are none), or no method at all
        if let Some(id) =
            id.filter(|_| !object.contains_key("result") && !object.contains_key("error"))
        {
            out.send(&error_message(
                id,
                INVALID_REQUEST,
                "a request names its method",
            ));
        }
        return;
    };
    let Some(id) = id else {
        // `notifications/initialized`, `notifications/cancelled`...: nothing to answer
        return;
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    let reply = match dispatch(cx, method, &params) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(RpcError(code, message)) => error_message(id, code, &message),
    };
    out.send(&reply);
}

fn dispatch(cx: &Cx, method: &str, params: &Value) -> Result<Value, RpcError> {
    match method {
        "initialize" => Ok(initialize(params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::list()),
        "tools/call" => tools::call(cx, params),
        "resources/list" => resources::list(cx),
        "resources/read" => resources::read(cx, params),
        "resources/subscribe" => resources::subscribe(cx, params),
        "resources/unsubscribe" => resources::unsubscribe(cx, params),
        _ => Err(RpcError(METHOD_NOT_FOUND, format!("no method '{method}'"))),
    }
}

fn initialize(params: &Value) -> Value {
    let version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .filter(|v| VERSIONS.contains(v))
        .unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {
            "tools": {"listChanged": false},
            "resources": {"subscribe": true, "listChanged": false}
        },
        "serverInfo": {"name": "iter", "version": env!("CARGO_PKG_VERSION")},
        "instructions": "iter: projects, tasks and the agents that work on them. Read with project_list, task_list, task_info, run_log, wiki_find and wiki_show; write with task_create, task_edit, task_tag, plan_write and the run_* tools; task_done marks a task done. Every task is named (`#12`, `12` or `project/title`): nothing is guessed. watch (or resources/subscribe) tells what changed in a scope: iter://all, iter://org/<name>, iter://board/<name>, iter://project/<name> or iter://task/<id>."
    })
}
