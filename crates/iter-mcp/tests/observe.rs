//! R12 of task 346: observing over MCP, with no polling. `watch {scope, timeout_s}` returns the
//! task states and run statuses that changed in a scope since the last `watch` of that scope (the
//! first one takes the baseline), waiting up to `timeout_s` seconds when nothing has. A
//! `resources/subscribe {uri}` pushes `notifications/resources/updated {uri}` when something in
//! that scope changes. The events are iter's own writes, over the bus beside the scratch
//! `iter.db`: a write made here from another connection (as the CLI or the web would) stands for
//! a write made by another process. Fails today: the crate has no `serve`.
//!
//! Scopes are named by uri: `iter://all`, `iter://org/<name>`, `iter://board/<name>`,
//! `iter://project/<name>`, `iter://task/<id>`. A `watch` result is `{changes: [..]}`, a change
//! `{kind: "state", task, from, to}`, `{kind: "run", task, run, from, to}` or `{kind: "plan",
//! task, from, to}`, `from` and `to` being null where the task or run was not there, or is gone.

mod common;

use common::{Scratch, Server, is_error, text_of};
use iter_core::models::TaskStatus;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const ALL: &str = "iter://all";
const APP: &str = "iter://project/app";

fn changes(result: &Value) -> Vec<Value> {
    assert!(!is_error(result), "{}", text_of(result));
    common::data_of(result)["changes"]
        .as_array()
        .expect("a changes array")
        .clone()
}

fn state_change(list: &[Value], task: i64) -> Option<&Value> {
    list.iter()
        .find(|c| c["kind"] == "state" && c["task"] == task)
}

/// The first watch of a scope: its baseline, with nothing waited for.
fn baseline(server: &mut Server, scope: &str) {
    let first = server.call("watch", json!({"scope": scope, "timeout_s": 0}));
    assert_eq!(
        changes(&first),
        Vec::<Value>::new(),
        "a baseline has no change"
    );
}

#[test]
fn watch_sees_a_write_made_from_another_thread() {
    let world = Scratch::new("watch-thread");
    let mut server = Server::ready(world.ctx());
    baseline(&mut server, ALL);

    let id = server.post_call("watch", json!({"scope": ALL, "timeout_s": 15}));
    let task = world.task_id;
    let db_file = world.db_file.clone();
    let writer = std::thread::spawn(move || {
        // after the watch has had time to start waiting; had it not, the baseline still shows it
        std::thread::sleep(Duration::from_millis(300));
        let db = iter_core::db::Db::open(&db_file).unwrap();
        let mut row: iter_core::models::Task = db.get(task).unwrap().unwrap();
        row.status = TaskStatus::Wip;
        db.update(task, &row).unwrap();
    });
    let started = Instant::now();
    let answer = server.response(id);
    writer.join().unwrap();
    let list = changes(&answer["result"]);
    let change = state_change(&list, task).unwrap_or_else(|| panic!("no state change: {list:?}"));
    assert_eq!(change["from"], "queue");
    assert_eq!(change["to"], "wip");
    assert_eq!(list.len(), 1, "exactly the change made: {list:?}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "it came with the write, not with the timeout"
    );
    server.finish();
}

#[test]
fn watch_times_out_empty() {
    let world = Scratch::new("watch-timeout");
    let mut server = Server::ready(world.ctx());
    baseline(&mut server, ALL);
    let started = Instant::now();
    let result = server.call("watch", json!({"scope": ALL, "timeout_s": 1}));
    let waited = started.elapsed();
    assert_eq!(changes(&result), Vec::<Value>::new());
    assert!(
        waited >= Duration::from_millis(900) && waited < Duration::from_secs(8),
        "it waited its timeout: {waited:?}"
    );
    server.finish();
}

/// Nothing is lost between two calls: a change made after one watch returned and before the next
/// began is in the next one's answer, at once.
#[test]
fn a_change_between_two_watches_is_not_lost() {
    let world = Scratch::new("watch-between");
    let mut server = Server::ready(world.ctx());
    baseline(&mut server, ALL);
    world.set_status(world.task_id, TaskStatus::Wip);
    let started = Instant::now();
    let result = server.call("watch", json!({"scope": ALL, "timeout_s": 15}));
    let list = changes(&result);
    let change = state_change(&list, world.task_id).unwrap_or_else(|| panic!("lost: {list:?}"));
    assert_eq!(
        (change["from"].as_str(), change["to"].as_str()),
        (Some("queue"), Some("wip"))
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "no waiting for what happened"
    );
    // and it is reported once
    let again = server.call("watch", json!({"scope": ALL, "timeout_s": 0}));
    assert_eq!(changes(&again), Vec::<Value>::new());
    server.finish();
}

/// Several orchestrators, each its own scope and baseline: a change is in the scope it is in.
#[test]
fn each_scope_keeps_its_own_baseline_and_filter() {
    let world = Scratch::new("watch-scopes");
    let other = world.another_project("web");
    let mut server = Server::ready(world.ctx());
    baseline(&mut server, APP);
    baseline(&mut server, "iter://project/web");
    baseline(&mut server, &format!("iter://task/{other}"));

    world.set_status(other, TaskStatus::Wip);

    let app = server.call("watch", json!({"scope": APP, "timeout_s": 1}));
    assert_eq!(
        changes(&app),
        Vec::<Value>::new(),
        "a task of another project"
    );
    let web = changes(&server.call(
        "watch",
        json!({"scope": "iter://project/web", "timeout_s": 1}),
    ));
    assert_eq!(web.len(), 1, "{web:?}");
    assert_eq!(web[0]["task"], other);
    let task = changes(&server.call(
        "watch",
        json!({"scope": format!("iter://task/{other}"), "timeout_s": 1}),
    ));
    assert_eq!(task.len(), 1, "{task:?}");
    server.finish();
}

#[test]
fn a_scope_that_names_nothing_is_a_tool_error() {
    let world = Scratch::new("watch-bad-scope");
    let mut server = Server::ready(world.ctx());
    for scope in [
        "iter://project/nowhere",
        "iter://org/nobody",
        "iter://task/99999",
        "not a uri",
    ] {
        let result = server.call("watch", json!({"scope": scope, "timeout_s": 0}));
        assert!(is_error(&result), "{scope}: {result}");
    }
    server.finish();
}

/// The changes the server's own tools make arrive too: a run queued and then cancelled.
#[test]
fn a_run_made_and_cancelled_through_the_tools_is_watched() {
    let world = Scratch::new("watch-runs");
    let mut server = Server::ready(world.ctx());
    let task = format!("#{}", world.task_id);
    baseline(&mut server, APP);

    server.data("run_queue", json!({"task": task, "instruction": "plan"}));
    let list = changes(&server.call("watch", json!({"scope": APP, "timeout_s": 15})));
    assert_eq!(
        list,
        [json!({"kind": "run", "task": world.task_id, "run": 1, "from": null, "to": "queued"})]
    );

    server.call("run_cancel", json!({"task": task, "run": 1}));
    let list = changes(&server.call("watch", json!({"scope": APP, "timeout_s": 15})));
    assert_eq!(
        list,
        [
            json!({"kind": "run", "task": world.task_id, "run": 1, "from": "queued", "to": "cancelled"})
        ]
    );
    server.finish();
}

/// R12: a watch that waits does not hold the others up: each request has its own thread.
#[test]
fn ping_is_answered_while_a_watch_is_pending() {
    let world = Scratch::new("watch-ping");
    let mut server = Server::ready(world.ctx());
    baseline(&mut server, ALL);
    let watch = server.post_call("watch", json!({"scope": ALL, "timeout_s": 30}));
    let ping = server.post("ping", json!({}));
    let started = Instant::now();
    let pong = server
        .response_within(ping, Duration::from_secs(5))
        .expect("ping answered while the watch waits");
    assert_eq!(pong["result"], json!({}));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        server
            .response_within(watch, Duration::from_millis(200))
            .is_none(),
        "the watch is still waiting"
    );
    // and other tools too
    let info = server.data("task_info", json!({"task": format!("#{}", world.task_id)}));
    assert_eq!(info["state"], "queue");
    // let it go: a change ends the wait
    world.set_status(world.task_id, TaskStatus::Wip);
    let answer = server.response(watch);
    assert_eq!(changes(&answer["result"]).len(), 1);
    server.finish();
}

fn pushed(server: &mut Server, wait: Duration) -> Option<Value> {
    // the answers the server gives to requests are not pushes
    let message = server.quiet_for(wait)?;
    assert!(
        message.get("id").is_none(),
        "an unexpected response: {message}"
    );
    Some(message)
}

/// R12: the push of a subscription respects its scope, and `unsubscribe` ends it.
#[test]
fn a_subscription_pushes_for_its_scope_only() {
    let world = Scratch::new("subscribe");
    let other = world.another_project("web");
    let mut server = Server::ready(world.ctx());
    let subscribed = server.request("resources/subscribe", json!({"uri": APP}));
    assert_eq!(subscribed["result"], json!({}), "{subscribed}");

    world.set_status(other, TaskStatus::Wip);
    assert_eq!(
        pushed(&mut server, Duration::from_millis(700)),
        None,
        "a change in another project is no push"
    );

    world.set_status(world.task_id, TaskStatus::Wip);
    let push = pushed(&mut server, Duration::from_secs(15)).expect("a push for a change in app");
    assert_eq!(
        push,
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/resources/updated",
            "params": {"uri": APP}
        })
    );

    let ended = server.request("resources/unsubscribe", json!({"uri": APP}));
    assert_eq!(ended["result"], json!({}), "{ended}");
    world.set_status(world.task_id, TaskStatus::Queue);
    assert_eq!(
        pushed(&mut server, Duration::from_millis(700)),
        None,
        "no push after unsubscribe"
    );
    server.finish();
}

/// The scope `iter://all` hears every project; a subscription on a task, only that task.
#[test]
fn subscriptions_of_other_scopes() {
    let world = Scratch::new("subscribe-scopes");
    let other = world.another_project("web");
    let mut server = Server::ready(world.ctx());
    server.request("resources/subscribe", json!({"uri": ALL}));
    server.request(
        "resources/subscribe",
        json!({"uri": format!("iter://task/{}", world.task_id)}),
    );
    world.set_status(other, TaskStatus::Wip);
    let push = pushed(&mut server, Duration::from_secs(15)).expect("everything hears it");
    assert_eq!(push["params"]["uri"], ALL);
    assert_eq!(
        pushed(&mut server, Duration::from_millis(700)),
        None,
        "the task's scope does not: one push, for the scope that holds the task"
    );
    server.finish();
}
