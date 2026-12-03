//! Task 411: the board's matrix quadrants have no names (Do first, Plan, Delegate, Eliminate).
//! Each quadrant's `<h2>` is its number, its important/urgent label and its count; the separate
//! rule paragraph (and the `aria-describedby` to it) goes, one empty line serves all four, and
//! the pick bar and the hidden " at ..." text of "Move here" use the label.
//!
//! Like `task_state_tests`, each test runs again in a child process whose config folder and
//! database are a scratch folder. Fails today: the headings and the pick texts say the names.

use super::testutil::{board_with_a_project, db, get, isolated_in};
use iter_core::{
    fixtures,
    models::{IMPORTANT_TAG, Tag, Task, URGENT_TAG},
};
use topcoat::router::StatusCode;

/// The quadrants in reading order: target word, label.
const QUADRANTS: [(&str, &str); 4] = [
    ("both", "Important, urgent"),
    ("important", "Important, not urgent"),
    ("urgent", "Not important, urgent"),
    ("neither", "Not important, not urgent"),
];

const OLD_NAMES: [&str; 4] = ["Do first", "Plan", "Delegate", "Eliminate"];

fn ok(path: &str) -> String {
    let page = get(path);
    assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    page.body
}

/// A board whose one task is placed in the Important, urgent quadrant: (board, task).
pub(super) fn board_with_a_placed_task() -> (i64, i64) {
    let (board, project) = board_with_a_project("Week", "app", None);
    let db = db();
    let task = db
        .insert(&Task {
            matrix_placed: true,
            ..fixtures::task(project, "Placed task")
        })
        .expect("task inserts");
    let tags: Vec<Tag> = db.list().expect("tags");
    let ids: Vec<i64> = [URGENT_TAG, IMPORTANT_TAG]
        .iter()
        .map(|name| {
            tags.iter()
                .find(|t| t.name == *name)
                .and_then(|t| t.id)
                .unwrap_or_else(|| panic!("the seeded tag {name}"))
        })
        .collect();
    db.set_task_tags(task, &ids).expect("tagged");
    (board, task)
}

/// The element of `page` that opens with `<{tag}` and holds `marker`, up to its closing tag.
fn element<'a>(page: &'a str, tag: &str, marker: &str) -> &'a str {
    let at = page
        .find(marker)
        .unwrap_or_else(|| panic!("{marker} in: {page}"));
    let open = page[..at]
        .rfind(&format!("<{tag}"))
        .unwrap_or_else(|| panic!("the <{tag}> around {marker}"));
    let rest = &page[open..];
    let close = format!("</{tag}>");
    &rest[..rest.find(&close).expect("the element ends") + close.len()]
}

/// R2/R4: each quadrant is a section labelled by its `<h2>`, which reads number, label, count
/// (in that order) and nothing else names it; no rule paragraph described by the section, no
/// old name, and an empty quadrant says "No tasks in this quadrant." (design/04 P9).
#[test]
fn a_quadrant_is_headed_by_its_number_label_and_count() {
    if isolated_in(
        module_path!(),
        "a_quadrant_is_headed_by_its_number_label_and_count",
        None,
    ) {
        return;
    }
    let (board, _) = board_with_a_placed_task();
    let page = ok(&format!("/board/{board}/matrix"));
    for (n, (target, label)) in QUADRANTS.iter().enumerate() {
        let id = format!("id=\"q-{target}\"");
        let section = element(&page, "section", &id);
        assert!(
            section.contains(&format!("aria-labelledby=\"q-{target}\"")),
            "the section is labelled by its heading: {section}"
        );
        assert!(
            !section.contains("aria-describedby"),
            "no rule paragraph describes the section: {section}"
        );
        let heading = element(&page, "h2", &id);
        let number = heading
            .find(&format!(">{}<", n + 1))
            .unwrap_or_else(|| panic!("the number {} in: {heading}", n + 1));
        let named = heading
            .find(label)
            .unwrap_or_else(|| panic!("the label {label} in: {heading}"));
        let count = heading
            .find("class=\"count\"")
            .unwrap_or_else(|| panic!("the count in: {heading}"));
        assert!(
            number < named && named < count,
            "number, label, count in order: {heading}"
        );
        let tasks = if n == 0 { "(1 task)" } else { "(0 tasks)" };
        assert!(heading.contains(tasks), "{tasks} in: {heading}");
        for old in OLD_NAMES {
            assert!(!section.contains(old), "no {old} in: {section}");
        }
        assert_eq!(
            section.matches(label).count(),
            1,
            "the label is said once, in the heading: {section}"
        );
        if n > 0 {
            assert!(
                section.contains("No tasks in this quadrant."),
                "the one empty line: {section}"
            );
        }
    }
    assert!(!page.contains("Nothing to "), "no per-quadrant empty line");
}

/// R3: with a placed task picked, the pick bar says where it is by its label, and each other
/// quadrant's "Move here" says (to a screen reader) where by its label.
#[test]
fn picking_a_placed_task_names_the_quadrants_by_their_label() {
    if isolated_in(
        module_path!(),
        "picking_a_placed_task_names_the_quadrants_by_their_label",
        None,
    ) {
        return;
    }
    let (board, task) = board_with_a_placed_task();
    let page = ok(&format!("/board/{board}/matrix?pick={task}"));
    let bar = element(&page, "p", "id=\"pick-message\"");
    assert!(
        bar.contains("(now Important, urgent)"),
        "the pick bar says the label: {bar}"
    );
    for (target, label) in &QUADRANTS[1..] {
        let section = element(&page, "section", &format!("id=\"q-{target}\""));
        assert!(
            section.contains(&format!(" at {label}")),
            "Move here at {label}: {section}"
        );
    }
    for old in OLD_NAMES {
        assert!(!bar.contains(old), "no {old} in the pick bar: {bar}");
    }
}

/// The class list of the element whose opening tag holds `marker`.
fn classes<'a>(page: &'a str, marker: &str) -> Vec<&'a str> {
    let at = page
        .find(marker)
        .unwrap_or_else(|| panic!("{marker} in: {page}"));
    let open = page[..at].rfind('<').expect("the opening tag");
    let tag = &page[open..open + page[open..].find('>').expect("the tag ends")];
    tag.split_once("class=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or_else(Vec::new, |(list, _)| list.split_whitespace().collect())
}

/// Task 448 R1: each quadrant's `<h2>` reads like the breadcrumb, so it carries the shared
/// `label` recipe (base.css `.label`: --t-label, 600, tracked, uppercase, muted) besides its own
/// `quad-head` layout, and stays an `<h2>` with its id. Fails today: the class is only
/// `quad-head`.
#[test]
fn a_quadrant_heading_is_a_label_like_the_breadcrumb() {
    if isolated_in(
        module_path!(),
        "a_quadrant_heading_is_a_label_like_the_breadcrumb",
        None,
    ) {
        return;
    }
    let (board, _) = board_with_a_placed_task();
    let page = ok(&format!("/board/{board}/matrix"));
    for (target, _) in QUADRANTS {
        let id = format!("id=\"q-{target}\"");
        let heading = element(&page, "h2", &id);
        assert!(heading.starts_with("<h2"), "still an <h2>: {heading}");
        let list = classes(&page, &id);
        for class in ["quad-head", "label"] {
            assert!(
                list.contains(&class),
                "the q-{target} heading has class {class}: {list:?} in {heading}"
            );
        }
        // R3: the number keeps its own --t-small mono size inside the smaller label
        let number = classes(heading, "class=\"quad-num");
        assert!(
            number.contains(&"mono"),
            "the q-{target} number stays mono: {number:?} in {heading}"
        );
    }
    // the reader of class lists finds what it should
    assert_eq!(
        classes("<h2 class=\"a label\" id=\"x\">", "id=\"x\""),
        ["a", "label"]
    );
    assert!(classes("<h2 id=\"x\">", "id=\"x\"").is_empty());
}
