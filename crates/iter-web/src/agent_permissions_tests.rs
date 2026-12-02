//! R1 and R5 of task 245: the project page shows the commands its headless agents may run, and an
//! agent's page shows what that run may and may not do: iter.yaml's `agent.allowed_tools`, the
//! project's `agent_commands` (`Bash(<cmd> *)`) and its instruction's `permission`, labelled
//! "Allowed" and "Denied", each entry `mono`. A subagent run says the session's own permissions
//! apply instead.
//!
//! Like `task_state_tests`, each test runs again in a child process whose config folder and
//! database are a scratch folder. The instruction is put in that config folder, the layer every
//! project falls back to.
//! Fails today: there is no `agent_commands`, and neither page shows any of it.

use super::testutil::{get, isolated_in};
use iter_core::{
    agent::run::{Harness, RunRecord, Status},
    agent::taskdir,
    config::{config, config_dir},
    db::Db,
    fixtures,
    models::{Project, Task},
};
use topcoat::router::StatusCode;

fn db() -> Db {
    Db::open(config().db_path().expect("a scratch database path")).expect("opens")
}

fn ok(path: &str) -> String {
    let page = get(path);
    assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    page.body
}

/// Project `app` with `cargo test` and `npm run build` for its agents: its id.
fn add_project(db: &Db) -> i64 {
    db.insert(&Project {
        agent_commands: vec!["cargo test".into(), "npm run build".into()],
        ..fixtures::project("app")
    })
    .expect("project inserts")
}

/// A finished run `n` of `instruction` on a new task of `project`: the task's id.
fn add_run(db: &Db, project: i64, instruction: &str, subagent: bool) -> i64 {
    let task = db
        .insert(&fixtures::task(project, "Fix it"))
        .expect("task inserts");
    let stored: Task = db.get(task).expect("reads").expect("the task");
    let owner: Project = db.get(project).expect("reads").expect("the project");
    let dir = taskdir::of(db, &owner, &stored).expect("the task folder");
    dir.ensure().expect("the folder is made");
    dir.write_run(&RunRecord {
        n: 1,
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
        instruction: instruction.into(),
        wants_worktree: false,
        status: Status::Done,
        started: "2026-12-01 10:00:00".into(),
        ended: Some("2026-12-01 10:05:00".into()),
        exit_code: Some(0),
        branch: None,
        worktree: None,
        pid: None,
        subagent,
    })
    .expect("the run is written");
    task
}

/// Instruction `name` in the config folder, denying `webfetch`.
fn put_instruction(name: &str) {
    let dir = config_dir()
        .expect("the scratch config folder")
        .join("instructions");
    std::fs::create_dir_all(&dir).expect("instructions folder");
    std::fs::write(
        dir.join(format!("{name}.md")),
        "---\ndescription: Reviews\npermission:\n  webfetch: deny\n---\n\nReview it.\n",
    )
    .expect("instruction written");
}

/// Where `entry` is shown as one whole value inside a `mono` element (its own tag, or the one
/// just around it, as `mono_value`'s `<p class="value mono"><bdi>`).
fn mono(page: &str, entry: &str) -> Option<usize> {
    let shown = format!(">{entry}<");
    page.match_indices(&shown).map(|(at, _)| at).find(|&at| {
        let before = &page[..at];
        let tags: Vec<&str> = before.rsplit('<').take(2).collect();
        tags.iter().any(|tag| {
            tag.split_once("class=\"")
                .and_then(|(_, rest)| rest.split_once('"'))
                .is_some_and(|(class, _)| class.split_whitespace().any(|c| c == "mono"))
        })
    })
}

/// R5: what the run may run (the config's list, then the project's commands) and what its
/// instruction denies.
#[test]
fn an_agent_page_shows_what_the_run_may_and_may_not_run() {
    if isolated_in(
        module_path!(),
        "an_agent_page_shows_what_the_run_may_and_may_not_run",
        None,
    ) {
        return;
    }
    let db = db();
    let project = add_project(&db);
    put_instruction("review");
    let task = add_run(&db, project, "review", false);
    let page = ok(&format!("/agent/{task}/1"));
    assert!(
        page.contains("Allowed") && page.contains("Denied"),
        "{page}"
    );
    for entry in [
        "Bash(git commit *)",
        "Bash(cargo test *)",
        "Bash(npm run build *)",
        "WebFetch",
    ] {
        assert!(mono(&page, entry).is_some(), "{entry}: {page}");
    }
    let allowed = page.find("Allowed").expect("Allowed");
    let denied = page.find("Denied").expect("Denied");
    let webfetch = mono(&page, "WebFetch").expect("WebFetch");
    assert!(
        allowed < denied && denied < webfetch,
        "WebFetch is denied: {page}"
    );
}

/// R5: iter started no process for a subagent: the session's own permissions apply.
#[test]
fn a_subagent_page_says_the_session_decides() {
    if isolated_in(
        module_path!(),
        "a_subagent_page_says_the_session_decides",
        None,
    ) {
        return;
    }
    let db = db();
    let project = add_project(&db);
    let task = add_run(&db, project, "develop", true);
    let page = ok(&format!("/agent/{task}/1"));
    assert!(page.contains("own permissions apply"), "{page}");
    assert!(mono(&page, "Bash(cargo test *)").is_none(), "{page}");
}

/// R1: the project page shows its agents' commands, each a mono value; none set, no row.
#[test]
fn the_project_page_shows_its_agent_commands() {
    if isolated_in(
        module_path!(),
        "the_project_page_shows_its_agent_commands",
        None,
    ) {
        return;
    }
    let db = db();
    let project = add_project(&db);
    let page = ok(&format!("/project/{project}?tab=info"));
    assert!(page.contains("Agent commands"), "{page}");
    for command in ["cargo test", "npm run build"] {
        assert!(mono(&page, command).is_some(), "{command}: {page}");
    }
    let bare = fixtures::add_project(&db, "bare");
    let page = ok(&format!("/project/{bare}?tab=info"));
    assert!(!page.contains("Agent commands"), "{page}");
}
