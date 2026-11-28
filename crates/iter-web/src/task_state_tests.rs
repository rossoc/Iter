//! R6 and R7 of task 340: the web shows the state a task is in now (`TaskState`: Live, Running,
//! Awaiting on top of queue/wip/done) wherever it showed the stored status (the task's Details,
//! the task tables, the board's cards), and the agenda's cards show that state instead of the
//! Urgent/Important chips, keeping the coloured edge.
//!
//! Like `task_note_tests`, each test runs again in a child process whose config folder and
//! database are a scratch folder, and whose tmux has no server (`TMUX_TMPDIR` is the scratch
//! home): nothing is live, so the states come from the runs and the stored status. The project
//! has no notes folder, so a task's folder is the config folder's `tasks/<id>/`.
//! Fails today: the pages show the stored status only, and the cards their priority chips.

use super::toast_tests::{get, isolated_in};
use iter_core::{
    agent::run::{Harness, RunRecord, Status},
    agent::taskdir,
    config::config,
    db::Db,
    fixtures,
    models::{IMPORTANT_TAG, Project, Tag, Task, TaskState, TaskStatus, URGENT_TAG},
};
use std::path::PathBuf;
use topcoat::router::StatusCode;

fn db() -> Db {
    Db::open(config().db_path().expect("a scratch database path")).expect("opens")
}

/// Task `name` of `project`, stored as `status`: its id.
fn add_task(db: &Db, project: i64, name: &str, status: TaskStatus) -> i64 {
    db.insert(&Task {
        status,
        ..fixtures::task(project, name)
    })
    .expect("task inserts")
}

fn folder(db: &Db, task: i64) -> taskdir::TaskDir {
    let task: Task = db.get(task).expect("reads").expect("the task");
    let project: Project = db
        .get(task.project_id)
        .expect("reads")
        .expect("the project");
    let dir = taskdir::of(db, &project, &task).expect("the task folder");
    dir.ensure().expect("the folder is made");
    dir
}

/// An open subagent run on `task`: running until it is closed.
fn start_run(db: &Db, task: i64) {
    folder(db, task)
        .write_run(&RunRecord {
            n: 1,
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
            pid: None,
            subagent: true,
        })
        .expect("the run is written");
}

fn ok(path: &str) -> String {
    let page = get(path);
    assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    page.body
}

/// The status chip of `state`, as `ui/status.rs` draws it.
fn chip(state: TaskState) -> String {
    format!("class=\"status {}\"", state.as_str())
}

/// R7: the Details of a task with a working run say Running, with its label, not the stored
/// status.
#[test]
fn the_task_page_shows_running_for_a_task_with_a_working_run() {
    if isolated_in(
        module_path!(),
        "the_task_page_shows_running_for_a_task_with_a_working_run",
        None,
    ) {
        return;
    }
    let db = db();
    let project = fixtures::add_project(&db, "app");
    let task = add_task(&db, project, "Fix it", TaskStatus::Queue);
    start_run(&db, task);
    let page = ok(&format!("/task/{task}"));
    assert!(page.contains(&chip(TaskState::Running)), "{page}");
    assert!(page.contains(TaskState::Running.label()), "{page}");
    assert!(!page.contains(&chip(TaskState::Queue)), "{page}");
}

/// R1, R7, the hard edge: an `awaiting` marker left with no live session is stale: the page
/// shows the stored status, never Awaiting.
#[test]
fn a_stale_marker_does_not_show_as_awaiting() {
    if isolated_in(
        module_path!(),
        "a_stale_marker_does_not_show_as_awaiting",
        None,
    ) {
        return;
    }
    let db = db();
    let project = fixtures::add_project(&db, "app");
    let task = add_task(&db, project, "Fix it", TaskStatus::Wip);
    std::fs::write(folder(&db, task).root().join("awaiting"), "").expect("the marker");
    let page = ok(&format!("/task/{task}"));
    assert!(!page.contains(&chip(TaskState::Awaiting)), "{page}");
    assert!(page.contains(&chip(TaskState::Wip)), "{page}");
}

/// R7: the project's task table shows each task's state now.
#[test]
fn the_task_table_shows_the_state_now() {
    if isolated_in(module_path!(), "the_task_table_shows_the_state_now", None) {
        return;
    }
    let db = db();
    let project = fixtures::add_project(&db, "app");
    let busy = add_task(&db, project, "Busy one", TaskStatus::Queue);
    add_task(&db, project, "Idle one", TaskStatus::Queue);
    start_run(&db, busy);
    let page = ok(&format!("/project/{project}?tab=tasks"));
    let row = |name: &str| {
        let at = page
            .find(name)
            .unwrap_or_else(|| panic!("{name} in the table: {page}"));
        let rest = &page[at..];
        &rest[..rest.find("</tr>").unwrap_or(rest.len())]
    };
    assert!(
        row("Busy one").contains(&chip(TaskState::Running)),
        "{}",
        row("Busy one")
    );
    assert!(
        row("Idle one").contains(&chip(TaskState::Queue)),
        "{}",
        row("Idle one")
    );
}

/// The `<article>` of the card of task `id` in `page`.
fn card(page: &str, id: i64) -> &str {
    let start = page
        .find(&format!("id=\"card-{id}\""))
        .unwrap_or_else(|| panic!("the card of task {id} in: {page}"));
    let open = page[..start]
        .rfind("<article")
        .expect("the card's <article>");
    let rest = &page[open..];
    &rest[..rest.find("</article>").expect("the card ends")]
}

/// R6: on the board's agenda a card shows no Urgent/Important chip but keeps its coloured edge,
/// and shows a status chip for every state but Queue; a done task is not there.
#[test]
fn agenda_cards_show_the_state_not_the_priority_chips() {
    if isolated_in(
        module_path!(),
        "agenda_cards_show_the_state_not_the_priority_chips",
        None,
    ) {
        return;
    }
    let db = db();
    let board = db.insert(&fixtures::board("Week")).expect("board inserts");
    let project = db
        .insert(&Project {
            board_id: Some(board),
            ..fixtures::project("app")
        })
        .expect("project inserts");
    let flagged = add_task(&db, project, "Flagged task", TaskStatus::Queue);
    let wip = add_task(&db, project, "Started task", TaskStatus::Wip);
    let running = add_task(&db, project, "Agent task", TaskStatus::Queue);
    add_task(&db, project, "Finished task", TaskStatus::Done);
    let tags: Vec<Tag> = db.list().expect("tags");
    let id_of = |name: &str| {
        tags.iter()
            .find(|t| t.name == name)
            .and_then(|t| t.id)
            .unwrap_or_else(|| panic!("the seeded tag {name}"))
    };
    db.set_task_tags(flagged, &[id_of(URGENT_TAG), id_of(IMPORTANT_TAG)])
        .expect("tagged");
    db.set_task_tags(running, &[id_of(URGENT_TAG)])
        .expect("tagged");
    start_run(&db, running);

    let page = ok(&format!("/board/{board}"));
    assert!(!page.contains("tcard-prio"), "no priority chip: {page}");
    assert!(
        !page.contains("Finished task"),
        "a done task is not on the board"
    );

    let flagged = card(&page, flagged);
    assert!(
        flagged.contains("edge edge-both"),
        "the edge stays: {flagged}"
    );
    assert!(
        !flagged.contains("class=\"status"),
        "a queued task has no chip: {flagged}"
    );
    for word in ["Urgent", "Important"] {
        assert!(!flagged.contains(word), "no {word} chip: {flagged}");
    }

    let wip = card(&page, wip);
    assert!(wip.contains(&chip(TaskState::Wip)), "{wip}");

    let running = card(&page, running);
    assert!(
        running.contains("edge edge-urgent"),
        "the edge stays: {running}"
    );
    assert!(running.contains(&chip(TaskState::Running)), "{running}");
    assert!(running.contains(TaskState::Running.label()), "{running}");
}

fn source(path: &str) -> String {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(path);
    std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}

/// R7: each new state has its own class with a rule in `status.css` (Live, Running, Awaiting
/// look different from each other), and `ui/status.rs` gives each a class of its own.
#[test]
fn every_new_state_has_its_class_and_rule() {
    let css = source("ui/status.css");
    let rs = source("ui/status.rs");
    let mut rules = Vec::new();
    for state in [TaskState::Live, TaskState::Running, TaskState::Awaiting] {
        let selector = format!(".status.{}", state.as_str());
        let at = css
            .find(&format!("{selector}{{"))
            .or_else(|| css.find(&format!("{selector} {{")))
            .unwrap_or_else(|| panic!("no rule for {selector} in status.css:\n{css}"));
        let body = &css[at..];
        let body = &body[body.find('{').expect("{") + 1..body.find('}').expect("}")];
        assert!(!body.trim().is_empty(), "{selector} sets nothing");
        rules.push(body.trim().to_string());
        assert!(
            rs.contains(&format!("\"status {}\"", state.as_str())),
            "ui/status.rs gives {state:?} no class of its own"
        );
    }
    let mut unique = rules.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        rules.len(),
        "two states look the same: {rules:?}"
    );
    assert!(rs.contains("TaskState"), "status_icon takes a TaskState");
}
