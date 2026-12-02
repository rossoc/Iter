//! R2, R3, R4, R7 of task 346: the tools, each over a scratch database and a fake tmux runner.
//! A tool result is `{content: [{type: "text", text}], isError}`: the text of a success is JSON,
//! the text of a failure is the error's message and `isError` is true (a failing tool is not a
//! protocol error). Fails today: the crate has no `serve`, no tools.
//!
//! The shapes these tests read:
//!
//! - `project_list` -> `[{name, ..}]`; `task_list {project?, state?}` -> `[{task, id, project,
//!   title, status}]` (what `iter task list --format json` prints);
//! - `task_create {project, name, description?, tags?, status?}` -> `{id, task}` (`task` is the
//!   label `app/Name #id`);
//! - `task_info {task}` -> `{id, task, name, description, state, tags, plan, runs}`; `plan` is
//!   `{text, done, doing, total}` or null, a run is `{n, status, instruction, model, effort,
//!   agent}`;
//! - `task_tag {task, add?, remove?}`, `task_edit {task, name?, description?}`;
//! - `plan_write {task, text}` -> `{steps, problems}`;
//! - `run_queue {task, instruction, model?, effort?, agent?, prompt?}` -> `{run}`; `run_start
//!   {task, run}`; `run_amend {task, run, instruction, model, effort, prompt}`; `run_cancel
//!   {task, run}`; `run_log {task, run}` -> the log as text;
//! - `task_done {task, save?, pick?, keep?}` (`pick` an array of shas; save with pick is
//!   refused; none of them discards); `wiki_find {project, query}` / `wiki_show {project, id}` (the JSON `iter
//!   wiki find|show --format json` prints); `instruction_list {project?|task?}`,
//!   `instruction_show {name, project?|task?}`.
//!
//! `task` is what `iter task` takes: `#12`, `12` or `app/Fix it`. No tool takes the current task:
//! a missing project or task is an error.

mod common;

use common::{Scratch, Server, is_error, text_of};
use iter_core::agent::run::{Harness, RunRecord, Status};
use iter_core::models::{Task, TaskStatus};
use serde_json::{Value, json};

fn with_task(tag: &str) -> (Scratch, Server, String) {
    let world = Scratch::new(tag);
    let server = Server::ready(world.ctx());
    let task = format!("#{}", world.task_id);
    (world, server, task)
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .expect("an array")
        .iter()
        .map(|t| t["name"].as_str().expect("a name").to_string())
        .collect()
}

fn tags_of(info: &Value) -> Vec<String> {
    let mut tags: Vec<String> = info["tags"]
        .as_array()
        .expect("tags")
        .iter()
        .map(|t| t.as_str().expect("a tag").to_string())
        .collect();
    tags.sort();
    tags
}

#[test]
fn projects_are_listed_by_name() {
    let (_world, mut server, _) = with_task("project-list");
    let projects = server.data("project_list", json!({}));
    assert_eq!(names(&projects), ["app"]);
    server.finish();
}

#[test]
fn tasks_are_listed_with_their_computed_state_and_filtered() {
    let (world, mut server, _) = with_task("task-list");
    world.another_project("web");
    let all = server.data("task_list", json!({}));
    let rows = all.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{all}");
    let ours = rows
        .iter()
        .find(|r| r["title"] == "Fix it")
        .expect("our task");
    assert_eq!(ours["id"], world.task_id);
    assert_eq!(ours["project"], "app");
    assert_eq!(ours["status"], "queue");
    assert_eq!(ours["task"], format!("app/Fix it #{}", world.task_id));

    let web = server.data("task_list", json!({"project": "web"}));
    assert_eq!(web.as_array().unwrap().len(), 1, "{web}");
    assert_eq!(web[0]["project"], "web");

    // states are computed: a queued task a run works on is `running`, not `queue`
    let dir = world.dir(world.task_id);
    dir.write_run(&working_run(1)).unwrap();
    let running = server.data("task_list", json!({"state": "running"}));
    assert_eq!(running.as_array().unwrap().len(), 1, "{running}");
    assert_eq!(running[0]["id"], world.task_id);
    let queued = server.data("task_list", json!({"state": "queue"}));
    assert_eq!(queued.as_array().unwrap().len(), 1, "{queued}");
    assert_eq!(queued[0]["project"], "web");

    let bad = server.call("task_list", json!({"state": "sleeping"}));
    assert!(is_error(&bad), "an unknown state is refused: {bad}");
    server.finish();
}

/// A run record that works: this process is its pid, so it is alive.
fn working_run(n: u32) -> RunRecord {
    RunRecord {
        n,
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
        instruction: "develop".into(),
        wants_worktree: false,
        status: Status::Running,
        started: "2026-11-29 10:00:00".into(),
        ended: None,
        exit_code: None,
        branch: None,
        worktree: None,
        pid: Some(std::process::id()),
        subagent: false,
    }
}

/// R3: create, then tag, then edit, each read back through `task_info` and through the database.
#[test]
fn a_task_is_created_tagged_and_edited() {
    let (world, mut server, _) = with_task("create-tag-edit");
    let made = server.data(
        "task_create",
        json!({
            "project": "app",
            "name": "Write docs",
            "description": "Explain the tools.",
            "tags": ["docs", "mcp"]
        }),
    );
    let id = made["id"].as_i64().expect("the new task's id");
    assert_eq!(made["task"], format!("app/Write docs #{id}"));

    let info = server.data("task_info", json!({"task": "app/Write docs"}));
    assert_eq!(info["id"], id);
    assert_eq!(info["name"], "Write docs");
    assert_eq!(info["description"], "Explain the tools.");
    assert_eq!(info["state"], "queue");
    assert_eq!(tags_of(&info), ["docs", "mcp"]);
    assert_eq!(info["plan"], Value::Null, "no plan yet");
    assert_eq!(info["runs"], json!([]));

    let tagged = server.call(
        "task_tag",
        json!({"task": format!("#{id}"), "add": ["urgent-ish", "mcp"], "remove": ["docs"]}),
    );
    assert!(!is_error(&tagged), "{}", text_of(&tagged));
    let info = server.data("task_info", json!({"task": format!("#{id}")}));
    assert_eq!(
        tags_of(&info),
        ["mcp", "urgent-ish"],
        "added, kept, removed"
    );

    let edited = server.call(
        "task_edit",
        json!({"task": format!("#{id}"), "name": "Write the docs", "description": "Shorter."}),
    );
    assert!(!is_error(&edited), "{}", text_of(&edited));
    let info = server.data("task_info", json!({"task": id.to_string()}));
    assert_eq!(info["name"], "Write the docs");
    assert_eq!(info["description"], "Shorter.");
    assert_eq!(
        tags_of(&info),
        ["mcp", "urgent-ish"],
        "an edit leaves the tags"
    );

    let stored: Task = world.task(id);
    assert_eq!(stored.name, "Write the docs");
    assert_eq!(stored.status, TaskStatus::Queue);

    // the status asked for is the status made
    let wip = server.data(
        "task_create",
        json!({"project": "app", "name": "Started", "status": "wip"}),
    );
    let info = server.data(
        "task_info",
        json!({"task": wip["id"].as_i64().unwrap().to_string()}),
    );
    assert_eq!(info["state"], "wip");
    server.finish();
}

/// What the CLI's `task new --name` guarantees: the name is checked first, so a refused task
/// leaves no tag behind; a project is named, never "the current one".
#[test]
fn a_refused_create_leaves_nothing_behind() {
    let (world, mut server, _) = with_task("create-refused");
    for arguments in [
        json!({"project": "app", "name": "  ", "tags": ["ghost"]}),
        json!({"project": "app", "name": "Fine", "tags": ["a,b"]}),
        json!({"project": "nowhere", "name": "Fine"}),
        json!({"name": "No project named"}),
        json!({"project": "app", "name": "Fine", "status": "sleeping"}),
    ] {
        let result = server.call("task_create", arguments.clone());
        assert!(
            is_error(&result),
            "{arguments} was made: {}",
            text_of(&result)
        );
    }
    let db = world.db();
    assert_eq!(db.list::<Task>().unwrap().len(), 1, "no task was made");
    let tags: Vec<String> = db
        .list::<iter_core::models::Tag>()
        .unwrap()
        .into_iter()
        .filter(|t| !t.is_builtin())
        .map(|t| t.name)
        .collect();
    assert!(tags.is_empty(), "tags left behind: {tags:?}");
    server.finish();
}

/// R3: a plan written is read back numbered, with its progress; an empty one is refused.
#[test]
fn a_plan_is_written_and_read_back() {
    let (_world, mut server, task) = with_task("plan-round-trip");
    let saved = server.data(
        "plan_write",
        json!({
            "task": task,
            "text": "## Goal\ng\n\n## Checklist\n- [ ] a\n- [ ] (verify) b"
        }),
    );
    assert_eq!(saved["steps"], 2);
    assert_eq!(saved["problems"], json!([]));

    let info = server.data("task_info", json!({"task": task}));
    assert_eq!(
        info["plan"]["text"],
        "## Goal\ng\n\n## Checklist\n- [ ] {s1} a\n- [ ] {s2} (verify) b\n"
    );
    assert_eq!(
        (
            info["plan"]["done"].as_u64(),
            info["plan"]["doing"].as_u64(),
            info["plan"]["total"].as_u64()
        ),
        (Some(0), Some(0), Some(2))
    );

    let empty = server.call("plan_write", json!({"task": task, "text": "  \n"}));
    assert!(is_error(&empty), "an empty plan is refused: {empty}");
    let info = server.data("task_info", json!({"task": task}));
    assert_eq!(info["plan"]["total"], 2, "and the plan is as it was");

    let loose = server.data("plan_write", json!({"task": task, "text": "only prose"}));
    assert_eq!(loose["steps"], 0);
    assert_eq!(
        loose["problems"].as_array().unwrap().len(),
        2,
        "a missing Goal and Checklist are saved and reported: {loose}"
    );
    server.finish();
}

/// R2: a run queued shows in `task_info`, and does not make the task `running`.
#[test]
fn a_queued_run_shows_in_task_info() {
    let (world, mut server, task) = with_task("run-queued");
    let queued = server.data(
        "run_queue",
        json!({"task": task, "instruction": "plan", "model": "haiku", "effort": "low"}),
    );
    assert_eq!(queued["run"], 1);
    let info = server.data("task_info", json!({"task": task}));
    let runs = info["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 1, "{info}");
    assert_eq!(runs[0]["n"], 1);
    assert_eq!(runs[0]["status"], "queued");
    assert_eq!(runs[0]["instruction"], "plan");
    assert_eq!(runs[0]["model"], "haiku");
    assert_eq!(runs[0]["agent"], "claude");
    assert_eq!(info["state"], "queue", "a run that waits works on nothing");

    let again = server.data("run_queue", json!({"task": task, "instruction": "check"}));
    assert_eq!(again["run"], 2, "runs are numbered one after the other");
    // `begin` spawns the running binary: the tests only queue
    assert!(world.dir(world.task_id).run(2).unwrap().is_queued());
    server.finish();
}

#[test]
fn a_queued_run_is_cancelled_and_an_ended_one_cannot_be_again() {
    let (_world, mut server, task) = with_task("run-cancel");
    server.data("run_queue", json!({"task": task, "instruction": "plan"}));
    let cancelled = server.call("run_cancel", json!({"task": task, "run": 1}));
    assert!(!is_error(&cancelled), "{}", text_of(&cancelled));
    let info = server.data("task_info", json!({"task": task}));
    assert_eq!(info["runs"][0]["status"], "cancelled");

    let again = server.call("run_cancel", json!({"task": task, "run": 1}));
    assert!(is_error(&again), "{again}");
    let none = server.call("run_cancel", json!({"task": task, "run": 9}));
    assert!(is_error(&none), "{none}");
    server.finish();
}

#[test]
fn a_queued_run_is_amended_and_one_that_began_is_not() {
    let (_world, mut server, task) = with_task("run-amend");
    server.data("run_queue", json!({"task": task, "instruction": "plan"}));
    let amended = server.call(
        "run_amend",
        json!({
            "task": task, "run": 1, "instruction": "plan",
            "model": "sonnet", "effort": "high", "prompt": "Plan it twice."
        }),
    );
    assert!(!is_error(&amended), "{}", text_of(&amended));
    let info = server.data("task_info", json!({"task": task}));
    assert_eq!(info["runs"][0]["model"], "sonnet");
    assert_eq!(info["runs"][0]["effort"], "high");

    server.call("run_cancel", json!({"task": task, "run": 1}));
    let late = server.call(
        "run_amend",
        json!({"task": task, "run": 1, "instruction": "plan", "model": "x", "effort": "low", "prompt": "p"}),
    );
    assert!(
        is_error(&late),
        "a run that is no longer queued is not edited: {late}"
    );
    server.finish();
}

/// `begin` would spawn the test binary, so only what fails before it spawns is tried here.
#[test]
fn a_run_that_cannot_begin_is_a_tool_error_and_spawns_nothing() {
    let (world, mut server, task) = with_task("run-start-refused");
    let missing = server.call("run_start", json!({"task": task, "run": 5}));
    assert!(is_error(&missing), "{missing}");
    server.data("run_queue", json!({"task": task, "instruction": "plan"}));
    server.call("run_cancel", json!({"task": task, "run": 1}));
    let cancelled = server.call("run_start", json!({"task": task, "run": 1}));
    assert!(
        is_error(&cancelled),
        "a cancelled run does not begin: {cancelled}"
    );
    assert!(
        world.dir(world.task_id).run(1).unwrap().pid.is_none(),
        "no process was started"
    );
    server.finish();
}

#[test]
fn a_runs_log_is_read() {
    let (world, mut server, task) = with_task("run-log");
    server.data("run_queue", json!({"task": task, "instruction": "plan"}));
    let dir = world.dir(world.task_id);
    std::fs::write(dir.run_log_path(1), "line one\nline two\n").unwrap();
    let log = server.call("run_log", json!({"task": task, "run": 1}));
    assert!(!is_error(&log), "{}", text_of(&log));
    let text = text_of(&log);
    assert!(
        text.contains("line one") && text.contains("line two"),
        "{text}"
    );
    let none = server.call("run_log", json!({"task": task, "run": 9}));
    assert!(is_error(&none), "no such run: {none}");
    server.finish();
}

/// R3: `done` is refused while a run works, and leaves the task as it was; once the run has
/// ended it is done, and its state says so.
#[test]
fn done_is_refused_while_a_run_works() {
    let (world, mut server, task) = with_task("done");
    world.dir(world.task_id).write_run(&working_run(1)).unwrap();
    let refused = server.call("task_done", json!({"task": task}));
    assert!(is_error(&refused), "{refused}");
    assert!(
        text_of(&refused).contains("still working"),
        "{}",
        text_of(&refused)
    );
    assert_eq!(world.task(world.task_id).status, TaskStatus::Queue);
    let info = server.data("task_info", json!({"task": task}));
    assert_eq!(info["state"], "running");

    let mut ended = working_run(1);
    ended.status = Status::Done;
    ended.ended = Some("2026-11-29 11:00:00".into());
    world.dir(world.task_id).write_run(&ended).unwrap();
    let done = server.call("task_done", json!({"task": task}));
    assert!(!is_error(&done), "{}", text_of(&done));
    assert_eq!(world.task(world.task_id).status, TaskStatus::Done);
    let info = server.data("task_info", json!({"task": task}));
    assert_eq!(info["state"], "done");
    server.finish();
}

/// R4: an `IterError` is a tool result with `isError`, never a protocol error, and the message
/// names what was not found. A tool never falls back to a current task.
#[test]
fn an_unknown_task_is_a_tool_error_and_no_tool_guesses_a_task() {
    let (_world, mut server, _) = with_task("unknown");
    let result = server.call("task_info", json!({"task": "app/nope"}));
    assert!(is_error(&result), "{result}");
    assert!(text_of(&result).contains("nope"), "{}", text_of(&result));
    let gone = server.call("task_info", json!({"task": "#99999"}));
    assert!(is_error(&gone), "{gone}");
    let project = server.call("task_info", json!({"task": "nosuch/Fix it"}));
    assert!(text_of(&project).contains("nosuch"), "{project}");

    // no argument: no `ITER_TASK`, no working directory, no tmux session to ask
    for (tool, arguments) in [
        ("task_info", json!({})),
        ("task_edit", json!({"name": "x"})),
        ("task_tag", json!({"add": ["x"]})),
        ("plan_write", json!({"text": "## Goal\ng\n"})),
        ("run_queue", json!({"instruction": "plan"})),
        ("run_cancel", json!({"run": 1})),
        ("run_log", json!({"run": 1})),
        ("task_done", json!({})),
        ("instruction_list", json!({})),
    ] {
        let result = server.call(tool, arguments.clone());
        assert!(
            is_error(&result),
            "{tool} {arguments} guessed a task: {result}"
        );
    }
    server.finish();
}

/// R7: each tool call opens an `App` of its own, and sees what an earlier one (or another
/// process) wrote.
#[test]
fn each_tool_call_opens_its_own_app() {
    let (world, mut server, task) = with_task("fresh-app");
    let before = world.opens();
    server.data("task_info", json!({"task": task}));
    assert_eq!(world.opens(), before + 1);
    server.data("project_list", json!({}));
    assert_eq!(world.opens(), before + 2);
    // a write from outside is seen by the next call: it did not keep the old connection's view
    world.set_status(world.task_id, TaskStatus::Wip);
    let info = server.data("task_info", json!({"task": task}));
    assert_eq!(info["state"], "wip");
    assert_eq!(world.opens(), before + 3);
    server.finish();
}

fn write_page(world: &Scratch) {
    let dir = world.notes.join("wiki/ideas");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("backoff.md"),
        "---\ndescription: Retries must back off\ntags: [api]\n---\nThe api retries hammer the server; back off.\n",
    )
    .unwrap();
}

#[test]
fn wiki_pages_are_found_and_shown() {
    let (world, mut server, _) = with_task("wiki");
    write_page(&world);
    let found = server.data("wiki_find", json!({"project": "app", "query": "retries"}));
    let hits = found["hits"].as_array().expect("hits");
    let hit = hits
        .iter()
        .find(|h| h["id"].as_str().is_some_and(|i| i.contains("backoff")))
        .unwrap_or_else(|| panic!("the page is not found: {found}"));
    let id = hit["id"].as_str().unwrap();
    let shown = server.call("wiki_show", json!({"project": "app", "id": id}));
    assert!(!is_error(&shown), "{}", text_of(&shown));
    assert!(text_of(&shown).contains("back off"), "{}", text_of(&shown));
    let missing = server.call(
        "wiki_show",
        json!({"project": "app", "id": "wiki/ideas/nothing"}),
    );
    assert!(is_error(&missing), "{missing}");
    server.finish();
}

#[test]
fn instructions_are_listed_and_shown_from_the_project_or_task_asked_for() {
    let (_world, mut server, task) = with_task("instructions");
    let listed = server.data("instruction_list", json!({"project": "app"}));
    assert!(names(&listed).contains(&"plan".to_string()), "{listed}");
    let by_task = server.data("instruction_list", json!({"task": task}));
    assert!(
        names(&by_task).contains(&"develop".to_string()),
        "{by_task}"
    );

    let shipped = iter_core::fixtures::shipped("plan");
    let (_, body) = iter_core::agent::instruction::split(&shipped);
    let line = body
        .lines()
        .map(str::trim)
        .find(|l| l.len() > 20)
        .expect("a line of the shipped instruction");
    let shown = server.call(
        "instruction_show",
        json!({"name": "plan", "project": "app"}),
    );
    assert!(!is_error(&shown), "{}", text_of(&shown));
    assert!(text_of(&shown).contains(line), "{}", text_of(&shown));
    let none = server.call(
        "instruction_show",
        json!({"name": "no-such-one", "project": "app"}),
    );
    assert!(is_error(&none), "{none}");
    server.finish();
}

// ---- task 184, R11: the tools wrap the CLI's core edit and create ----

/// R11: `task_edit` takes every field `iter task edit` does (status, start_time, duration,
/// branch_prefix, issue) and changes only those given; `dry_run` writes nothing. Fails today:
/// task_edit takes name and description only (the rest is ignored).
#[test]
fn task_edit_takes_every_field_and_a_dry_run() {
    let (world, mut server, task) = with_task("t184-edit");
    let dry = server.call(
        "task_edit",
        json!({"task": task, "status": "wip", "dry_run": true}),
    );
    assert!(!is_error(&dry), "{}", text_of(&dry));
    assert_eq!(
        world.task(world.task_id).status,
        TaskStatus::Queue,
        "a dry run wrote"
    );

    let edited = server.call(
        "task_edit",
        json!({
            "task": task,
            "status": "wip",
            "start_time": "2026-12-03 09:00",
            "duration": "1:30",
            "branch_prefix": "fix/",
            "issue": 42
        }),
    );
    assert!(!is_error(&edited), "{}", text_of(&edited));
    let stored = world.task(world.task_id);
    assert_eq!(stored.status, TaskStatus::Wip);
    assert_eq!(
        stored.start_time,
        iter_core::models::parse_start_time("2026-12-03 09:00")
    );
    assert_eq!(stored.duration.map(|d| d.minutes()), Some(90));
    assert_eq!(stored.branch_prefix, "fix/");
    assert_eq!(stored.github_issue, Some(42));
    assert_eq!(stored.name, "Fix it", "only the fields given");
    assert_eq!(stored.description, "Retries hammer the api.");
    server.finish();
}

/// R11 (and R7): a bad value is a tool error naming its field, and nothing is written. Fails
/// today: the duration is ignored, the call succeeds.
#[test]
fn a_bad_field_is_a_tool_error_naming_it() {
    let (world, mut server, task) = with_task("t184-bad-field");
    let result = server.call(
        "task_edit",
        json!({"task": task, "name": "Renamed", "duration": "abc"}),
    );
    assert!(
        is_error(&result),
        "a bad duration was taken: {}",
        text_of(&result)
    );
    assert!(
        text_of(&result).contains("duration"),
        "{}",
        text_of(&result)
    );
    let stored = world.task(world.task_id);
    assert_eq!((stored.name.as_str(), stored.duration), ("Fix it", None));
    server.finish();
}

/// R11 (and R2, R9): `task_create` takes the schedule and the branch prefix, refuses a title the
/// project already has (naming its id) unless `duplicate`. Fails today: a second `Fix it` is made
/// and the schedule is ignored.
#[test]
fn task_create_takes_the_schedule_and_refuses_a_duplicate() {
    let (world, mut server, _) = with_task("t184-create");
    let made = server.data(
        "task_create",
        json!({
            "project": "app",
            "name": "Planned",
            "start_time": "2026-12-03 09:00",
            "duration": "0:45",
            "branch_prefix": "fix/"
        }),
    );
    let stored = world.task(made["id"].as_i64().expect("an id"));
    assert_eq!(stored.duration.map(|d| d.minutes()), Some(45));
    assert_eq!(stored.branch_prefix, "fix/");
    assert!(stored.start_time.is_some());

    let again = server.call("task_create", json!({"project": "app", "name": "Fix it"}));
    assert!(
        is_error(&again),
        "a duplicate was made: {}",
        text_of(&again)
    );
    assert!(
        text_of(&again).contains(&format!("#{}", world.task_id)),
        "the existing id: {}",
        text_of(&again)
    );
    let count = |world: &Scratch| {
        world
            .db()
            .list::<Task>()
            .unwrap()
            .into_iter()
            .filter(|t| t.name == "Fix it")
            .count()
    };
    assert_eq!(count(&world), 1);
    let forced = server.call(
        "task_create",
        json!({"project": "app", "name": "Fix it", "duplicate": true}),
    );
    assert!(!is_error(&forced), "{}", text_of(&forced));
    assert_eq!(count(&world), 2);
    server.finish();
}

/// R2 of task 431: from the MCP tool the duplicate refusal names the argument as the tool spells
/// it (`duplicate: true`), never the CLI's `--duplicate`, and still names the existing task.
/// Fails today: the core words it "with duplicate", no `duplicate: true`.
#[test]
fn the_duplicate_refusal_names_the_duplicate_argument() {
    let (world, mut server, _) = with_task("t431-duplicate");
    let again = server.call("task_create", json!({"project": "app", "name": "Fix it"}));
    let text = text_of(&again);
    assert!(is_error(&again), "a duplicate was made: {text}");
    assert!(
        text.contains(&format!("#{}", world.task_id)),
        "the existing id: {text}"
    );
    assert!(
        text.contains("duplicate: true"),
        "names `duplicate: true`: {text}"
    );
    assert!(
        !text.contains("--duplicate"),
        "the CLI's flag, not the tool's: {text}"
    );
    server.finish();
}

/// R5 of task 431: `task_create` and `task_edit` take their shared fields from one list, so
/// `tools/list` offers each of them (type and description) identically in both. Fails today:
/// `name`, `description` and `status` are worded twice, differently.
#[test]
fn task_create_and_task_edit_describe_the_shared_fields_alike() {
    let (_world, mut server, _) = with_task("t431-shared-fields");
    let answer = server.request("tools/list", json!({}));
    let tools = answer["result"]["tools"].as_array().expect("tools");
    let properties = |name: &str| {
        tools.iter().find(|t| t["name"] == name).expect(name)["inputSchema"]["properties"].clone()
    };
    let (create, edit) = (properties("task_create"), properties("task_edit"));
    for field in [
        "name",
        "description",
        "status",
        "start_time",
        "duration",
        "branch_prefix",
    ] {
        assert!(
            !create[field].is_null(),
            "task_create has no {field}: {create:#}"
        );
        assert_eq!(create[field], edit[field], "{field} is described twice");
    }
    server.finish();
}

/// R11: the tool descriptions tell an agent that priority is the `urgent`/`important` tags and
/// that starting a task is status `wip`. Fails today: they do not say so.
#[test]
fn the_descriptions_say_how_to_prioritise_and_start() {
    let (_world, mut server, _) = with_task("t184-descriptions");
    let answer = server.request("tools/list", json!({}));
    let tools = answer["result"]["tools"].as_array().expect("tools");
    let description = |name: &str| {
        let tool = tools.iter().find(|t| t["name"] == name).expect(name);
        format!("{} {}", tool["description"], tool["inputSchema"]).to_lowercase()
    };
    let tag = description("task_tag");
    assert!(tag.contains("urgent") && tag.contains("important"), "{tag}");
    let edit = description("task_edit");
    assert!(edit.contains("wip"), "{edit}");
    server.finish();
}

/// R16 of task 184: `task_edit`'s `issue` schema admits the string `"none"` its description
/// offers (as well as a number), and `"none"` clears the issue. Fails today: the schema says
/// integer only.
#[test]
fn task_edit_issue_admits_none() {
    let (world, mut server, task) = with_task("t184-issue-none");
    let answer = server.request("tools/list", json!({}));
    let tools = answer["result"]["tools"].as_array().expect("tools");
    let edit = tools
        .iter()
        .find(|t| t["name"] == "task_edit")
        .expect("task_edit");
    let issue = edit["inputSchema"]["properties"]["issue"].to_string();
    assert!(
        issue.contains("\"string\"") && issue.contains("\"integer\""),
        "issue takes a number or \"none\": {issue}"
    );

    let set = server.call("task_edit", json!({"task": task, "issue": 42}));
    assert!(!is_error(&set), "{}", text_of(&set));
    let cleared = server.call("task_edit", json!({"task": task, "issue": "none"}));
    assert!(!is_error(&cleared), "{}", text_of(&cleared));
    assert_eq!(world.task(world.task_id).github_issue, None);
    server.finish();
}

/// Runs git in `dir`: its trimmed standard output.
fn git(dir: &std::path::Path, args: &[&str]) -> String {
    iter_core::process::output("git", Some(&dir.display().to_string()), args)
        .unwrap_or_else(|e| panic!("git {args:?} in {dir:?}: {e}"))
        .trim()
        .to_string()
}

/// [`with_task`] whose project is a scratch repository on `main` and whose task has the worktree
/// `wt` on `feat/x` holding the commits `A` and `B`: the repository, the worktree and the shas.
fn with_worktree(
    tag: &str,
) -> (
    Scratch,
    Server,
    String,
    [std::path::PathBuf; 2],
    [String; 2],
) {
    use iter_core::models::{Project, SessionConfig};
    let (world, server, task) = with_task(tag);
    let (base, wt) = (world.root.join("repo"), world.root.join("wt"));
    std::fs::create_dir_all(&base).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@t"],
        &["config", "commit.gpgsign", "false"],
        &["commit", "-q", "--allow-empty", "-m", "base"],
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/x",
            wt.to_str().unwrap(),
        ],
    ] {
        git(&base, args);
    }
    let commits = ["A", "B"].map(|s| {
        std::fs::write(wt.join(format!("{s}.txt")), s).unwrap();
        git(&wt, &["add", "-A"]);
        git(&wt, &["commit", "-q", "-m", s]);
        git(&wt, &["rev-parse", "HEAD"])
    });
    let db = world.db();
    db.update(
        world.project_id,
        &Project {
            github: true,
            default_branch: "main".into(),
            base_path: base.display().to_string(),
            ..world.project()
        },
    )
    .unwrap();
    db.insert(&SessionConfig {
        id: None,
        task_id: world.task_id,
        tmux_session_name: None,
        github_branch: Some("feat/x".into()),
        worktree_path: Some(wt.display().to_string()),
    })
    .unwrap();
    (world, server, task, [base, wt], commits)
}

/// Task 436 R4: `task_done` takes `save`, `pick` and `keep` as `iter task done` does. Save with
/// pick is refused and changes nothing; a pick lands the given commit on `main` and tears the
/// worktree down; keep leaves the session config and the worktree. Fails before 436: the
/// arguments are ignored, every done discards.
#[test]
fn done_takes_save_pick_and_keep() {
    let (world, mut server, task, [base, wt], [a, _]) = with_worktree("done-pick");
    let main = git(&base, &["rev-parse", "main"]);
    let has_config = |w: &Scratch| {
        w.db()
            .find_session_config_by_task(w.task_id)
            .unwrap()
            .is_some()
    };

    let refused = server.call(
        "task_done",
        json!({"task": task, "save": true, "pick": [a.clone()]}),
    );
    assert!(is_error(&refused), "save with pick: {}", text_of(&refused));
    assert_eq!(world.task(world.task_id).status, TaskStatus::Queue);
    assert_eq!(git(&base, &["rev-parse", "main"]), main, "main not moved");

    let picked = server.call("task_done", json!({"task": task, "pick": [a]}));
    assert!(!is_error(&picked), "{}", text_of(&picked));
    assert_eq!(world.task(world.task_id).status, TaskStatus::Done);
    assert!(base.join("A.txt").is_file(), "A landed on main");
    assert!(!base.join("B.txt").exists(), "the unpicked B did not");
    assert!(!has_config(&world), "torn down");
    assert!(!wt.exists(), "the worktree is removed");
    server.finish();

    let (world, mut server, task, [base, wt], _) = with_worktree("done-keep");
    let main = git(&base, &["rev-parse", "main"]);
    let kept = server.call("task_done", json!({"task": task, "keep": true}));
    assert!(!is_error(&kept), "{}", text_of(&kept));
    assert_eq!(world.task(world.task_id).status, TaskStatus::Done);
    assert!(has_config(&world), "the session config stays");
    assert!(wt.join("A.txt").is_file(), "the worktree stays");
    assert_eq!(git(&base, &["rev-parse", "main"]), main, "nothing landed");
    server.finish();
}
