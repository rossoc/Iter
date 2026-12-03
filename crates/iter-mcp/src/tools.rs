//! The tools: a table of name, description, arguments and handler. Each handler calls the core
//! function the CLI command of the same name calls, on an `App` of its own (one per call), and
//! never falls back to "the current" task or project: what a call works on is in its arguments.

use crate::observe::change_json;
use crate::resources::scope_of;
use crate::rpc::{Cx, RpcError, invalid};
use iter_core::agent::ingest_job::Auto;
use iter_core::agent::instruction::{self, Source};
use iter_core::agent::plan;
use iter_core::agent::run::Harness;
use iter_core::agent::solve::{self, Launch, Spec};
use iter_core::agent::state::task_state;
use iter_core::agent::task as tasks;
use iter_core::agent::taskdir::{self, TaskDir};
use iter_core::app::App;
use iter_core::error::IterError;
use iter_core::locate;
use iter_core::models::{Board, Project, Task, TaskState};
use iter_core::wiki::retrieve::{self, Depth};
use iter_core::wiki::scope as wiki_scope;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::Duration;

/// What a tool answers.
enum Reply {
    /// Data: its JSON is the text of the result.
    Json(Value),
    /// A text, as it is (a log, an instruction).
    Text(String),
}

/// A tool that failed: the message goes back as a result with `isError`, not as a protocol error.
struct Failed(String);

impl<E: std::fmt::Display> From<E> for Failed {
    fn from(e: E) -> Failed {
        Failed(e.to_string())
    }
}

type Done = Result<Reply, Failed>;

fn json_of(value: impl serde::Serialize) -> Done {
    Ok(Reply::Json(serde_json::to_value(value)?))
}

/// An argument of a tool: its name, its kind in the schema (`a|b` for either) and what it is.
struct Arg(&'static str, &'static str, &'static str);

struct Tool {
    name: &'static str,
    description: &'static str,
    /// The required arguments first.
    args: &'static [Arg],
    required: &'static [&'static str],
    run: fn(&Cx, &Value) -> Done,
}

const TASK: Arg = Arg("task", "string", "The task: `#12`, `12` or `project/title`");
const RUN: Arg = Arg("run", "integer", "The run's number");
// The fields task_create and task_edit share ([`Fields`]): one wording for both.
const NAME: Arg = Arg("name", "string", "The task's name");
const DESCRIPTION: Arg = Arg("description", "string", "What the task is");
const STATUS: Arg = Arg(
    "status",
    "string",
    "queue (a new task's default), wip (started) or done",
);
const START_TIME: Arg = Arg(
    "start_time",
    "string",
    "When it starts, `yyyy-mm-dd hh:mm`; \"none\" for none",
);
const DURATION: Arg = Arg(
    "duration",
    "string",
    "How long it takes, `hh:mm`; \"none\" for none",
);
const BRANCH_PREFIX: Arg = Arg(
    "branch_prefix",
    "string",
    "Put before the branch's name, e.g. `fix/`",
);
const DRY_RUN: Arg = Arg(
    "dry_run",
    "boolean",
    "Check and answer what would be saved, writing nothing",
);

const TOOLS: &[Tool] = &[
    Tool {
        name: "project_list",
        description: "The projects: name, description, base path, organization and board.",
        args: &[],
        required: &[],
        run: project_list,
    },
    Tool {
        name: "task_list",
        description: "The tasks, each with its state now (queue, wip, live, running, awaiting, done), like `iter task list --format json`.",
        args: &[
            Arg("project", "string", "Only the tasks of this project"),
            Arg("state", "string", "Only the tasks in this state"),
        ],
        required: &[],
        run: task_list,
    },
    Tool {
        name: "task_info",
        description: "A task: its name, description, state, tags, plan (text and progress) and runs.",
        args: &[TASK],
        required: &["task"],
        run: task_info,
    },
    Tool {
        name: "run_log",
        description: "The log of a run, as `iter task runs --log`.",
        args: &[TASK, RUN],
        required: &["task", "run"],
        run: run_log,
    },
    Tool {
        name: "wiki_find",
        description: "Pages of a project's wiki that match the words, best first, like `iter wiki find --format json`.",
        args: &[
            Arg("project", "string", "The project whose wiki is read"),
            Arg("query", "string", "What to look for"),
            Arg(
                "budget",
                "integer",
                "Stop after about this many tokens (800)",
            ),
        ],
        required: &["project", "query"],
        run: wiki_find,
    },
    Tool {
        name: "wiki_show",
        description: "One page of a project's wiki, like `iter wiki show --format json`.",
        args: &[
            Arg("project", "string", "The project whose wiki is read"),
            Arg("id", "string", "The page's id, as wiki_find gives it"),
            Arg("depth", "string", "description, summary (default) or full"),
        ],
        required: &["project", "id"],
        run: wiki_show,
    },
    Tool {
        name: "instruction_list",
        description: "The instructions an agent can be given, from a task's or a project's layers, like `iter instruction list`.",
        args: &[
            Arg("task", "string", "The task whose layers are looked in"),
            Arg(
                "project",
                "string",
                "The project whose layers are looked in",
            ),
        ],
        required: &[],
        run: instruction_list,
    },
    Tool {
        name: "instruction_show",
        description: "One instruction, as written, like `iter instruction show`.",
        args: &[
            Arg("name", "string", "The instruction's name"),
            Arg("task", "string", "The task whose layers are looked in"),
            Arg(
                "project",
                "string",
                "The project whose layers are looked in",
            ),
        ],
        required: &["name"],
        run: instruction_show,
    },
    Tool {
        name: "task_create",
        description: "Makes a task, like `iter task new --name`; tags that do not exist are made. A title the project already has is refused (naming that task) unless duplicate: true. Answers {id, task, name, project, status, tags, changed}.",
        args: &[
            Arg("project", "string", "The project"),
            NAME,
            DESCRIPTION,
            Arg(
                "tags",
                "array",
                "Tag names; `urgent` and `important` set its priority",
            ),
            STATUS,
            START_TIME,
            DURATION,
            BRANCH_PREFIX,
            Arg(
                "duplicate",
                "boolean",
                "Make it even if the project has a task of that title",
            ),
            DRY_RUN,
        ],
        required: &["project", "name"],
        run: task_create,
    },
    Tool {
        name: "task_edit",
        description: "Changes the fields of a task given, and only those, like `iter task edit --status wip`: starting a task is status wip, finishing it is task_done. Its tags change with task_tag. Answers {id, task, name, project, status, tags, changed}; changed empty is no change.",
        args: &[
            TASK,
            NAME,
            DESCRIPTION,
            STATUS,
            START_TIME,
            DURATION,
            BRANCH_PREFIX,
            Arg(
                "issue",
                "integer|string",
                "The GitHub issue it tracks; \"none\" for none",
            ),
            DRY_RUN,
        ],
        required: &["task"],
        run: task_edit,
    },
    Tool {
        name: "task_tag",
        description: "Adds and removes tags of a task, like `iter task edit --tag --untag`. Priority is two tags: `urgent` and `important` (both is do first, important alone is schedule, urgent alone is delegate).",
        args: &[
            TASK,
            Arg("add", "array", "Tag names to add (made when new)"),
            Arg("remove", "array", "Tag names to remove"),
        ],
        required: &["task"],
        run: task_tag,
    },
    Tool {
        name: "plan_write",
        description: "Replaces a task's plan, numbering its steps, like `iter task plan --stdin`. Empty is refused; a missing Goal or Checklist is saved and reported.",
        args: &[TASK, Arg("text", "string", "The plan, markdown")],
        required: &["task", "text"],
        run: plan_write,
    },
    Tool {
        name: "run_queue",
        description: "Writes down a run of an instruction on a task without starting it (queued), like `iter task solve` before it begins. Returns its number.",
        args: &[
            TASK,
            Arg(
                "instruction",
                "string",
                "The instruction (plan, develop, check...)",
            ),
            Arg("model", "string", "The model (haiku)"),
            Arg("effort", "string", "The effort (medium)"),
            Arg("agent", "string", "The harness (claude)"),
            Arg(
                "prompt",
                "string",
                "The prompt, in place of the instruction's",
            ),
        ],
        required: &["task", "instruction"],
        run: run_queue,
    },
    Tool {
        name: "run_start",
        description: "Begins a queued run: its agent works on the task in the background.",
        args: &[TASK, RUN],
        required: &["task", "run"],
        run: run_start,
    },
    Tool {
        name: "run_amend",
        description: "Changes a queued run; one that has begun cannot be edited.",
        args: &[
            TASK,
            RUN,
            Arg("instruction", "string", "The instruction"),
            Arg("model", "string", "The model"),
            Arg("effort", "string", "The effort"),
            Arg("prompt", "string", "The prompt"),
            Arg("agent", "string", "The harness (claude)"),
        ],
        required: &["task", "run", "instruction", "model", "effort", "prompt"],
        run: run_amend,
    },
    Tool {
        name: "run_cancel",
        description: "Stops a run: a queued one is dropped, a working one is told to stop.",
        args: &[TASK, RUN],
        required: &["task", "run"],
        run: run_cancel,
    },
    Tool {
        name: "task_done",
        description: "Marks a task done, like `iter task done`: with neither save nor pick its branch lands nothing, and without keep its worktree, branch and tmux session are torn down. A merge or pick that stops is left for the user and the task stays as it was. Refused while a run works, unless it only keeps. Answers {task, status, landed, notes_added, warning, ingest}.",
        args: &[
            TASK,
            Arg(
                "save",
                "boolean",
                "Merge the default branch into the worktree, then the task's branch into the default branch",
            ),
            Arg(
                "pick",
                "array",
                "Only these commits of the task's branch (shas), cherry-picked onto the default branch in the branch's order; not with save",
            ),
            Arg(
                "keep",
                "boolean",
                "Keep the worktree, branch and tmux session so the task can be worked on again",
            ),
        ],
        required: &["task"],
        run: task_done,
    },
    Tool {
        name: "watch",
        description: "What changed in a scope (task states, run statuses, plan progress) since the last watch of it, waiting up to timeout_s seconds when nothing has. The first watch of a scope takes its baseline. Changes come from iter's own writes.",
        args: &[
            Arg(
                "scope",
                "string",
                "iter://all, iter://org/<name>, iter://board/<name>, iter://project/<name> or iter://task/<id>",
            ),
            Arg("timeout_s", "number", "Seconds to wait (30)"),
        ],
        required: &["scope"],
        run: watch,
    },
];

/// `tools/list`.
pub(crate) fn list() -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            let properties: serde_json::Map<String, Value> = tool
                .args
                .iter()
                .map(|Arg(name, kind, doc)| {
                    // `integer|string`: either type
                    let types: Vec<&str> = kind.split('|').collect();
                    let kind_json = match types.as_slice() {
                        [one] => json!(one),
                        many => json!(many),
                    };
                    let mut property = json!({"type": kind_json, "description": doc});
                    if *kind == "array" {
                        property["items"] = json!({"type": "string"});
                    }
                    (name.to_string(), property)
                })
                .collect();
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": {
                    "type": "object",
                    "properties": properties,
                    "required": tool.required
                }
            })
        })
        .collect();
    json!({"tools": tools})
}

/// `tools/call`: a tool that fails is a result with `isError`; a call that names no tool, or has
/// no name, is a protocol error.
pub(crate) fn call(cx: &Cx, params: &Value) -> Result<Value, RpcError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("a tool call names its tool"))?;
    let tool = TOOLS
        .iter()
        .find(|t| t.name == name)
        .ok_or_else(|| invalid(format!("no tool '{name}'")))?;
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(a) if a.is_object() => a.clone(),
        Some(_) => return Err(invalid("the arguments of a tool call are an object")),
    };
    let (text, is_error) = match (tool.run)(cx, &arguments) {
        Ok(Reply::Json(value)) => (value.to_string(), false),
        Ok(Reply::Text(text)) => (text, false),
        Err(Failed(message)) => (message, true),
    };
    Ok(json!({"content": [{"type": "text", "text": text}], "isError": is_error}))
}

// ---- arguments ----

/// The arguments as a struct: a missing required one, or one of the wrong kind, is a failed call.
fn args<T: DeserializeOwned>(arguments: &Value) -> Result<T, Failed> {
    serde_json::from_value(arguments.clone()).map_err(|e| Failed(format!("bad arguments: {e}")))
}

#[derive(Deserialize)]
struct OnTask {
    task: String,
}

#[derive(Deserialize)]
struct OnRun {
    task: String,
    run: u32,
}

/// The task a reference names: an explicit one, never the current.
fn task_of(app: &App, reference: &str) -> Result<(Project, Task), Failed> {
    Ok(locate::task(&app.db, &reference.parse()?)?)
}

fn project_of(app: &App, name: &str) -> Result<Project, Failed> {
    Ok(app.db.resolve::<Project>(name)?)
}

// ---- reading ----

fn project_list(cx: &Cx, _: &Value) -> Done {
    let app = cx.ctx.app()?;
    let mut rows = Vec::new();
    for project in app.db.list::<Project>()? {
        let organization = app.db.org_of(&project)?.map(|o| o.name);
        let board = match project.board_id {
            Some(id) => app.db.get::<Board>(id)?.map(|b| b.name),
            None => None,
        };
        rows.push(json!({
            "id": project.id,
            "name": project.name,
            "description": project.description,
            "base_path": project.base_path,
            "github": project.github,
            "default_branch": project.default_branch,
            "organization": organization,
            "board": board,
        }));
    }
    Ok(Reply::Json(Value::Array(rows)))
}

#[derive(Deserialize)]
struct TaskList {
    project: Option<String>,
    state: Option<String>,
}

fn task_list(cx: &Cx, arguments: &Value) -> Done {
    let TaskList { project, state } = args(arguments)?;
    let states = match state {
        Some(s) => vec![TaskState::parse(&s).ok_or_else(|| IterError::InvalidStatus(s))?],
        None => Vec::new(),
    };
    let app = cx.ctx.app()?;
    json_of(tasks::list(
        &app.db,
        &*cx.ctx.mux(),
        project.as_deref(),
        &states,
    )?)
}

fn task_info(cx: &Cx, arguments: &Value) -> Done {
    let OnTask { task } = args(arguments)?;
    let app = cx.ctx.app()?;
    let (project, task) = task_of(&app, &task)?;
    let state = task_state(&app.db, &*cx.ctx.mux(), &task)?;
    let dir = taskdir::of(&app.db, &project, &task)?;
    let tags: Vec<String> = app
        .db
        .tags_for_task(task.id.unwrap_or_default())?
        .into_iter()
        .map(|t| t.name)
        .collect();
    let plan = dir.read_plan()?.map(|text| {
        let progress = plan::parse(&text).progress();
        json!({
            "text": text,
            "done": progress.done,
            "doing": progress.doing,
            "total": progress.total,
            "verify_done": progress.verify_done,
            "verify_total": progress.verify_total,
        })
    });
    let runs: Vec<Value> = dir
        .runs()
        .iter()
        .map(|r| {
            json!({
                "n": r.n,
                "status": r.shown_status(),
                "instruction": r.instruction,
                "model": r.model,
                "effort": r.effort,
                "agent": r.agent.key(),
                "started": r.started,
                "ended": r.ended,
                "subagent": r.subagent,
            })
        })
        .collect();
    Ok(Reply::Json(json!({
        "id": task.id,
        "task": task.label(&project).to_string(),
        "name": task.name,
        "description": task.description,
        "state": state.as_str(),
        "tags": tags,
        "plan": plan,
        "runs": runs,
    })))
}

fn run_log(cx: &Cx, arguments: &Value) -> Done {
    let OnRun { task, run } = args(arguments)?;
    let app = cx.ctx.app()?;
    let (project, task) = task_of(&app, &task)?;
    Ok(Reply::Text(
        taskdir::of(&app.db, &project, &task)?.read_log(run)?,
    ))
}

/// The graph of a project's wiki, its tasks holding the state they are in now.
fn wiki_of(cx: &Cx, app: &App, project: &str) -> Result<iter_core::wiki::graph::Wiki, Failed> {
    let mut spec = wiki_scope::Spec {
        project: Some(project.to_string()),
        ..wiki_scope::Spec::default()
    };
    let found = wiki_scope::tasks(&app.db, &spec)?;
    spec.states = iter_core::agent::state::task_states(&app.db, &*cx.ctx.mux(), &found)?;
    Ok(wiki_scope::wiki(&app.db, &spec)?)
}

#[derive(Deserialize)]
struct WikiFind {
    project: String,
    query: String,
    budget: Option<usize>,
}

fn wiki_find(cx: &Cx, arguments: &Value) -> Done {
    let WikiFind {
        project,
        query,
        budget,
    } = args(arguments)?;
    let app = cx.ctx.app()?;
    let wiki = wiki_of(cx, &app, &project)?;
    json_of(retrieve::find(&wiki, 0, &query, budget.unwrap_or(800)))
}

#[derive(Deserialize)]
struct WikiShow {
    project: String,
    id: String,
    depth: Option<String>,
}

fn wiki_show(cx: &Cx, arguments: &Value) -> Done {
    let WikiShow { project, id, depth } = args(arguments)?;
    let depth = match depth.as_deref() {
        None | Some("summary") => Depth::Summary,
        Some("description") => Depth::Description,
        Some("full") => Depth::Full,
        Some(other) => {
            return Err(Failed(format!(
                "depth is description, summary or full, not '{other}'"
            )));
        }
    };
    let app = cx.ctx.app()?;
    let wiki = wiki_of(cx, &app, &project)?;
    let page = wiki.resolve(0, &id).ok_or_else(|| IterError::NotFound {
        kind: "wiki page",
        name: id.clone(),
    })?;
    json_of(retrieve::show(&wiki, 0, page, depth)?)
}

#[derive(Deserialize)]
struct Layers {
    name: Option<String>,
    task: Option<String>,
    project: Option<String>,
}

/// The layers the instructions are looked in: those of the task named, else the project named.
/// Neither is an error: where the caller is does not say.
fn layers(app: &App, a: &Layers) -> Result<instruction::Layers, Failed> {
    match (&a.task, &a.project) {
        (Some(task), _) => {
            let (project, task) = task_of(app, task)?;
            Ok(instruction::layers_for(
                &app.db,
                Some((&project, &task)),
                None,
            )?)
        }
        (None, Some(project)) => {
            let project = project_of(app, project)?;
            Ok(instruction::layers_for(&app.db, None, Some(&project))?)
        }
        (None, None) => Err(Failed("name a task or a project".into())),
    }
}

fn origin(source: Source) -> &'static str {
    match source {
        Source::Task => "task",
        Source::Project => "project",
        Source::Organization => "org",
        Source::Global => "config",
    }
}

fn instruction_list(cx: &Cx, arguments: &Value) -> Done {
    let a: Layers = args(arguments)?;
    let app = cx.ctx.app()?;
    let found: Vec<Value> = instruction::list(&layers(&app, &a)?)
        .into_iter()
        .map(|i| {
            json!({
                "name": i.name,
                "source": origin(i.source),
                "description": i.front.description,
            })
        })
        .collect();
    Ok(Reply::Json(Value::Array(found)))
}

fn instruction_show(cx: &Cx, arguments: &Value) -> Done {
    let a: Layers = args(arguments)?;
    let name = a
        .name
        .clone()
        .ok_or_else(|| Failed("bad arguments: missing field `name`".into()))?;
    let app = cx.ctx.app()?;
    let found = instruction::find(&name, &layers(&app, &a)?)
        .ok_or_else(|| IterError::CommandFailed(format!("no instruction '{name}'")))?;
    Ok(Reply::Text(found.raw))
}

// ---- writing ----

/// A failed core call; a value that does not parse is named by its field (`duration: ...`).
fn failed(error: IterError) -> Failed {
    match &error {
        IterError::InvalidField { field, message } => Failed(format!("{field}: {message}")),
        IterError::DuplicateTitle { .. } => Failed(format!("{error} with duplicate: true")),
        _ => Failed(error.to_string()),
    }
}

/// The GitHub issue as given: a number, or a text (`none` clears it).
fn issue_text(issue: Option<Value>) -> Option<String> {
    match issue? {
        Value::String(text) => Some(text),
        Value::Null => Some("none".to_string()),
        other => Some(other.to_string()),
    }
}

/// The fields task_create and task_edit share, as both take them.
#[derive(Deserialize)]
struct Fields {
    name: Option<String>,
    description: Option<String>,
    status: Option<String>,
    start_time: Option<String>,
    duration: Option<String>,
    branch_prefix: Option<String>,
}

impl Fields {
    fn changes(self) -> tasks::TaskChanges {
        tasks::TaskChanges {
            name: self.name,
            description: self.description,
            status: self.status,
            start_time: self.start_time,
            duration: self.duration,
            branch_prefix: self.branch_prefix,
            ..tasks::TaskChanges::default()
        }
    }
}

#[derive(Deserialize)]
struct Create {
    project: String,
    #[serde(flatten)]
    fields: Fields,
    tags: Option<Vec<String>>,
    #[serde(default)]
    duplicate: bool,
    #[serde(default)]
    dry_run: bool,
}

fn task_create(cx: &Cx, arguments: &Value) -> Done {
    let a: Create = args(arguments)?;
    let app = cx.ctx.app()?;
    let project = project_of(&app, &a.project)?;
    let changes = tasks::TaskChanges {
        tags: a.tags.unwrap_or_default(),
        ..a.fields.changes()
    };
    json_of(tasks::create_with(&app, &project, &changes, a.duplicate, a.dry_run).map_err(failed)?)
}

#[derive(Deserialize)]
struct Edit {
    task: String,
    #[serde(flatten)]
    fields: Fields,
    issue: Option<Value>,
    #[serde(default)]
    dry_run: bool,
}

fn task_edit(cx: &Cx, arguments: &Value) -> Done {
    let a: Edit = args(arguments)?;
    let changes = tasks::TaskChanges {
        github_issue: issue_text(a.issue),
        ..a.fields.changes()
    };
    if changes.is_empty() {
        return Err(Failed("give a field to change".into()));
    }
    let app = cx.ctx.app()?;
    let (project, task) = task_of(&app, &a.task)?;
    json_of(tasks::edit(&app, &project, &task, &changes, a.dry_run).map_err(failed)?)
}

#[derive(Deserialize)]
struct Tag {
    task: String,
    add: Option<Vec<String>>,
    remove: Option<Vec<String>>,
}

fn task_tag(cx: &Cx, arguments: &Value) -> Done {
    let Tag { task, add, remove } = args(arguments)?;
    let app = cx.ctx.app()?;
    let (project, task) = task_of(&app, &task)?;
    tasks::retag(
        &app.db,
        &task,
        add.as_deref().unwrap_or(&[]),
        remove.as_deref().unwrap_or(&[]),
    )?;
    let tags: Vec<String> = app
        .db
        .tags_for_task(task.id.unwrap_or_default())?
        .into_iter()
        .map(|t| t.name)
        .collect();
    Ok(Reply::Json(
        json!({"task": task.label(&project).to_string(), "tags": tags}),
    ))
}

#[derive(Deserialize)]
struct Write {
    task: String,
    text: String,
}

fn plan_write(cx: &Cx, arguments: &Value) -> Done {
    let Write { task, text } = args(arguments)?;
    let app = cx.ctx.app()?;
    let (project, task) = task_of(&app, &task)?;
    let dir: TaskDir = taskdir::of(&app.db, &project, &task)?;
    let saved = taskdir::save_plan(&dir, &text)?;
    Ok(Reply::Json(
        json!({"steps": saved.steps, "problems": saved.problems}),
    ))
}

/// The name a core run call takes for a task: its id, which is always unambiguous.
fn name_of(task: &Task) -> String {
    format!("#{}", task.id.unwrap_or_default())
}

fn harness(key: Option<&str>) -> Result<Harness, Failed> {
    match key {
        None => Ok(Harness::default()),
        Some(key) => {
            Harness::parse(key).ok_or_else(|| Failed(format!("no agent '{key}' (claude)")))
        }
    }
}

#[derive(Deserialize)]
struct Queue {
    task: String,
    instruction: String,
    model: Option<String>,
    effort: Option<String>,
    agent: Option<String>,
    prompt: Option<String>,
}

fn run_queue(cx: &Cx, arguments: &Value) -> Done {
    let a: Queue = args(arguments)?;
    let app = cx.ctx.app()?;
    let (_, task) = task_of(&app, &a.task)?;
    // what `iter task solve --yes` starts with
    let spec = Spec {
        agent: harness(a.agent.as_deref())?,
        model: a.model.unwrap_or_else(|| "haiku".into()),
        effort: a.effort.unwrap_or_else(|| "medium".into()),
    };
    let n = solve::create(
        &app,
        &name_of(&task),
        &a.instruction,
        &spec,
        &task.description,
        a.prompt.as_deref(),
    )?;
    Ok(Reply::Json(json!({"run": n})))
}

fn run_start(cx: &Cx, arguments: &Value) -> Done {
    let OnRun { task, run } = args(arguments)?;
    let app = cx.ctx.app()?;
    let (_, task) = task_of(&app, &task)?;
    solve::begin(&app, &name_of(&task), run, &Launch::detached())?;
    Ok(Reply::Json(json!({"run": run, "status": "running"})))
}

#[derive(Deserialize)]
struct Amend {
    task: String,
    run: u32,
    instruction: String,
    model: String,
    effort: String,
    prompt: String,
    agent: Option<String>,
}

fn run_amend(cx: &Cx, arguments: &Value) -> Done {
    let a: Amend = args(arguments)?;
    let app = cx.ctx.app()?;
    let (_, task) = task_of(&app, &a.task)?;
    let spec = Spec {
        agent: harness(a.agent.as_deref())?,
        model: a.model,
        effort: a.effort,
    };
    solve::amend(
        &app,
        &name_of(&task),
        a.run,
        &a.instruction,
        &spec,
        &a.prompt,
    )?;
    Ok(Reply::Json(json!({"run": a.run})))
}

fn run_cancel(cx: &Cx, arguments: &Value) -> Done {
    let OnRun { task, run } = args(arguments)?;
    let app = cx.ctx.app()?;
    let (_, task) = task_of(&app, &task)?;
    solve::cancel(&app, &name_of(&task), run)?;
    Ok(Reply::Json(json!({"run": run, "status": "cancelled"})))
}

#[derive(Deserialize)]
struct Finish {
    task: String,
    #[serde(default)]
    save: bool,
    #[serde(default)]
    pick: Vec<String>,
    #[serde(default)]
    keep: bool,
}

fn task_done(cx: &Cx, arguments: &Value) -> Done {
    let a: Finish = args(arguments)?;
    let finish = tasks::Finish::new(a.save, a.pick, a.keep)?;
    let app = cx.ctx.app()?;
    let (project, task) = task_of(&app, &a.task)?;
    let done = tasks::done(&app, &*cx.ctx.mux(), &project, &task, &finish)?;
    let (notes, warning) = match &done.bridged {
        Ok(n) => (*n, None),
        Err(e) => (
            0,
            Some(format!(
                "the task's notes were not added to today's note: {e}"
            )),
        ),
    };
    let ingest = match &done.ingest {
        Auto::Started => "started".to_string(),
        Auto::Idle => "idle".to_string(),
        Auto::Failed(e) => format!("could not start: {e}"),
    };
    Ok(Reply::Json(json!({
        "task": done.label,
        "status": "done",
        "landed": done.landed,
        "notes_added": notes,
        "warning": warning,
        "ingest": ingest,
    })))
}

// ---- observing ----

#[derive(Deserialize)]
struct Watch {
    scope: String,
    timeout_s: Option<f64>,
}

/// The longest a `watch` waits, whatever it asks for.
const LONGEST_WATCH: f64 = 3600.0;

fn watch(cx: &Cx, arguments: &Value) -> Done {
    let Watch { scope, timeout_s } = args(arguments)?;
    let scope =
        scope_of(&scope).ok_or_else(|| Failed(format!("'{scope}' is not a scope of iter")))?;
    let wait = Duration::from_secs_f64(timeout_s.unwrap_or(30.0).clamp(0.0, LONGEST_WATCH));
    let changes = cx.observer.watch(scope, wait).map_err(Failed)?;
    Ok(Reply::Json(json!({
        "changes": changes.iter().map(change_json).collect::<Vec<_>>()
    })))
}
