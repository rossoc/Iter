//! Task 174: the field groups the edit pages and the pop-ups share (Name and Description, Base
//! path) and the schedule hints, which come from iter-core's one wording.
//!
//! Like `modal_tests`, each page test runs again in a child process whose config folder and
//! database are a scratch folder, so the user's own are never read or written.

use super::testutil::{get, isolated_in};
use crate::{
    forms::ProjectForm,
    ui::field_ids::{field_id, hint_id},
};
use iter_core::{
    config::config,
    db::Db,
    fixtures,
    models::{Organization, Settings, duration_hint, start_time_hint},
};

/// A scratch database with organization 1, its project 1 and that project's task 1.
fn seed() {
    let db = Db::open(config().db_path().expect("a scratch database path")).expect("opens");
    let org = db
        .insert(&Organization {
            name: "acme".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("organization inserts");
    assert_eq!(org, 1);
    assert_eq!(fixtures::add_project(&db, "app"), 1);
    assert_eq!(fixtures::add_task(&db, 1, "Fix it"), 1);
}

fn page(path: &str) -> String {
    let page = get(path);
    assert_eq!(page.status.as_u16(), 200, "{path}: {}", page.body);
    page.body
}

/// `text` as it is written into a text node.
fn as_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The hint text of field `name` on `page`.
fn hint_of<'a>(page: &'a str, name: &str) -> &'a str {
    let open = format!(r#"id="{}">"#, hint_id(&field_id(name)));
    let start = page
        .find(&open)
        .unwrap_or_else(|| panic!("a hint for {name} in:\n{page}"))
        + open.len();
    let end = page[start..].find("</p>").expect("the hint closes");
    &page[start..start + end]
}

/// R7: the project's edit page and the New project pop-up show one Base path field: the same
/// hint and the Choose folder button.
#[test]
fn the_base_path_field_is_the_same_on_the_edit_page_and_the_pop_up() {
    let name = "the_base_path_field_is_the_same_on_the_edit_page_and_the_pop_up";
    if isolated_in(module_path!(), name, None) {
        return;
    }
    seed();
    let edit = page("/project/1/edit");
    let modal = page("/org/1?tab=projects&new=project");
    let base = ProjectForm::BASE_PATH;
    assert!(!hint_of(&edit, base).is_empty());
    assert_eq!(hint_of(&edit, base), hint_of(&modal, base));
    let button = format!(r#"data-path-pick="{}""#, field_id(base));
    for (which, html) in [("edit page", &edit), ("pop-up", &modal)] {
        assert!(html.contains(&button), "the folder button on the {which}");
    }
}

/// R6: the task's edit page hints start time and duration in the core's wording (the New task
/// pop-up asks neither since task 179, design/04 P6).
#[test]
fn the_schedule_hints_are_the_core_wording() {
    let name = "the_schedule_hints_are_the_core_wording";
    if isolated_in(module_path!(), name, None) {
        return;
    }
    seed();
    for path in ["/task/1/edit"] {
        let html = page(path);
        for hint in [start_time_hint(), duration_hint()] {
            assert!(html.contains(&as_text(&hint)), "{hint} on {path}");
        }
    }
}

/// R7: Name and Description are one component, which the edit and create skeleton and both
/// pop-ups use; none of them lays the two fields out itself any more.
#[test]
fn name_and_description_are_one_component() {
    for (file, source, uses) in [
        ("parts/edit_page.rs", include_str!("parts/edit_page.rs"), 1),
        ("parts/create.rs", include_str!("parts/create.rs"), 2),
    ] {
        assert_eq!(
            source.matches("name_and_description(").count(),
            uses,
            "{file} uses the shared group"
        );
        assert!(
            !source.contains("textarea(name: DESCRIPTION"),
            "{file} lays out Description itself"
        );
    }
}
