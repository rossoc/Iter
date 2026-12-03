//! Task 181, round 2: the structure every page shares, read from the HTML the real `router()`
//! renders (R7), and the report and the list pages on odd input and on an empty database (R10).
//!
//! Each test runs again in a child process whose config folder and database are a scratch folder
//! (`testutil::isolated_in`); one child per requirement, the pages checked inside it. The HTML is
//! read with a string scan (`Html`), no parser crate.

use super::testutil::{Answer, Html, board_with_a_project, db, get, isolated_in, org, post};
use iter_core::{
    fixtures,
    models::{Tag, Task},
};
use topcoat::router::StatusCode;

/// One organization with a project on a board, a tagged task with a closed session: (org, board,
/// project, task).
fn filled_world() -> (i64, i64, i64, i64) {
    let org = org("Acme");
    let (board, project) = board_with_a_project("Week", "app", Some(org));
    let db = db();
    let task = db
        .insert(&Task {
            description: "Some *words*.".into(),
            ..fixtures::task(project, "Ship")
        })
        .expect("task inserts");
    let tag = db
        .insert(&Tag {
            name: "web".into(),
            color: "#3b82f6".into(),
            ..Tag::template()
        })
        .expect("tag inserts");
    db.set_task_tags(task, &[tag]).expect("tagged");
    fixtures::add_session(
        &db,
        task,
        fixtures::dt("2026-09-28 09:00"),
        Some(fixtures::dt("2026-09-28 10:30")),
    );
    (org, board, project, task)
}

/// R7: every GET page (and the 404 page) has one `<h1>`, `main#main`, a skip link to it,
/// `<html lang>`, a label for every control and at most one current tab per tab list.
#[test]
fn every_page_has_one_h1_a_main_a_skip_link_and_labelled_controls() {
    if isolated_in(
        module_path!(),
        "every_page_has_one_h1_a_main_a_skip_link_and_labelled_controls",
        None,
    ) {
        return;
    }
    let (org, board, project, task) = filled_world();
    let (o, b, p, t) = (
        format!("/org/{org}"),
        format!("/board/{board}"),
        format!("/project/{project}"),
        format!("/task/{task}"),
    );
    let pages = [
        "/".to_string(),
        "/projects".into(),
        "/boards".into(),
        "/settings".into(),
        "/agents".into(),
        "/instructions".into(),
        b.clone(),
        format!("{b}/matrix"),
        format!("{b}/info"),
        format!("{b}/info?new=project"),
        format!("{b}/edit"),
        o.clone(),
        format!("{o}?tab=info"),
        format!("{o}?tab=projects"),
        format!("{o}?tab=tasks&q=is%3Aopen"),
        format!("{o}?tab=notes"),
        format!("{o}?tab=report"),
        format!("{o}?tab=tasks&new=task"),
        format!("{o}?tab=projects&new=project"),
        format!("{o}/edit"),
        p.clone(),
        format!("{p}?tab=info"),
        format!("{p}?tab=tasks&q=is%3Aopen"),
        format!("{p}?tab=notes"),
        format!("{p}?tab=wiki"),
        format!("{p}/edit"),
        format!("{p}?tab=tasks&new=task"),
        t.clone(),
        format!("{t}?tab=sessions"),
        format!("{t}?tab=notes"),
        format!("{t}?tab=agent"),
        format!("{t}/edit"),
    ];
    let mut wrong = Vec::new();
    for path in &pages {
        let page = get(path);
        if page.status != StatusCode::OK {
            wrong.push(format!("{path}: {} {}", page.status, page.body));
            continue;
        }
        for problem in Html(&page.body).problems() {
            wrong.push(format!("{path}: {problem}"));
        }
    }
    let missing = get("/nope");
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    for problem in Html(&missing.body).problems() {
        wrong.push(format!("/nope (404): {problem}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// R7: a refused edit page names its error in a notice that links to the field, and the field
/// says it is invalid.
#[test]
fn a_refused_edit_links_its_error_to_the_field() {
    if isolated_in(
        module_path!(),
        "a_refused_edit_links_its_error_to_the_field",
        None,
    ) {
        return;
    }
    let (org, _, project, task) = filled_world();
    for path in [
        format!("/org/{org}/edit"),
        format!("/project/{project}/edit"),
        format!("/task/{task}/edit"),
    ] {
        let form = get(&path);
        assert_ok(&form, &path);
        let page = post(
            &path,
            &Html(&form.body).filled_with(&path, "name", "  "),
            "navigate",
            None,
        );
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
        let html = Html(&page.body);
        assert!(
            page.body.contains("id=\"form-error\"") && page.body.contains("href=\"#f-name\""),
            "{path}: the error notice links to the name field: {}",
            page.body
        );
        let name = html
            .tags("input")
            .into_iter()
            .find(|(_, t)| Html::attr(t, "id") == Some("f-name"))
            .unwrap_or_else(|| panic!("{path}: the name field"));
        assert_eq!(
            Html::attr(name.1, "aria-invalid"),
            Some("true"),
            "{path}: {}",
            name.1
        );
        assert!(html.problems().is_empty(), "{path}: {:?}", html.problems());
    }
}

/// The scan finds a missing label, a second `<h1>`, a missing skip link, two current tabs, a
/// `<title>` in the body (F7, task 440) and a doubled document shell, so a page that passes
/// above passes for a reason.
#[test]
fn the_scan_sees_what_it_checks() {
    let good = "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>T</title>\
        </head><body><a href=\"#main\">Skip</a><header></header><main id=\"main\"><h1>T</h1>\
        <label for=\"f-a\">A</label><input id=\"f-a\" name=\"a\">\
        <label>B <select name=\"b\"></select></label>\
        <textarea aria-label=\"C\"></textarea><input type=\"hidden\" name=\"h\">\
        <nav><a aria-current=\"page\">x</a></nav></main></body></html>";
    assert_eq!(Html(good).problems(), Vec::<String>::new());
    let bad = "<html><head></head><body><title>T</title><main><h1>T</h1><h1>U</h1>\
        <label>A</label><input id=\"x\" name=\"a\">\
        <nav><a aria-current=\"page\">x</a><a aria-current=\"page\">y</a></nav></main>\
        <html><head></head><body></body></html></body></html>";
    let found = Html(bad).problems();
    for wanted in [
        "2 <h1>",
        "main#main",
        "skip link",
        "lang",
        "unlabelled <input",
        "two aria-current",
        "<title> outside <head>",
        "2 <html>",
        "2 <head>",
        "2 <body>",
    ] {
        assert!(
            found.iter().any(|p| p.contains(wanted)),
            "{wanted} in {found:?}"
        );
    }
}

fn assert_ok(page: &Answer, what: &str) {
    assert_eq!(page.status, StatusCode::OK, "{what}: {}", page.body);
}

/// R10: the report on a bad period shows the last 7 days and says why (pinned: a page, not a
/// 400); the lists, the settings and a board's info render on an empty database and a filled one.
#[test]
fn the_report_and_the_lists_never_fail_on_odd_input() {
    if isolated_in(
        module_path!(),
        "the_report_and_the_lists_never_fail_on_odd_input",
        None,
    ) {
        return;
    }
    for path in ["/projects", "/boards", "/settings", "/"] {
        assert_ok(&get(path), &format!("{path} on an empty database"));
    }
    let empty_board = db()
        .insert(&fixtures::board("Empty"))
        .expect("board inserts");
    assert_ok(
        &get(&format!("/board/{empty_board}/info")),
        "the info of an empty board",
    );

    let (org, board, _, _) = filled_world();
    for path in [
        "/projects".to_string(),
        "/boards".into(),
        "/settings".into(),
        format!("/board/{board}/info"),
        format!("/org/{org}"),
    ] {
        assert_ok(&get(&path), &format!("{path} on a filled database"));
    }
    let report = |query: &str| get(&format!("/org/{org}?tab=report{query}"));
    for (query, why) in [
        ("&from=nope&to=2026-09-30", "Dates are YYYY-MM-DD"),
        ("&from=2026-09-01&to=nope", "Dates are YYYY-MM-DD"),
        ("&from=2026-10-01&to=2026-09-01", "is after"),
        ("&from=2026-13-40&to=", "Dates are YYYY-MM-DD"),
    ] {
        let page = report(query);
        assert_ok(&page, query);
        assert!(
            page.body.contains(why) && page.body.contains("showing the last 7 days"),
            "{query}: the default range, said: {}",
            page.body
        );
    }
    for query in ["&from=&to=", "&from=", "&to=2026-09-30", "&from=%20&to=%20"] {
        let page = report(query);
        assert_ok(&page, query);
        assert!(
            !page.body.contains("showing the last 7 days"),
            "{query} is a period of its own, not an error"
        );
    }
}
