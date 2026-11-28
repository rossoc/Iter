//! R9 of task 340: from the graph an agent walks a project to its tasks and reads their state.
//! A project scope (and an organization's, going `down`) holds every task of its projects as an
//! `iter:Task` node with its `rdfs:label`, `iter:in` its project and `iter:status "<state>"`;
//! the ontology declares `iter:status`, and `schema.md` shows how to ask.
//!
//! The API these tests assume: the wiki cannot reach tmux or the runs (`tests/arch/layers.rs`),
//! so the caller hands the states in as `Spec::states: HashMap<i64, TaskState>`; a task the
//! map leaves out shows its stored status. The task node is the one a task scope already
//! makes, `<urn:iter:<project level>.task-<id>>`. Fails today: no `Spec::states`, no task
//! nodes in a project scope, no `iter:status`.

use super::graph::{Answer, Wiki};
use super::ontology::Ontology;
use super::schema;
use super::scope::{Spec, wiki};
use crate::db::Db;
use crate::fixtures;
use crate::models::{Organization, Task, TaskState, TaskStatus};
use std::collections::HashMap;

/// Organization `Acme Corp` with project `App` (no folders on disk: an empty wiki is enough),
/// and its tasks `Idle` (queue), `Busy` (wip), `Shipped` (done); the project `Other` of no
/// organization with `Elsewhere`. Returns the ids of App's tasks in that order.
fn world() -> (Db, [i64; 3]) {
    let db = fixtures::db();
    let org = db
        .insert(&Organization {
            name: "Acme Corp".into(),
            notes_path: "/notes/acme".into(),
            ..Organization::default()
        })
        .expect("org");
    let mut app = fixtures::project("App");
    app.organization_id = Some(org);
    let app = db.insert(&app).expect("project");
    let mut other = fixtures::project("Other");
    other.notes_path = "/notes/other".into();
    let other = db.insert(&other).expect("other");
    let task = |project, name: &str, status| {
        db.insert(&Task {
            status,
            ..fixtures::task(project, name)
        })
        .expect("task")
    };
    let ids = [
        task(app, "Idle", TaskStatus::Queue),
        task(app, "Busy", TaskStatus::Wip),
        task(app, "Shipped", TaskStatus::Done),
    ];
    task(other, "Elsewhere", TaskStatus::Wip);
    (db, ids)
}

fn table(w: &Wiki, sparql: &str) -> Vec<Vec<Option<String>>> {
    match w.query(sparql).expect("the query runs") {
        Answer::Table(t) => t.rows,
        other => panic!("not a table: {other:?}"),
    }
}

fn ask(w: &Wiki, sparql: &str) -> bool {
    match w.query(sparql).expect("the query runs") {
        Answer::Boolean(b) => b,
        other => panic!("not an ASK: {other:?}"),
    }
}

/// `(label, status)` of every task in the graph, sorted.
fn task_statuses(w: &Wiki) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = table(
        w,
        "SELECT ?label ?status WHERE { ?t a iter:Task ; rdfs:label ?label ; iter:status ?status }",
    )
    .into_iter()
    .map(|row| {
        let text = |i: usize| row[i].clone().expect("bound");
        (text(0), text(1))
    })
    .collect();
    rows.sort();
    rows
}

/// A project scope holds each of its tasks with its state: the ones handed in, else the
/// stored status; done tasks too. Another project's tasks are not there.
#[test]
fn a_project_scope_holds_its_tasks_with_their_state() {
    let (db, [idle, busy, _]) = world();
    let spec = Spec {
        project: Some("App".into()),
        states: HashMap::from([(busy, TaskState::Awaiting), (idle, TaskState::Running)]),
        ..Spec::default()
    };
    let w = wiki(&db, &spec).expect("the wiki builds");
    assert_eq!(
        task_statuses(&w),
        [
            ("Busy".to_string(), "awaiting".to_string()),
            ("Idle".into(), "running".into()),
            ("Shipped".into(), "done".into()),
        ]
    );
    // with no states handed in, what is stored
    let plain = wiki(
        &db,
        &Spec {
            project: Some("App".into()),
            ..Spec::default()
        },
    )
    .expect("the wiki builds");
    assert_eq!(
        task_statuses(&plain),
        [
            ("Busy".to_string(), "wip".to_string()),
            ("Idle".into(), "queue".into()),
            ("Shipped".into(), "done".into()),
        ]
    );
}

/// The walk an agent makes: from the project (by its label) to the tasks `iter:in` it, and the
/// task node is the one a task scope makes.
#[test]
fn an_agent_walks_from_the_project_to_its_tasks() {
    let (db, [idle, _, _]) = world();
    let w = wiki(
        &db,
        &Spec {
            project: Some("App".into()),
            states: HashMap::from([(idle, TaskState::Live)]),
            ..Spec::default()
        },
    )
    .expect("the wiki builds");
    let rows = table(
        &w,
        "SELECT ?status WHERE { ?p a iter:Project ; rdfs:label \"App\" . \
         ?t iter:in ?p ; a iter:Task ; rdfs:label \"Idle\" ; iter:status ?status }",
    );
    assert_eq!(rows, [[Some("live".to_string())]]);
    let node = format!("<urn:iter:acme-corp.app.task-{idle}>");
    assert!(
        ask(
            &w,
            &format!("ASK {{ {node} a iter:Task ; iter:in <urn:iter:acme-corp.app> }}")
        ),
        "the task node is {node}"
    );
    // `iter:in` is transitive: the task sits in the organization as well
    assert!(ask(
        &w,
        &format!("ASK {{ {node} iter:in <urn:iter:acme-corp> }}")
    ));
}

/// An organization going down into its projects holds their tasks too, each in its project.
#[test]
fn an_organization_going_down_holds_its_projects_tasks() {
    let (db, [_, busy, _]) = world();
    let w = wiki(
        &db,
        &Spec {
            org: Some("Acme Corp".into()),
            down: true,
            states: HashMap::from([(busy, TaskState::Running)]),
            ..Spec::default()
        },
    )
    .expect("the wiki builds");
    assert_eq!(
        task_statuses(&w),
        [
            ("Busy".to_string(), "running".to_string()),
            ("Idle".into(), "queue".into()),
            ("Shipped".into(), "done".into()),
        ]
    );
    assert!(ask(
        &w,
        "ASK { ?t rdfs:label \"Busy\" ; iter:in ?p . ?p rdfs:label \"App\" ; a iter:Project }"
    ));
}

/// The ontology declares `iter:status` as data, so `check` and an agent know it.
#[test]
fn the_ontology_declares_the_status() {
    let onto = Ontology::load(None).expect("the ontology loads");
    let declared = onto.graph.iter().any(|t| {
        t.subject.to_string() == "<urn:iter:ns:status>"
            && t.object.to_string() == "<http://www.w3.org/2002/07/owl#DatatypeProperty>"
    });
    assert!(declared, "iter:status is an owl:DatatypeProperty");
}

/// `schema.md` (what `iter wiki schema` gives an agent) says how to walk project, tasks and
/// state: one block with a command and a query naming `iter:Task` and `iter:status`, and the
/// states it can answer.
#[test]
fn the_schema_shows_how_to_ask_for_the_tasks_and_their_state() {
    let text = schema::render(&Ontology::load(None).expect("the ontology loads"));
    let blocks: Vec<&str> = text.split("\n\n").collect();
    let example = blocks.iter().find(|b| {
        (b.contains("iter wiki sparql") || b.contains("iter wiki neighbors"))
            && b.contains("iter:status")
            && b.contains("iter:Task")
    });
    assert!(
        example.is_some(),
        "no example walking to the tasks' iter:status in:\n{text}"
    );
    for state in TaskState::ALL {
        assert!(
            text.contains(state.as_str()),
            "the schema does not name the state `{}`",
            state.as_str()
        );
    }
}
