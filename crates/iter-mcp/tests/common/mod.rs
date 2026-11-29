//! What the MCP tests share: a scratch world, the context a server is started with, and a client
//! that talks to `serve` through channels, a request at a time or several at once.
//!
//! API these tests expect of `iter_mcp`:
//!
//! - `Ctx::new(open, mux) -> Ctx`: `open` is `Fn() -> iter_core::error::Result<App> + Send + Sync
//!   + 'static`, called once per tool call (R7); `mux` is `Fn() -> Box<dyn Multiplexer> + Send +
//!   Sync + 'static`, called where a call needs tmux (the fake runner is not `Sync`, so a call
//!   makes its own);
//! - `serve(input, output, ctx) -> Result<()>` for `input: impl BufRead + Send + 'static` and
//!   `output: impl Write + Send + 'static`: reads one JSON-RPC message per line until the end of
//!   the input, answers each request on a thread of its own (one writer behind a mutex), waits
//!   for the requests still working, and returns.
//!
//! Nothing here touches the real tmux (a fake runner), the real config folder or the real
//! `iter.db`, or the real bus (the bus folder is the one beside the scratch `iter.db`).
#![allow(dead_code)]

use iter_core::app::App;
use iter_core::db::Db;
use iter_core::fixtures;
use iter_core::models::{Project, Task};
use iter_core::process::fake::FakeRunner;
use iter_core::tmux::{Multiplexer, TmuxClient};
use iter_mcp::{Ctx, serve};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// A scratch folder with the database `iter.db` in it, the project `app` (notes in `notes/`, with
/// the shipped instructions installed) and its queued task `Fix it`.
pub struct Scratch {
    pub root: PathBuf,
    pub db_file: PathBuf,
    pub notes: PathBuf,
    pub project_id: i64,
    pub task_id: i64,
    opened: Arc<AtomicUsize>,
}

impl Scratch {
    pub fn new(tag: &str) -> Scratch {
        iter_core::config::load_defaults();
        let root = fixtures::scratch(&format!("mcp-{tag}"));
        std::fs::create_dir_all(&root).expect("a scratch folder");
        let notes = root.join("notes");
        fixtures::install_instructions(&notes);
        let db_file = root.join("iter.db");
        let db = Db::open(&db_file).expect("the scratch database opens");
        let project_id = db
            .insert(&Project {
                tmux: false,
                auto_branch: false,
                notes_path: notes.display().to_string(),
                ..fixtures::project("app")
            })
            .expect("project inserts");
        let task_id = db
            .insert(&Task {
                description: "Retries hammer the api.".into(),
                ..fixtures::task(project_id, "Fix it")
            })
            .expect("task inserts");
        Scratch {
            root,
            db_file,
            notes,
            project_id,
            task_id,
            opened: Arc::default(),
        }
    }

    /// Another project `name` (notes of its own) with one queued task `first`: its id.
    pub fn another_project(&self, name: &str) -> i64 {
        let notes = self.root.join(format!("notes-{name}"));
        fixtures::install_instructions(&notes);
        let db = self.db();
        let project_id = db
            .insert(&Project {
                tmux: false,
                auto_branch: false,
                notes_path: notes.display().to_string(),
                ..fixtures::project(name)
            })
            .expect("project inserts");
        fixtures::add_task(&db, project_id, "first")
    }

    /// A connection of the test's own, as another process (the CLI, the web) would have.
    pub fn db(&self) -> Db {
        Db::open(&self.db_file).expect("the scratch database opens")
    }

    pub fn project(&self) -> Project {
        self.db().get(self.project_id).unwrap().unwrap()
    }

    pub fn task(&self, id: i64) -> Task {
        self.db().get(id).unwrap().unwrap()
    }

    /// The task's folder, as the core finds it.
    pub fn dir(&self, id: i64) -> iter_core::agent::taskdir::TaskDir {
        let db = self.db();
        let (project, task) = db.task_with_project(id).unwrap().unwrap();
        iter_core::agent::taskdir::of(&db, &project, &task).expect("the task's folder")
    }

    /// Writes the task's stored status from outside the server, as another process would.
    pub fn set_status(&self, id: i64, status: iter_core::models::TaskStatus) {
        let db = self.db();
        let mut task: Task = db.get(id).unwrap().unwrap();
        task.status = status;
        db.update(id, &task).expect("the task updates");
    }

    /// How many times a server of this scratch world has opened an `App`.
    pub fn opens(&self) -> usize {
        self.opened.load(Ordering::SeqCst)
    }

    pub fn ctx(&self) -> Ctx {
        let path = self.db_file.clone();
        let opened = self.opened.clone();
        Ctx::new(
            move || {
                opened.fetch_add(1, Ordering::SeqCst);
                Ok(App::with_db(Db::open(&path)?))
            },
            || {
                // a fake runner of the call's own: no tmux session exists, none is reached
                let runner: &'static FakeRunner = Box::leak(Box::default());
                Box::new(TmuxClient::new(runner, false)) as Box<dyn Multiplexer>
            },
        )
    }
}

// ---- what is written and read ----

/// A reader over lines sent through a channel: blocks until one comes, ends when the sender goes.
struct Lines {
    rx: Receiver<String>,
    buf: Vec<u8>,
    pos: usize,
}

impl Read for Lines {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = {
            let have = self.fill_buf()?;
            let n = have.len().min(out.len());
            out[..n].copy_from_slice(&have[..n]);
            n
        };
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for Lines {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.pos >= self.buf.len() {
            self.buf = match self.rx.recv() {
                Ok(line) => format!("{line}\n").into_bytes(),
                Err(_) => Vec::new(),
            };
            self.pos = 0;
        }
        Ok(&self.buf[self.pos..])
    }

    fn consume(&mut self, n: usize) {
        self.pos += n;
    }
}

/// A writer that sends each whole line it is given through a channel.
struct Sink {
    tx: Sender<String>,
    pending: Vec<u8>,
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.pending.extend_from_slice(bytes);
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let text = String::from_utf8_lossy(&line[..line.len() - 1]).into_owned();
            let _ = self.tx.send(text);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// How long a test waits for a line it expects. A pass never waits this long.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// A server running on a thread, and the client side of its two streams.
pub struct Server {
    to_server: Option<Sender<String>>,
    from_server: Receiver<String>,
    handle: Option<JoinHandle<()>>,
    next_id: i64,
    /// Responses read while waiting for another one, by id.
    responses: Vec<Value>,
    /// Messages with no id (notifications) read so far.
    pub notifications: Vec<Value>,
    /// Every line the server wrote, as written.
    pub lines: Vec<String>,
}

impl Server {
    pub fn start(ctx: Ctx) -> Server {
        let (to_server, input) = mpsc::channel();
        let (output, from_server) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            serve(
                Lines {
                    rx: input,
                    buf: Vec::new(),
                    pos: 0,
                },
                Sink {
                    tx: output,
                    pending: Vec::new(),
                },
                ctx,
            )
            .expect("serve ends cleanly at the end of its input");
        });
        Server {
            to_server: Some(to_server),
            from_server,
            handle: Some(handle),
            next_id: 0,
            responses: Vec::new(),
            notifications: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// A started server that has been through the handshake.
    pub fn ready(ctx: Ctx) -> Server {
        let mut server = Server::start(ctx);
        server.initialize();
        server
    }

    pub fn send_raw(&self, line: &str) {
        self.to_server
            .as_ref()
            .expect("the input is open")
            .send(line.to_string())
            .expect("the server reads");
    }

    pub fn send(&self, message: Value) {
        self.send_raw(&message.to_string());
    }

    /// Sends a request and returns its id, without waiting.
    pub fn post(&mut self, method: &str, params: Value) -> i64 {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// The next message the server writes, waiting at most `wait`.
    pub fn next_message(&mut self, wait: Duration) -> Option<Value> {
        let line = self.from_server.recv_timeout(wait).ok()?;
        self.lines.push(line.clone());
        Some(serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: not JSON: {line:?}")))
    }

    /// The response to request `id`, whatever else is read on the way.
    pub fn response(&mut self, id: i64) -> Value {
        self.response_within(id, PATIENCE)
            .unwrap_or_else(|| panic!("no response to request {id} in {PATIENCE:?}"))
    }

    pub fn response_within(&mut self, id: i64, wait: Duration) -> Option<Value> {
        let end = std::time::Instant::now() + wait;
        loop {
            if let Some(at) = self.responses.iter().position(|r| r["id"] == json!(id)) {
                return Some(self.responses.remove(at));
            }
            let left = end.checked_duration_since(std::time::Instant::now())?;
            let message = self.next_message(left)?;
            match message.get("id") {
                Some(Value::Null) | None => self.notifications.push(message),
                Some(_) => self.responses.push(message),
            }
        }
    }

    /// A request and its response.
    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.post(method, params);
        self.response(id)
    }

    pub fn initialize(&mut self) -> Value {
        let answer = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "iter-test", "version": "0"}
            }),
        );
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        answer
    }

    /// `tools/call`, posted: the request id.
    pub fn post_call(&mut self, tool: &str, arguments: Value) -> i64 {
        self.post("tools/call", json!({"name": tool, "arguments": arguments}))
    }

    /// `tools/call`: the `result` object (`content`, `isError`), which a failing tool also gives.
    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let id = self.post_call(tool, arguments);
        let answer = self.response(id);
        assert!(
            answer.get("error").is_none(),
            "{tool} is a protocol error, not a tool result: {answer}"
        );
        answer["result"].clone()
    }

    /// A tool that must succeed: its text, read as JSON.
    pub fn data(&mut self, tool: &str, arguments: Value) -> Value {
        let result = self.call(tool, arguments);
        assert!(
            !is_error(&result),
            "{tool} failed: {}",
            text_of(&result)
        );
        data_of(&result)
    }

    /// A message that arrives within `wait`, or none.
    pub fn quiet_for(&mut self, wait: Duration) -> Option<Value> {
        self.next_message(wait)
    }

    /// Ends the input and waits for the server to return; the lines it wrote after what was read.
    pub fn finish(mut self) -> Vec<String> {
        drop(self.to_server.take());
        if let Some(handle) = self.handle.take() {
            handle.join().expect("serve did not panic");
        }
        while let Ok(line) = self.from_server.try_recv() {
            self.lines.push(line);
        }
        self.lines
    }
}

// ---- reading a tool result ----

pub fn is_error(result: &Value) -> bool {
    result["isError"] == json!(true)
}

/// The text of a tool result's first content block.
pub fn text_of(result: &Value) -> String {
    assert_eq!(result["content"][0]["type"], "text", "{result}");
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("no text in {result}"))
        .to_string()
}

/// The text of a successful tool result, read as JSON.
pub fn data_of(result: &Value) -> Value {
    let text = text_of(result);
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: not JSON: {text:?}"))
}

// ---- the same, over byte buffers ----

/// A writer a test can read afterwards.
#[derive(Clone, Default)]
pub struct Shared(pub Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `serve` over `input` (lines as given) in buffers: the lines written, once it has returned.
pub fn run_script(ctx: Ctx, input: &[String]) -> Vec<String> {
    let out = Shared::default();
    let text: String = input.iter().map(|l| format!("{l}\n")).collect();
    serve(std::io::Cursor::new(text.into_bytes()), out.clone(), ctx)
        .expect("serve ends cleanly at the end of its input");
    let bytes = out.0.lock().unwrap().clone();
    String::from_utf8(bytes)
        .expect("the output is text")
        .lines()
        .map(str::to_string)
        .collect()
}
