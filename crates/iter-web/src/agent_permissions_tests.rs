//! R1 and R5 of task 245: the project page shows the commands its headless agents may run, and an
//! agent's page shows what that run may and may not do: iter.yaml's `agent.allowed_tools`, the
//! project's `agent_commands` (`Bash(<cmd> *)`) and its instruction's `permission`, labelled
//! "Allowed" and "Denied", each entry `mono`. A subagent run says the session's own permissions
//! apply instead. Task 456: the lists are the ones stored on the run when it began, not today's;
//! a run without them says why.
//!
//! Like `task_state_tests`, each test runs again in a child process whose config folder and
//! database are a scratch folder. The instruction is put in that config folder, the layer every
//! project falls back to.
//! Fails today: there is no `agent_commands`, and neither page shows any of it.

use super::testutil::{isolated_in, ok};
use iter_core::{
    agent::run::RunRecord,
    agent::taskdir,
    config::{config, config_dir},
    db::Db,
    fixtures,
    models::{Project, Task},
};

fn db() -> Db {
    Db::open(config().db_path().expect("a scratch database path")).expect("opens")
}

/// Project `app` with `cargo test` and `npm run build` for its agents: its id.
fn add_project(db: &Db) -> i64 {
    db.insert(&Project {
        agent_commands: vec!["cargo test".into(), "npm run build".into()],
        ..fixtures::project("app")
    })
    .expect("project inserts")
}

/// A finished run 1 of `instruction` on a new task of `project`: the task's id and its folder.
fn add_run(db: &Db, project: i64, instruction: &str, subagent: bool) -> (i64, taskdir::TaskDir) {
    add_run_as(
        db,
        project,
        RunRecord {
            subagent,
            ..fixtures::run(1, instruction)
        },
    )
}

/// `run` on a new task of `project`: the task's id and its folder.
fn add_run_as(db: &Db, project: i64, run: RunRecord) -> (i64, taskdir::TaskDir) {
    let task = db
        .insert(&fixtures::task(project, "Fix it"))
        .expect("task inserts");
    let stored: Task = db.get(task).expect("reads").expect("the task");
    let owner: Project = db.get(project).expect("reads").expect("the project");
    let dir = taskdir::of(db, &owner, &stored).expect("the task folder");
    dir.ensure().expect("the folder is made");
    dir.write_run(&run).expect("the run is written");
    (task, dir)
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
    let (task, dir) = add_run(&db, project, "review", false);
    // what it began with, stored on the run (task 456): the config's list, then the commands
    let mut allowed: Vec<String> = config().agent.allowed_tools.clone();
    allowed.extend(["Bash(cargo test *)".into(), "Bash(npm run build *)".into()]);
    let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
    fixtures::store_permissions(&dir, 1, &allowed, &["WebFetch"]);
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
    let (task, _) = add_run(&db, project, "develop", true);
    let page = ok(&format!("/agent/{task}/1"));
    assert!(page.contains("own permissions apply"), "{page}");
    assert!(mono(&page, "Bash(cargo test *)").is_none(), "{page}");
}

/// R3 of task 456: the page shows the lists the run began with, stored on the run, not what the
/// config, the project and the instruction give today. Fails today: the page recomputes them.
#[test]
fn an_agent_page_shows_the_lists_the_run_began_with() {
    if isolated_in(
        module_path!(),
        "an_agent_page_shows_the_lists_the_run_began_with",
        None,
    ) {
        return;
    }
    let db = db();
    let project = add_project(&db);
    put_instruction("review");
    let (task, dir) = add_run(&db, project, "review", false);
    fixtures::store_permissions(&dir, 1, &["Bash(make old *)"], &["Edit"]);
    let page = ok(&format!("/agent/{task}/1"));
    for entry in ["Bash(make old *)", "Edit"] {
        assert!(mono(&page, entry).is_some(), "{entry} was stored: {page}");
    }
    for entry in ["Bash(cargo test *)", "Bash(git commit *)", "WebFetch"] {
        assert!(mono(&page, entry).is_none(), "{entry} is today's: {page}");
    }
}

/// R4 of task 456: a run with no stored lists shows a note instead of lists: one that began before
/// iter stored them was not recorded; a queued one gets them when it begins. Fails today: both
/// show today's lists.
#[test]
fn a_run_without_stored_lists_says_why() {
    if isolated_in(module_path!(), "a_run_without_stored_lists_says_why", None) {
        return;
    }
    let db = db();
    let project = add_project(&db);
    let (old, _) = add_run(&db, project, "develop", false);
    let page = ok(&format!("/agent/{old}/1"));
    assert!(page.contains("Not recorded for this run."), "{page}");
    assert!(
        !page.contains("Allowed") && !page.contains("Denied"),
        "{page}"
    );
    assert!(mono(&page, "Bash(cargo test *)").is_none(), "{page}");

    let (queued, _) = add_run_as(
        &db,
        project,
        RunRecord {
            status: iter_core::agent::run::Status::Queued,
            ended: None,
            exit_code: None,
            ..fixtures::run(1, "develop")
        },
    );
    let page = ok(&format!("/agent/{queued}/1?tab=prompt"));
    assert!(page.contains("Decided when the run begins."), "{page}");
    assert!(mono(&page, "Bash(cargo test *)").is_none(), "{page}");
}

/// R5 of task 456: the run page reads the lists from the run, never the instruction layers or the
/// config, so a layer that cannot be read cannot fail it. Asserted on the code: the only way
/// `layers_for_task` fails (the organizations lookup) fails the task's folder first, which the
/// page needs anyway, so no page-level failure is reachable. Fails today: `load` calls both.
#[test]
fn the_run_page_does_not_work_out_the_lists() {
    let source = include_str!("pages/agent/agents.rs");
    for call in ["layers_for_task", "for_instruction"] {
        assert!(
            !source.contains(call),
            "the run page still calls `{call}` to show the lists"
        );
    }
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
