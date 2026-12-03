//! R2/R3 of task 245: what a headless run may and may not do, worked out in one place from
//! iter.yaml's `agent.allowed_tools`, the project's `agent_commands` and the instruction's
//! `permission` front matter (opencode style, read for Claude).
//!
//! The API these tests assume: `agent::permissions::effective(defaults: &[String], project:
//! &Project, front: &Front) -> Permissions`, with `Permissions { allowed: Vec<String>,
//! disallowed: Vec<String> }` (`Debug`, `PartialEq`); `Project::agent_commands: Vec<String>`.
//! Fails today: there is no `agent::permissions` and no `agent_commands`.

use crate::agent::instruction::{Front, parse_front};
use crate::agent::permissions::{Permissions, effective};
use crate::fixtures;
use crate::models::Project;

fn defaults() -> Vec<String> {
    ["Bash(iter note *)", "Bash(git status *)"]
        .map(String::from)
        .to_vec()
}

fn project(commands: &[&str]) -> Project {
    Project {
        agent_commands: commands.iter().map(|c| c.to_string()).collect(),
        ..fixtures::project("app")
    }
}

/// The front matter of an instruction whose `permission` is `yaml` (indented under the key).
fn front(permission: &str) -> Front {
    let indented: String = permission.lines().map(|l| format!("  {l}\n")).collect();
    parse_front(&format!("permission:\n{indented}")).expect("front matter reads")
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The harness `args` of a run whose project has the command `cargo test` and whose instruction
/// says `webfetch: deny`: `--allowedTools` lists the config's list, then `Bash(cargo test *)`;
/// `--disallowedTools` names `WebFetch`. Shared by the solve and ingest tests (R4 of task 245).
pub(crate) fn assert_cargo_test_allowed_and_webfetch_denied(args: &[String]) {
    let at = args
        .iter()
        .position(|a| a == "--allowedTools")
        .expect("allowed");
    let config = &crate::config::config().agent.allowed_tools;
    assert_eq!(
        args[at + 1..at + 1 + config.len()],
        config[..],
        "the config's list first: {args:?}"
    );
    assert_eq!(
        args[at + 1 + config.len()],
        "Bash(cargo test *)",
        "{args:?}"
    );
    assert!(
        args.windows(2)
            .any(|w| w == ["--disallowedTools", "WebFetch"]),
        "{args:?}"
    );
}

#[test]
fn with_nothing_said_a_run_gets_the_config_list_and_nothing_denied() {
    let got = effective(&defaults(), &project(&[]), &Front::default());
    assert_eq!(
        got,
        Permissions {
            allowed: defaults(),
            disallowed: vec![],
        }
    );
}

/// R1/R2: each project command is a prefix, allowed with any arguments, after the config's.
#[test]
fn the_project_commands_follow_the_config_list_as_bash_prefixes() {
    let got = effective(
        &defaults(),
        &project(&["cargo test", "npm run build"]),
        &Front::default(),
    );
    assert_eq!(
        got.allowed,
        strings(&[
            "Bash(iter note *)",
            "Bash(git status *)",
            "Bash(cargo test *)",
            "Bash(npm run build *)",
        ])
    );
    assert!(got.disallowed.is_empty(), "{got:?}");
}

/// R2: order kept, the first of two equal entries stays.
#[test]
fn duplicates_are_dropped_and_the_order_kept() {
    let config = strings(&["Bash(cargo test *)", "Bash(git status *)"]);
    let got = effective(
        &config,
        &project(&["cargo test", "cargo build", "cargo test"]),
        &front("webfetch: allow\nbash:\n  \"cargo build *\": allow"),
    );
    assert_eq!(
        got.allowed,
        strings(&[
            "Bash(cargo test *)",
            "Bash(git status *)",
            "Bash(cargo build *)",
            "WebFetch",
        ])
    );
}

/// R3: `bash: allow` lets the agent run any command.
#[test]
fn bash_allow_allows_every_command() {
    let got = effective(
        &defaults(),
        &project(&["cargo test"]),
        &front("bash: allow"),
    );
    assert!(got.allowed.contains(&"Bash".to_string()), "{got:?}");
    assert!(got.disallowed.is_empty(), "{got:?}");
}

/// R3: `bash: deny` takes every command away, the config's and the project's too.
#[test]
fn bash_deny_drops_every_bash_entry_and_denies_bash() {
    let config = strings(&["Bash(git status *)", "Read"]);
    let got = effective(&config, &project(&["cargo test"]), &front("bash: deny"));
    assert_eq!(
        got,
        Permissions {
            allowed: strings(&["Read"]),
            disallowed: strings(&["Bash"]),
        }
    );
}

/// R3: a map of patterns allows and denies each one.
#[test]
fn a_bash_pattern_map_allows_and_denies_each_pattern() {
    let got = effective(
        &defaults(),
        &project(&[]),
        &front("bash:\n  \"make *\": allow\n  \"git push*\": deny\n  \"rm *\": ask"),
    );
    assert_eq!(
        got,
        Permissions {
            allowed: strings(&["Bash(iter note *)", "Bash(git status *)", "Bash(make *)"]),
            disallowed: strings(&["Bash(git push*)"]),
        }
    );
}

/// R3: edits are already accepted (`acceptEdits`); denying them denies every editing tool.
#[test]
fn edit_deny_denies_the_editing_tools_and_edit_allow_adds_nothing() {
    let denied = effective(&defaults(), &project(&[]), &front("edit: deny"));
    assert_eq!(
        denied,
        Permissions {
            allowed: defaults(),
            disallowed: strings(&["Edit", "Write", "NotebookEdit"]),
        }
    );
    let allowed = effective(&defaults(), &project(&[]), &front("edit: allow"));
    assert_eq!(
        allowed,
        effective(&defaults(), &project(&[]), &Front::default())
    );
}

#[test]
fn webfetch_is_allowed_or_denied() {
    let allowed = effective(&defaults(), &project(&[]), &front("webfetch: allow"));
    assert_eq!(allowed.allowed.last().map(String::as_str), Some("WebFetch"));
    assert!(allowed.disallowed.is_empty(), "{allowed:?}");

    let denied = effective(&defaults(), &project(&[]), &front("webfetch: deny"));
    assert_eq!(denied.allowed, defaults());
    assert_eq!(denied.disallowed, strings(&["WebFetch"]));
}

/// R3: nobody can approve in a headless run, so `ask` adds nothing; nor do keys and values iter
/// does not know.
#[test]
fn ask_and_what_is_unknown_add_nothing() {
    let bare = effective(&defaults(), &project(&["cargo test"]), &Front::default());
    for permission in [
        "bash: ask",
        "edit: ask\nwebfetch: ask",
        "doom_loop: deny\nexternal_directory: allow",
        "bash: maybe\nwebfetch: sometimes",
    ] {
        assert_eq!(
            effective(&defaults(), &project(&["cargo test"]), &front(permission)),
            bare,
            "{permission}"
        );
    }
}
