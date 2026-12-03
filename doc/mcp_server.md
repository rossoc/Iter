# `iter mcp`: the MCP server

A Model Context Protocol server over standard input and output (`crates/iter-mcp/src/`), a third interface beside the CLI and `iter serve`, all on the iter core. An agent (Claude Code, a cloud agent through a relay, any MCP client) connects, walks through what is built, in progress and wanted, creates tasks, and orchestrates the core and the running agents, so the user talks to one agent that manages all the tasks.

```
claude mcp add iter -- iter mcp
```

`iter mcp` is in the default build (the cargo feature `mcp` of `iter-cli`); `cargo build -p iter-cli --no-default-features` leaves it out. Only `crates/iter-cli/src/main.rs` names `iter_mcp`. The crate depends on `iter-core`, `serde` and `serde_json` only.

## Protocol

JSON-RPC 2.0, one message per line, written by hand. Methods: `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/read`, `resources/subscribe`, `resources/unsubscribe`. A notification (no `id`) gets no reply. An unknown method is -32601, bad JSON is -32700 (with a null id, and the server goes on), bad params are -32602. A request before `initialize` is answered all the same.

**Standard output is the protocol.** Nothing on the MCP path prints to it (`iter-mcp` has no `print!`, `eprintln!` or `io::stdout`; a test reads that off the source, and another reads every line the binary writes). Diagnostics go to standard error.

**Threads.** Each request runs on a thread of its own, and one writer behind a mutex writes the output, so a `watch` that waits holds up neither `ping` nor the other tools. Tool calls other than `watch` take turns in the order they were read: a client that sends `task_create` and then `task_info` without waiting for the first answer finds the task. At the end of the input the server wakes the pending watches, joins the threads and returns.

**One `App` per tool call.** Each call opens its own database connection and its own `now` (`Ctx::open`), and tmux is reached through a `Multiplexer` of the call's own (`Ctx::mux`).

## Tools

Each tool calls the core function the CLI command of the same name calls. An error of the core (`IterError`, `AgentError`) is a tool result with `isError: true` and the error's message, not a protocol error; a value that does not parse starts with its field (`duration: Duration 'abc' is not valid...`) and nothing is written. **No tool falls back to a "current" task or project** (`ITER_TASK`, the working directory and tmux are never asked): every task and project is an argument. A task is named as `iter task` reads it: `#12`, `12` or `project/title`.

| Tool | Arguments | Does what |
| --- | --- | --- |
| `project_list` | | `iter project list`: id, name, description, path, organization, board |
| `task_list` | `project?`, `state?` | `iter task list --format json`: `[{task, id, project, title, status}]`, the status computed (queue, wip, live, running, awaiting, done) |
| `task_info` | `task` | name, description, state, tags, plan (`text`, `done`, `doing`, `total`) and runs (`n`, `status`, `instruction`, `model`, `effort`, `agent`) |
| `run_log` | `task`, `run` | `iter task runs --log` |
| `wiki_find` | `project`, `query`, `budget?` | `iter wiki find --format json` |
| `wiki_show` | `project`, `id`, `depth?` | `iter wiki show --format json` |
| `instruction_list` | `task` or `project` | `iter instruction list` |
| `instruction_show` | `name`, `task` or `project` | `iter instruction show` |
| `task_create` | `project`, `name`, `description?`, `tags?`, `status?`, `start_time?`, `duration?`, `branch_prefix?`, `duplicate?`, `dry_run?` | `iter task new --name`: tags that do not exist are made, a refused task leaves no tag; a title the project already has is refused, naming that task, unless `duplicate`. Answers `{id, task, name, project, status, tags, changed}` |
| `task_edit` | `task`, `name?`, `description?`, `status?`, `start_time?`, `duration?`, `branch_prefix?`, `issue?`, `dry_run?` | `iter task edit` with field flags: only the fields given change (`none` clears `start_time`, `duration`, `issue`), the tags stay; starting a task is `status: wip`. Same answer; `changed` empty is no change |
| `task_tag` | `task`, `add?`, `remove?` | `iter task edit --tag --untag`; priority is the `urgent` and `important` tags |
| `plan_write` | `task`, `text` | `iter task plan --stdin`: the steps are numbered; empty is refused; a missing Goal or Checklist is saved and reported in `problems` |
| `run_queue` | `task`, `instruction`, `model?`, `effort?`, `agent?`, `prompt?` | writes a run down, `queued`, and returns its number |
| `run_start` | `task`, `run` | begins a queued run: its agent works in the background |
| `run_amend` | `task`, `run`, `instruction`, `model`, `effort`, `prompt` | changes a queued run |
| `run_cancel` | `task`, `run` | drops a queued run, stops a working one |
| `task_done` | `task`, `save?`, `pick?`, `keep?` | `iter task done --save` / `--pick` / `--keep` (the same `Finish`); save with pick is refused; none of them discards the workspace. Refused while a run works, unless it only keeps. Answers `{task, status, landed, notes_added, warning, ingest}` |
| `watch` | `scope`, `timeout_s?` | what changed in a scope (below) |

Out of scope: subagent runs, wiki writes, and any network transport (it needs an authentication design; until then a relay that the user runs carries the stdio).

## Resources and scopes

A scope is named by a uri: `iter://all`, `iter://org/<name>`, `iter://board/<name>`, `iter://project/<name>`, `iter://task/<id>` (a name with a space or a slash is percent-encoded). `resources/list` offers `iter://all` and one resource per organization, board and project. `resources/read` gives the scope's `task_list` as JSON (`application/json`); a scope that names nothing is -32602.

## Observing

Several orchestrators, and sub-orchestrators, can each watch their own scope, with no polling.

- `watch {scope, timeout_s}` returns `{changes: [...]}`: each `{kind: "state", task, from, to}` (a task's computed state), `{kind: "run", task, run, from, to}` (a run's shown status) and `{kind: "plan", task, from, to}` (the plan's progress), `null` where the task or run was not there or is gone. The server keeps a baseline per scope: the first `watch` of a scope takes it, and each later one returns what moved since the last, at once when something already has, else waiting up to `timeout_s` (30 by default, at most an hour). A change between two calls is not lost.
- `resources/subscribe {uri}` pushes `notifications/resources/updated {uri}` whenever a task of the scope changes (and nothing for another scope); `resources/unsubscribe` ends it.

### Where the events come from

From iter's own writes, over a local bus (`iter_core::bus`): datagram unix sockets in a `bus/` folder beside `iter.db`, named `<pid>-<n>.sock`. Each write that can change a task's state publishes the task's id: a row of `tasks`, `sessions` or `session_configs` (`Db::insert`, `update` and `delete`; a transaction publishes when it commits, so a woken reader sees the rows), a run record (`TaskDir::write_run`), the awaiting marker (`set_awaiting`, only when it changes) and the plan (`write_plan`, so `save_plan` and `mark_step`). Publishing never fails the write: with no folder (nobody listens) it does nothing and makes none, and a socket whose process died is removed. A `TaskDir` that is not found through a database (`TaskDir::new`) publishes nothing; neither does a database in memory.

The server binds its listener on the first `watch` or subscription, **before** it takes the baseline, and one thread reads the events: each names a task, and every watched or subscribed scope reads that task again (`observe::refresh`), diffs it (`observe::diff`), wakes the waiting watches and pushes to its subscription. The only wait is the `watch` timeout.

Not pushed: changes made outside iter (a tmux session killed by hand, notes edited by hand). A task whose tmux session goes away does not leave `awaiting` until some iter write names it.

## In the core

- `agent::task`: `create_with` and `edit` (a `TaskChanges` of fields as typed, checked by `TaskChanges::apply` into `InvalidField` errors, written with the tags in one transaction, answered as a `Saved`, a dry run writing nothing), `create`, `retag`, `list` (with `Listed`), `refuse_if_running` and `done`, which return values and print nothing; the CLI (`task new --name`, `task edit --status ...`) prints.
- `TaskDir::read_log` (CLI and web) and `instruction::layers_for` (explicit task or project).
- `bus`: `dir_of`, `publish`, `Listener` (std only).
- `observe`: `Scope`, `Snap`, `snapshot`, `refresh`, `diff`, `Change`.

Tests: `crates/iter-mcp/tests/` (protocol, tools, observing over in-process `serve`, scratch folders and `FakeRunner`), `crates/iter-core/tests/{bus,observe}.rs`, `crates/iter-cli/tests/arch.rs` (the crate's manifest, the feature, the ranks) and `cli.rs` (the binary's standard output is only JSON-RPC). No test touches the real tmux, the real `iter.db` or the real bus; `begin` spawns the running binary, so the tests only queue runs.
