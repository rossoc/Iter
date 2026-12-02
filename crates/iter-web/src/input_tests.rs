//! Task 181, round 2 (R8): odd input. The task search on unicode and an unclosed quote, a search
//! value with URL marks that comes back to the box as typed, and a name of spaces refused by
//! every form that names an organization, a project or a task.
//!
//! `url.rs` and `pages/site/folders.rs` hold the rest of R8 (their own units).

use super::testutil::{Html, db, get, isolated_in, post};
use iter_core::{
    fixtures,
    front::query::TaskQuery,
    models::{Organization, Project, Settings, Task},
};
use topcoat::router::StatusCode;

fn named(name: &str) -> Task {
    Task {
        id: Some(1),
        ..fixtures::task(1, name)
    }
}

/// An unclosed quote takes the rest of the box as one word; an emoji and an accented tag are
/// words like any other, and a tag matches whatever its case (`É` is `é`).
#[test]
fn the_task_search_takes_unicode_and_an_unclosed_quote() {
    let task = named("Fix the 🔥 alarm");
    let tags = ["Été".to_string(), "🐛".to_string()];
    let holds = |q: &str| TaskQuery::parse(q).matches(&task, "app", &tags);
    for q in [
        "\"the 🔥",
        "\"the 🔥 alarm",
        "🔥",
        "tag:été",
        "tag:ÉTÉ",
        "tag:🐛",
        "-tag:é",
        "",
        "\"",
        "-",
    ] {
        assert!(holds(q), "{q:?} keeps the task");
    }
    for q in ["\"the alarm", "tag:ete", "tag:🔥", "-🔥", "\"fix 🐛"] {
        assert!(!holds(q), "{q:?} drops the task");
    }
}

/// A search value with `#`, `?`, `%`, `+`, a space, `&` and unicode, put in a tasks-tab link by
/// `url::tasks_list_url`, comes back in the box as it was typed.
#[test]
fn a_search_value_with_url_marks_round_trips() {
    if isolated_in(
        module_path!(),
        "a_search_value_with_url_marks_round_trips",
        None,
    ) {
        return;
    }
    let org = db()
        .insert(&Organization {
            name: "Acme".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("org inserts");
    // the search box is shown over a list that has tasks
    let project = db()
        .insert(&Project {
            organization_id: Some(org),
            ..fixtures::project("app")
        })
        .expect("project inserts");
    fixtures::add_task(&db(), project, "Ship");
    let base = format!("/org/{org}");
    for typed in [
        "a#b",
        "why?",
        "100%",
        "c++",
        "two words",
        "x&y=z",
        "été 🔥",
        "%41",
    ] {
        let link = crate::url::tasks_list_url(&base, Some(typed));
        let page = get(&link);
        assert_eq!(page.status, StatusCode::OK, "{link}: {}", page.body);
        let box_value = Html(&page.body)
            .tags("input")
            .into_iter()
            .find(|(_, t)| Html::attr(t, "name") == Some("q"))
            .and_then(|(_, t)| Html::attr(t, "value"))
            .unwrap_or_else(|| panic!("{link}: a search box"));
        let shown = box_value.replace("&amp;", "&").replace("&quot;", "\"");
        assert_eq!(shown, typed, "{link}");
    }
}

/// A name of spaces is refused by the forms that create a project (on an organization and on a
/// board) and a task (on an organization and on a project): the pop-up comes back with the error
/// about the name, and nothing is stored. The edit forms are `structure_tests`.
#[test]
fn a_name_of_spaces_is_refused() {
    if isolated_in(module_path!(), "a_name_of_spaces_is_refused", None) {
        return;
    }
    let db = db();
    let org = db
        .insert(&Organization {
            name: "Acme".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("org inserts");
    let board = db.insert(&fixtures::board("Week")).expect("board inserts");
    let project = db
        .insert(&Project {
            organization_id: Some(org),
            board_id: Some(board),
            ..fixtures::project("app")
        })
        .expect("project inserts");
    let forms = [
        (
            format!("/org/{org}?tab=projects&new=project"),
            format!("/org/{org}/project/quick"),
        ),
        (
            format!("/board/{board}/info?new=project"),
            format!("/board/{board}/project/quick"),
        ),
        (
            format!("/org/{org}?tab=tasks&new=task"),
            "/task/new".to_string(),
        ),
        (
            format!("/project/{project}?tab=tasks&new=task"),
            "/task/new".to_string(),
        ),
    ];
    for name in ["   ", "\t", "\u{a0}\u{3000}"] {
        for (page, action) in &forms {
            let form = get(page);
            assert_eq!(form.status, StatusCode::OK, "{page}: {}", form.body);
            let body = Html(&form.body).filled_with(action, "name", name);
            let answer = post(action, &body, "navigate", Some(page));
            assert_eq!(
                answer.status,
                StatusCode::OK,
                "{action} with {name:?} ({body}): {}",
                answer.body
            );
            assert!(
                answer.body.contains("href=\"#f-name\""),
                "{action} with {name:?}: the error is about the name: {}",
                answer.body
            );
        }
    }
    let projects = db.projects_in::<Organization>(org).expect("projects");
    assert_eq!(projects.len(), 1, "no project of spaces was stored");
    let tasks = db.tasks_in::<Organization>(org).expect("tasks");
    assert!(
        tasks.is_empty(),
        "no task of spaces was stored: {}",
        tasks.len()
    );
}
