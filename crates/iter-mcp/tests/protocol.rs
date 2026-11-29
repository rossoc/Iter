//! R1 and R6 of task 346: the protocol. `serve` is run in-process over byte buffers (a script read
//! to its end) or over channels (a client that waits for each answer), so no process is started and
//! nothing goes to this process's own standard output. Fails today: the crate has no `serve`.

mod common;

use common::{Scratch, Server, run_script};
use serde_json::{Value, json};

const TOOLS: [&str; 18] = [
    "project_list",
    "task_list",
    "task_info",
    "run_log",
    "wiki_find",
    "wiki_show",
    "instruction_list",
    "instruction_show",
    "task_create",
    "task_edit",
    "task_tag",
    "plan_write",
    "run_queue",
    "run_start",
    "run_amend",
    "run_cancel",
    "task_done",
    "watch",
];

fn parse(lines: &[String]) -> Vec<Value> {
    lines
        .iter()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: not JSON: {l:?}")))
        .collect()
}

fn request(id: i64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn init_params() -> Value {
    json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": "iter-test", "version": "0"}
    })
}

#[test]
fn the_handshake_names_the_protocol_the_server_and_what_it_offers() {
    let world = Scratch::new("handshake");
    let mut server = Server::start(world.ctx());
    let answer = server.request("initialize", init_params());
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["id"], 1);
    assert!(answer.get("error").is_none(), "{answer}");
    let result = &answer["result"];
    assert!(
        result["protocolVersion"]
            .as_str()
            .is_some_and(|v| !v.is_empty()),
        "a protocol version: {result}"
    );
    assert!(result["capabilities"]["tools"].is_object(), "{result}");
    assert!(result["capabilities"]["resources"].is_object(), "{result}");
    assert_eq!(
        result["capabilities"]["resources"]["subscribe"],
        json!(true),
        "resources/subscribe is offered: {result}"
    );
    assert_eq!(result["serverInfo"]["name"], "iter", "{result}");
    server.finish();
}

#[test]
fn the_tool_list_has_every_tool_with_a_description_and_a_schema() {
    let world = Scratch::new("tools-list");
    let mut server = Server::ready(world.ctx());
    let answer = server.request("tools/list", json!({}));
    let tools = answer["result"]["tools"].as_array().expect("a tools array");
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort();
    let mut wanted = TOOLS.to_vec();
    wanted.sort();
    assert_eq!(names, wanted);
    for tool in tools {
        assert!(
            tool["description"].as_str().is_some_and(|d| !d.is_empty()),
            "{} has a description",
            tool["name"]
        );
        assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
    }
    // `task_info` needs its task: the schema says so
    let info = tools.iter().find(|t| t["name"] == "task_info").unwrap();
    assert!(
        info["inputSchema"]["required"]
            .as_array()
            .is_some_and(|r| r.contains(&json!("task"))),
        "{info}"
    );
    server.finish();
}

#[test]
fn ping_is_answered_with_an_empty_result() {
    let world = Scratch::new("ping");
    let mut server = Server::start(world.ctx());
    let answer = server.request("ping", json!({}));
    assert_eq!(answer, json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
    server.finish();
}

#[test]
fn an_unknown_method_is_error_32601_with_the_request_id() {
    let world = Scratch::new("no-method");
    let mut server = Server::start(world.ctx());
    let answer = server.request("tasks/dance", json!({}));
    assert_eq!(answer["id"], 1);
    assert_eq!(answer["error"]["code"], -32601, "{answer}");
    assert!(answer["error"]["message"].is_string());
    assert!(answer.get("result").is_none());
    server.finish();
}

#[test]
fn bad_json_is_error_32700_with_a_null_id_and_the_server_goes_on() {
    let world = Scratch::new("bad-json");
    let mut server = Server::start(world.ctx());
    server.send_raw("{this is not json");
    let answer = server
        .next_message(common::PATIENCE)
        .expect("an answer to bad JSON");
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["id"], Value::Null, "{answer}");
    assert_eq!(answer["error"]["code"], -32700, "{answer}");
    let pong = server.request("ping", json!({}));
    assert_eq!(pong["result"], json!({}), "it still answers");
    server.finish();
}

#[test]
fn a_notification_gets_no_reply() {
    let world = Scratch::new("notification");
    let lines = run_script(
        world.ctx(),
        &[
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
            // an unknown method without an id is a notification too: no error either
            json!({"jsonrpc": "2.0", "method": "tasks/dance"}).to_string(),
            json!({"jsonrpc": "2.0", "method": "ping"}).to_string(),
            request(7, "ping", json!({})),
        ],
    );
    let answers = parse(&lines);
    assert_eq!(
        answers,
        [json!({"jsonrpc": "2.0", "id": 7, "result": {}})],
        "only the request is answered"
    );
}

#[test]
fn bad_params_are_error_32602() {
    let world = Scratch::new("bad-params");
    let mut server = Server::ready(world.ctx());
    for (method, params) in [
        ("tools/call", json!({})),
        (
            "tools/call",
            json!({"name": "no_such_tool", "arguments": {}}),
        ),
        ("tools/call", json!({"name": 7})),
        ("resources/read", json!({})),
        ("resources/read", json!({"uri": "iter://project/nowhere"})),
        ("resources/subscribe", json!({"uri": "http://example.com"})),
        ("resources/subscribe", json!({})),
    ] {
        let answer = server.request(method, params.clone());
        assert_eq!(
            answer["error"]["code"], -32602,
            "{method} {params}: {answer}"
        );
    }
    server.finish();
}

/// R6: a whole session, in one buffer. Every line the server wrote is JSON-RPC 2.0, there is one
/// answer for each request (and for the bad line), and none for the notification.
#[test]
fn every_line_of_a_scripted_session_is_json_rpc() {
    let world = Scratch::new("script");
    let id = world.task_id;
    let input = vec![
        request(1, "initialize", init_params()),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        request(2, "ping", json!({})),
        request(3, "tools/list", json!({})),
        request(
            4,
            "tools/call",
            json!({"name": "task_list", "arguments": {}}),
        ),
        request(
            5,
            "tools/call",
            json!({"name": "task_info", "arguments": {"task": format!("#{id}")}}),
        ),
        request(
            6,
            "tools/call",
            json!({"name": "task_info", "arguments": {"task": "app/nope"}}),
        ),
        request(7, "resources/list", json!({})),
        request(8, "resources/read", json!({"uri": "iter://project/app"})),
        "not json at all".to_string(),
        request(9, "tasks/dance", json!({})),
        request(
            10,
            "tools/call",
            json!({"name": "task_create", "arguments": {"project": "app", "name": "Made by the script"}}),
        ),
    ];
    let lines = run_script(world.ctx(), &input);
    let answers = parse(&lines);
    for answer in &answers {
        assert_eq!(answer["jsonrpc"], "2.0", "{answer}");
        assert!(
            answer.get("result").is_some() != answer.get("error").is_some(),
            "a result or an error, not both: {answer}"
        );
    }
    let mut ids: Vec<i64> = answers.iter().filter_map(|a| a["id"].as_i64()).collect();
    ids.sort();
    assert_eq!(
        ids,
        (1..=10).collect::<Vec<_>>(),
        "one answer to each request"
    );
    assert_eq!(
        answers.iter().filter(|a| a["id"].is_null()).count(),
        1,
        "and one for the bad line"
    );
    assert_eq!(answers.len(), 11, "none for the notification");
    // the write went through, as the CLI's `task new` would make it
    let names: Vec<String> = world
        .db()
        .list::<iter_core::models::Task>()
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert!(
        names.contains(&"Made by the script".to_string()),
        "{names:?}"
    );
}

/// A client that has not sent `initialized` is not refused: a script may skip it. (The protocol
/// asks for it; a server that insists would break every simple relay.)
#[test]
fn a_request_before_initialize_is_still_answered() {
    let world = Scratch::new("no-init");
    let mut server = Server::start(world.ctx());
    let answer = server.request("tools/list", json!({}));
    assert!(answer["result"]["tools"].is_array(), "{answer}");
    server.finish();
}

/// The two read methods of resources, which the subscription's scopes are also named by.
#[test]
fn resources_list_the_scopes_and_read_gives_their_tasks() {
    let world = Scratch::new("resources");
    let mut server = Server::ready(world.ctx());
    let listed = server.request("resources/list", json!({}));
    let resources = listed["result"]["resources"].as_array().expect("a list");
    let uris: Vec<&str> = resources
        .iter()
        .map(|r| r["uri"].as_str().expect("a uri"))
        .collect();
    assert!(uris.contains(&"iter://all"), "{uris:?}");
    assert!(uris.contains(&"iter://project/app"), "{uris:?}");
    for r in resources {
        assert!(r["name"].is_string(), "{r}");
    }
    let read = server.request("resources/read", json!({"uri": "iter://project/app"}));
    let content = &read["result"]["contents"][0];
    assert_eq!(content["uri"], "iter://project/app");
    assert_eq!(content["mimeType"], "application/json");
    let tasks: Value = serde_json::from_str(content["text"].as_str().unwrap()).unwrap();
    assert!(
        tasks
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["title"] == "Fix it" && t["status"] == "queue"),
        "{tasks}"
    );
    server.finish();
}
