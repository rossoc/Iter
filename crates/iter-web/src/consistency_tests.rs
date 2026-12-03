//! Task 179, phase B: the consistency rules P1-P15 of `design/04` section 3 (approved
//! 2026-12-02), read from the HTML, CSS and script the real `router()` serves. One test per
//! requirement B1-B11 of the plan; each fails today because the markup or copy is the old one.
//!
//! Like every router test, a test runs again in a child process whose config folder, `$HOME` and
//! database are a scratch folder (`testutil::isolated_in`) and seeds the store the screenshots
//! use (`shots_tests::seed`). The HTML is read with a plain string scan.

use super::{
    shots_tests::{DAY, PERIOD, Store, seed},
    testutil::{Answer, Html, board_with_a_project, db, get, isolated_in, org, post, sources},
};
use iter_core::{
    agent::taskdir,
    config::config,
    fixtures,
    models::{Configured, Organization, Project, Settings, Task, TaskLabel},
};
use std::path::PathBuf;
use topcoat::router::StatusCode;

// ---------------------------------------------------------------- the scan

fn ok(path: &str) -> String {
    let page = get(path);
    assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    page.body
}

/// The seeded store of the screenshots, in the child's scratch home.
fn seeded() -> Store {
    let home = PathBuf::from(std::env::var_os("HOME").expect("the scratch home"));
    seed(&home)
}

/// The element opening at `at` (a `<name ...>` tag), up to its matching close tag.
fn element<'a>(html: &'a str, at: usize, name: &str) -> &'a str {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut depth = 0usize;
    let mut i = at;
    while i < html.len() {
        let rest = &html[i..];
        if rest.starts_with(&close) {
            depth -= 1;
            if depth == 0 {
                return &html[at..i + close.len()];
            }
            i += close.len();
        } else if rest.starts_with(&open)
            && rest[open.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace() || c == '>')
        {
            depth += 1;
            i += open.len();
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    &html[at..]
}

/// The first `<name>` element whose opening tag holds `marker`.
fn first<'a>(html: &'a str, name: &str, marker: &str) -> Option<&'a str> {
    Html(html)
        .tags(name)
        .into_iter()
        .find(|(_, tag)| tag.contains(marker))
        .map(|(at, _)| element(html, at, name))
}

/// The text of a fragment: its tags dropped, the entities topcoat writes decoded, the spaces
/// collapsed.
fn text(fragment: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in fragment.chars() {
        match c {
            '<' => inside = true,
            '>' => {
                inside = false;
                out.push(' ');
            }
            c if !inside => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&amp;", "&")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescape(href: &str) -> String {
    href.replace("&amp;", "&")
}

struct TabLink {
    label: String,
    href: String,
    current: bool,
}

/// The page's section tabs (`ui/tabs.rs`): each label without its count badge.
fn tab_row(html: &str) -> Vec<TabLink> {
    let Some(nav) = first(html, "nav", "class=\"tabs\"") else {
        return Vec::new();
    };
    Html(nav)
        .tags("a")
        .into_iter()
        .map(|(at, tag)| {
            let link = element(nav, at, "a");
            let inner = &link[tag.len()..];
            let label = inner.split("<span class=\"count\"").next().unwrap_or("");
            TabLink {
                label: text(label),
                href: unescape(Html::attr(tag, "href").unwrap_or("")),
                current: Html::attr(tag, "aria-current").is_some(),
            }
        })
        .collect()
}

fn labels(tabs: &[TabLink]) -> Vec<&str> {
    tabs.iter().map(|t| t.label.as_str()).collect()
}

fn current(tabs: &[TabLink]) -> Vec<&str> {
    tabs.iter()
        .filter(|t| t.current)
        .map(|t| t.label.as_str())
        .collect()
}

/// What the page header shows above its `<h1>`: `None` for nothing, else the eyebrow's text or
/// the crumbs, one entry each.
fn above_h1(html: &str) -> Option<Vec<String>> {
    let head = first(html, "div", "class=\"head\"")?;
    let before = &head[..head.find("<h1").unwrap_or(head.len())];
    if let Some(nav) = first(before, "nav", "class=\"crumbs\"") {
        return Some(
            Html(nav)
                .tags("li")
                .into_iter()
                .map(|(at, _)| text(element(nav, at, "li")))
                .collect(),
        );
    }
    let eyebrow = text(before);
    (!eyebrow.is_empty()).then(|| vec![eyebrow])
}

/// The pop-up's box (`ui/modal.rs`).
fn modal_box(html: &str) -> &str {
    first(html, "section", "class=\"modal-box\"").unwrap_or_else(|| panic!("a pop-up: {html}"))
}

/// The names of the controls a person fills in: not hidden, not a button.
fn filled_names(fragment: &str) -> Vec<String> {
    let html = Html(fragment);
    let mut named: Vec<(usize, String)> = ["input", "select", "textarea"]
        .into_iter()
        .flat_map(|name| html.tags(name))
        .filter(|(_, tag)| {
            !matches!(
                Html::attr(tag, "type"),
                Some("hidden" | "submit" | "button" | "reset" | "image")
            )
        })
        .filter_map(|(at, tag)| Html::attr(tag, "name").map(|n| (at, n.to_string())))
        .collect();
    named.sort();
    named.into_iter().map(|(_, n)| n).collect()
}

/// The text of the first submit button in `fragment`.
fn submit_label(fragment: &str) -> String {
    let (at, _) = Html(fragment)
        .tags("button")
        .into_iter()
        .find(|(_, tag)| Html::attr(tag, "type").is_none_or(|t| t == "submit"))
        .unwrap_or_else(|| panic!("a submit button in {fragment}"));
    text(element(fragment, at, "button"))
}

/// The ways out of a pop-up other than its ✕: a link or button reading Cancel or Close.
fn other_exits(modal: &str) -> Vec<String> {
    let html = Html(modal);
    html.tags("a")
        .into_iter()
        .map(|(at, tag)| (at, tag, "a"))
        .chain(
            html.tags("button")
                .into_iter()
                .map(|(at, tag)| (at, tag, "button")),
        )
        .filter(|(_, tag, _)| Html::attr(tag, "class") != Some("modal-x"))
        .map(|(at, _, name)| element(modal, at, name))
        .filter(|el| matches!(text(el).as_str(), "Cancel" | "Close"))
        .map(String::from)
        .collect()
}

/// The page's `<main>`.
fn in_main(html: &str) -> &str {
    first(html, "main", "id=\"main\"").unwrap_or_else(|| panic!("a main: {html}"))
}

/// The texts of the `.label` headings (the side lists' titles).
fn label_texts(html: &str) -> Vec<String> {
    let h = Html(html);
    ["span", "h2"]
        .into_iter()
        .flat_map(|name| {
            h.tags(name)
                .into_iter()
                .filter(|(_, tag)| {
                    Html::attr(tag, "class").is_some_and(|c| c.split(' ').any(|c| c == "label"))
                })
                .map(move |(at, tag)| {
                    let inner = &element(html, at, name)[tag.len()..];
                    text(inner.split("<span class=\"count\"").next().unwrap_or(""))
                })
        })
        .collect()
}

/// A finished run #1 of `review` on `task`.
fn add_run(task: i64) {
    let db = db();
    let task: Task = db.get(task).expect("reads").expect("the task");
    let project: Project = db
        .get(task.project_id)
        .expect("reads")
        .expect("the project");
    let dir = taskdir::of(&db, &project, &task).expect("the task folder");
    dir.ensure().expect("the folder is made");
    dir.write_run(&fixtures::run(1, "review"))
        .expect("the run is written");
}

// ---------------------------------------------------------------- B1 dismiss

/// B1 (P1): the pick bar's Cancel is a text link; no pop-up has a Cancel or Close of its own
/// (the ✕, Esc and the backdrop close it); a page form keeps its Cancel link.
#[test]
fn a_pop_up_closes_by_its_x_and_cancel_is_a_text_link() {
    if isolated_in(
        module_path!(),
        "a_pop_up_closes_by_its_x_and_cancel_is_a_text_link",
        None,
    ) {
        return;
    }
    let s = seeded();
    let mut wrong = Vec::new();
    for path in [
        format!("/board/{}?date={DAY}&pick={}", s.board, s.unplaced),
        format!("/board/{}/matrix?pick={}", s.board, s.unplaced),
    ] {
        let page = ok(&path);
        let actions = first(&page, "div", "class=\"pick-actions\"")
            .unwrap_or_else(|| panic!("{path}: the pick bar's actions"));
        let cancel = Html(actions)
            .tags("a")
            .into_iter()
            .find(|(at, _)| text(element(actions, *at, "a")) == "Cancel")
            .map(|(_, tag)| tag)
            .unwrap_or_else(|| panic!("{path}: a Cancel link in {actions}"));
        if Html::attr(cancel, "class") != Some("u") {
            wrong.push(format!(
                "{path}: the pick bar's Cancel is {cancel}, not a .u link"
            ));
        }
    }
    let t = format!("/task/{}", s.task);
    for path in [
        format!("/project/{}?tab=tasks&new=task", s.app),
        format!("/org/{}?tab=tasks&new=task", s.org),
        format!("/org/{}?tab=projects&new=project", s.org),
        format!("/board/{}/info?new=project", s.board),
        format!("{t}?tab=sessions&new=session"),
        format!("{t}?tab=notes&new=note"),
        format!("{t}?tab=agent&new=agent"),
        "/instructions?new=instruction".to_string(),
        format!("/org/{}?tab=report&{PERIOD}&share=1", s.org),
    ] {
        let page = ok(&path);
        for exit in other_exits(modal_box(&page)) {
            wrong.push(format!("{path}: the pop-up has its own way out: {exit}"));
        }
    }
    for path in [format!("/org/{}/edit", s.org), format!("{t}/edit")] {
        let page = ok(&path);
        if !page.contains("<a class=\"u\"") || !page.contains(">Cancel</a>") {
            wrong.push(format!("{path}: a page form keeps its Cancel link"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- B2 tabs

/// B2 (P2): the first tab is the work and the default, Info sits before Settings, Settings is
/// last; the board's tab says "Matrix"; a task keeps Info first. Every tab of the row answers,
/// and marks itself current (so Info has an address of its own).
#[test]
fn the_first_tab_is_the_work_and_info_sits_before_settings() {
    if isolated_in(
        module_path!(),
        "the_first_tab_is_the_work_and_info_sits_before_settings",
        None,
    ) {
        return;
    }
    let s = seeded();
    let mut wrong = Vec::new();
    for (path, order, landing) in [
        (
            format!("/org/{}", s.org),
            vec!["Tasks", "Projects", "Notes", "Report", "Info", "Settings"],
            "Tasks",
        ),
        (
            format!("/project/{}", s.app),
            vec!["Tasks", "Notes", "Wiki", "Info", "Settings"],
            "Tasks",
        ),
        (
            format!("/board/{}", s.board),
            vec!["Agenda", "Matrix", "Info", "Settings"],
            "Agenda",
        ),
        (
            format!("/task/{}", s.task),
            vec!["Info", "Sessions", "Agents", "Notes", "Settings"],
            "Info",
        ),
    ] {
        let tabs = tab_row(&ok(&path));
        if labels(&tabs) != order {
            wrong.push(format!(
                "{path}: tabs {:?}, wanted {order:?}",
                labels(&tabs)
            ));
        }
        if current(&tabs) != [landing] {
            wrong.push(format!(
                "{path}: lands on {:?}, wanted {landing}",
                current(&tabs)
            ));
        }
        for tab in &tabs {
            let page = get(&tab.href);
            if page.status != StatusCode::OK {
                wrong.push(format!(
                    "{path}: tab {} at {} is {}",
                    tab.label, tab.href, page.status
                ));
                continue;
            }
            let there = tab_row(&page.body);
            if current(&there) != [tab.label.as_str()] {
                wrong.push(format!(
                    "{path}: tab {} at {} marks {:?} current",
                    tab.label,
                    tab.href,
                    current(&there)
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- B3 crumbs

/// B3 (P3, P8): an entity page shows the crumbs of its ancestors, rooted at the nav page that
/// lists it, the same on every tab including Settings; never its type or its tab. A top-level
/// page has nothing above its `<h1>`.
#[test]
fn crumbs_name_the_ancestors_and_top_level_pages_have_none() {
    if isolated_in(
        module_path!(),
        "crumbs_name_the_ancestors_and_top_level_pages_have_none",
        None,
    ) {
        return;
    }
    let s = seeded();
    add_run(s.task);
    // the task as the agent pages name it ("app/Fix the login screen #1")
    let task_name = TaskLabel {
        id: s.task,
        project: "app".into(),
        title: "Fix the login screen".into(),
    }
    .to_string();
    let mut wrong = Vec::new();
    for path in [
        "/projects",
        "/boards",
        "/agents",
        "/instructions",
        "/settings",
    ] {
        if let Some(line) = above_h1(&ok(path)) {
            wrong.push(format!(
                "{path}: a top-level page shows {line:?} above its h1"
            ));
        }
    }
    for (path, crumbs) in [
        (format!("/org/{}", s.org), vec!["Projects"]),
        (format!("/project/{}", s.app), vec!["Projects", "Acme"]),
        (format!("/project/{}", s.loose), vec!["Projects"]),
        (format!("/task/{}", s.task), vec!["Projects", "Acme", "app"]),
        (format!("/board/{}", s.board), vec!["Boards"]),
        (
            format!("/agent/{}/1", s.task),
            vec!["Agents", task_name.as_str()],
        ),
    ] {
        let page = ok(&path);
        // every tab of the page (or the page alone, when it has no tab row)
        let mut paths = vec![path.clone()];
        paths.extend(tab_row(&page).into_iter().map(|t| t.href));
        for at in paths {
            let shown = above_h1(&ok(&at));
            if shown.as_deref()
                != Some(&crumbs.iter().map(|c| c.to_string()).collect::<Vec<_>>()[..])
            {
                wrong.push(format!("{at}: crumbs {shown:?}, wanted {crumbs:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- B4 header

/// B4 (P4): the page header carries no actions slot.
#[test]
fn the_page_header_has_no_actions_slot() {
    if isolated_in(module_path!(), "the_page_header_has_no_actions_slot", None) {
        return;
    }
    let s = seeded();
    for path in [
        "/projects".to_string(),
        format!("/org/{}", s.org),
        format!("/project/{}", s.app),
        format!("/task/{}", s.task),
        format!("/board/{}", s.board),
    ] {
        let page = ok(&path);
        assert!(
            !page.contains("head-actions"),
            "{path}: {}",
            first(&page, "div", "class=\"head\"").unwrap_or("")
        );
    }
}

// ---------------------------------------------------------------- B5 pop-up fields

/// B5 (P6): New task asks the project (only when there is a choice), the name and the
/// description; New project the name, the description and the base path.
#[test]
fn a_pop_up_asks_only_what_is_needed_to_start() {
    if isolated_in(
        module_path!(),
        "a_pop_up_asks_only_what_is_needed_to_start",
        None,
    ) {
        return;
    }
    let s = seeded();
    // an organization with one project: no choice to make
    let single = org("Solo");
    board_with_a_project("Solo week", "solo", Some(single));
    let mut wrong = Vec::new();
    for (path, wanted) in [
        (
            format!("/project/{}?tab=tasks&new=task", s.app),
            vec!["name", "description"],
        ),
        (
            format!("/org/{}?tab=tasks&new=task", s.org),
            vec!["project", "name", "description"],
        ),
        (
            format!("/org/{single}?tab=tasks&new=task"),
            vec!["name", "description"],
        ),
        (
            format!("/org/{}?tab=projects&new=project", s.org),
            vec!["name", "description", "base_path"],
        ),
        (
            format!("/board/{}/info?new=project", s.board),
            vec!["name", "description", "base_path"],
        ),
    ] {
        let names = filled_names(modal_box(&ok(&path)));
        if names != wanted {
            wrong.push(format!("{path}: asks {names:?}, wanted {wanted:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// B5 (P6): what the pop-ups no longer ask takes its default: a task the template's status, a
/// project its organization's settings.
#[test]
fn what_a_pop_up_does_not_ask_takes_its_default() {
    if isolated_in(
        module_path!(),
        "what_a_pop_up_does_not_ask_takes_its_default",
        None,
    ) {
        return;
    }
    let db = db();
    let org = db
        .insert(&Organization {
            name: "Acme".into(),
            branch_template: "fix/{task}".into(),
            github_project: "Roadmap".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("org inserts");
    let (_, project) = board_with_a_project("Week", "app", Some(org));
    let from = format!("/project/{project}?tab=tasks&new=task");
    let answer = post(
        "/task/new",
        &format!("project={project}&name=Write%20the%20docs&description=Short."),
        "navigate",
        Some(&from),
    );
    assert!(
        answer.status.is_redirection(),
        "{}: {}",
        answer.status,
        answer.body
    );
    let tasks: Vec<Task> = db.list().expect("tasks");
    let task = tasks
        .iter()
        .find(|t| t.name == "Write the docs")
        .expect("the task is made");
    assert_eq!(task.status, config().task.status, "the template's status");

    let home = std::env::var("HOME").expect("the scratch home");
    let from = format!("/org/{org}?tab=projects&new=project");
    let answer = post(
        &format!("/org/{org}/project/quick"),
        &format!(
            "name=web&description=The%20site.&base_path={}",
            iter_core::text::percent_encode(&format!("{home}/src/web"), b"-._~")
        ),
        "navigate",
        Some(&from),
    );
    assert!(
        answer.status.is_redirection(),
        "{}: {}",
        answer.status,
        answer.body
    );
    let projects: Vec<Project> = db.list().expect("projects");
    let made = projects
        .iter()
        .find(|p| p.name == "web")
        .expect("the project is made");
    let acme: Organization = db.get(org).expect("reads").expect("the org");
    assert_eq!(
        made.settings(),
        acme.settings(),
        "the organization's settings"
    );
}

// ---------------------------------------------------------------- B6 labels

/// B6 (P7): a pop-up submits with "Create {thing}", a page with "Save".
#[test]
fn a_pop_up_creates_and_a_page_saves() {
    if isolated_in(module_path!(), "a_pop_up_creates_and_a_page_saves", None) {
        return;
    }
    let s = seeded();
    let t = format!("/task/{}", s.task);
    let mut wrong = Vec::new();
    for (path, wanted) in [
        (
            format!("/project/{}?tab=tasks&new=task", s.app),
            "Create task",
        ),
        (
            format!("/org/{}?tab=projects&new=project", s.org),
            "Create project",
        ),
        (
            "/instructions?new=instruction".to_string(),
            "Create instruction",
        ),
        (format!("{t}?tab=notes&new=note"), "Create note"),
        (format!("{t}?tab=sessions&new=session"), "Create session"),
    ] {
        let label = submit_label(modal_box(&ok(&path)));
        if label != wanted {
            wrong.push(format!("{path}: submits with {label:?}, wanted {wanted:?}"));
        }
    }
    for path in [
        format!("/org/{}/edit", s.org),
        format!("/project/{}/edit", s.app),
        format!("{t}/edit"),
        format!("/board/{}/edit", s.board),
    ] {
        let page = ok(&path);
        let main = first(&page, "main", "id=\"main\"").expect("main");
        let form = first(main, "form", "method=\"post\"").expect("the page's form");
        let label = submit_label(form);
        if label != "Save" {
            wrong.push(format!("{path}: submits with {label:?}, wanted \"Save\""));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- B7 board copy

/// B7 (P9, P10): the Agenda's lists are Important, Urgent and Other; the Matrix's side list is
/// Unplaced; the empty lines follow "No X." / "No X in this Y."; "Backlog" is gone from the pages
/// and from `board.js`; the agents list says "No agents yet.".
#[test]
fn each_board_place_has_one_noun_and_backlog_is_gone() {
    if isolated_in(
        module_path!(),
        "each_board_place_has_one_noun_and_backlog_is_gone",
        None,
    ) {
        return;
    }
    let mut wrong = Vec::new();
    let agents = ok("/agents");
    if !agents.contains("No agents yet.") {
        wrong.push("/agents: an empty list says \"No agents yet.\"".to_string());
    }

    let s = seeded();
    let db = db();
    // a board whose one task is overdue and flagless: the three lists are empty, nothing placed
    let (quiet, quiet_project) = board_with_a_project("Quiet", "q", None);
    db.insert(&Task {
        start_time: Some(fixtures::dt("2026-11-01 09:00")),
        ..fixtures::task(quiet_project, "Old chore")
    })
    .expect("task inserts");
    // a board whose one task is placed: nothing is unplaced
    let (placed, placed_project) = board_with_a_project("Placed", "p", None);
    db.insert(&Task {
        matrix_placed: true,
        ..fixtures::task(placed_project, "Placed chore")
    })
    .expect("task inserts");

    let agenda = ok(&format!("/board/{}?date={DAY}", s.board));
    let titles = label_texts(in_main(&agenda));
    for wanted in ["Important", "Urgent", "Other"] {
        if !titles.iter().any(|t| t == wanted) {
            wrong.push(format!("agenda: no list titled {wanted:?} in {titles:?}"));
        }
    }
    if titles.iter().any(|t| t.contains("not scheduled")) {
        wrong.push(format!(
            "agenda: a title still says \"not scheduled\": {titles:?}"
        ));
    }
    let quiet_agenda = ok(&format!("/board/{quiet}?date={DAY}"));
    for line in ["No important tasks.", "No urgent tasks.", "No other tasks."] {
        if !quiet_agenda.contains(line) {
            wrong.push(format!("empty agenda lists: no {line:?}"));
        }
    }

    let matrix = ok(&format!("/board/{}/matrix", s.board));
    if !label_texts(in_main(&matrix))
        .iter()
        .any(|t| t == "Unplaced")
    {
        wrong.push(format!(
            "matrix: the side list is not titled \"Unplaced\": {:?}",
            label_texts(in_main(&matrix))
        ));
    }
    if !matrix.contains("Skip to unplaced tasks") {
        wrong.push("matrix: no skip link \"Skip to unplaced tasks\"".into());
    }
    let quiet_matrix = ok(&format!("/board/{quiet}/matrix"));
    if !quiet_matrix.contains("No tasks in this quadrant.") {
        wrong.push("matrix: an empty quadrant does not say \"No tasks in this quadrant.\"".into());
    }
    if !ok(&format!("/board/{placed}/matrix")).contains("No unplaced tasks.") {
        wrong.push("matrix: an empty side list does not say \"No unplaced tasks.\"".into());
    }
    let moved = ok(&format!("/board/{}/matrix?moved={}", s.board, s.unplaced));
    if !moved.contains("to Unplaced") {
        wrong.push("matrix: a move out of the quadrants does not read \"… to Unplaced\"".into());
    }

    for (what, body) in [
        ("agenda", agenda),
        ("matrix", matrix),
        ("empty agenda", quiet_agenda),
        ("empty matrix", quiet_matrix),
        ("moved", moved),
        (
            "folded agenda",
            ok(&format!("/board/{}?date={DAY}&side=off", s.board)),
        ),
        (
            "folded matrix",
            ok(&format!("/board/{}/matrix?side=off", s.board)),
        ),
        ("board.js", ok("/board.js")),
    ] {
        if body.contains("Backlog") || text(&body).to_lowercase().contains("backlog") {
            wrong.push(format!("{what}: still says Backlog"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- B8 type scale

/// The font sizes of a stylesheet that are not on the scale: `(selector, declaration)`. On the
/// scale: a `var(--t-*)` token, an `em` or `%` size, `inherit`. Off the scale by P17: a `clamp()`
/// (the h1, the chat, the footer's mark), a `calc()` on a variable (a size that follows its
/// box), and the report's big number (`.big`).
fn off_scale(css: &str) -> Vec<(String, String)> {
    let mut plain = String::new();
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        plain.push_str(&rest[..start]);
        rest = rest[start..]
            .find("*/")
            .map_or("", |end| &rest[start + end + 2..]);
    }
    plain.push_str(rest);
    let css = plain.as_str();
    let literal = |value: &str| {
        let bytes = value.as_bytes();
        ["rem", "px", "pt"].iter().any(|unit| {
            value
                .match_indices(unit)
                .any(|(at, _)| at > 0 && (bytes[at - 1].is_ascii_digit() || bytes[at - 1] == b'.'))
        })
    };
    let mut out = Vec::new();
    for property in ["font-size:", "font:"] {
        for (at, _) in css.match_indices(property) {
            let before = css[..at].chars().last();
            if !before.is_some_and(|c| c == '{' || c == ';' || c.is_whitespace()) {
                continue;
            }
            let value_start = at + property.len();
            let value_end = css[value_start..]
                .find([';', '}'])
                .map_or(css.len(), |e| value_start + e);
            let value = css[value_start..value_end].trim();
            let open = css[..at].rfind('{').unwrap_or(0);
            let selector_start = css[..open].rfind(['{', '}']).map_or(0, |i| i + 1);
            let selector = css[selector_start..open].trim();
            let allowed = value.contains("clamp(")
                || value.contains("calc(var(--")
                || selector.split(',').any(|s| s.trim().ends_with(".big"));
            if !allowed && literal(value) {
                out.push((selector.to_string(), format!("{property}{value}")));
            }
        }
    }
    out
}

#[test]
fn the_scale_scan_sees_what_it_checks() {
    let css = "/* font-size:3rem */:root{--font:\"Inter\";--t-small:.8125rem}\
        a{font-size:var(--t-small)}b{font:600 var(--t-body)/1.5 var(--mono)}\
        h1{font-size:clamp(2rem,1rem + 2vw,3rem)}.summary .big{font:600 2.5rem/1 var(--mono)}\
        code{font:.85em var(--mono)}i{transition:font-size var(--slow)}\
        .x{font-size:.875rem}@media (x){.y{padding:0;font:15px/1.5 var(--font)}}";
    assert_eq!(
        off_scale(css),
        vec![
            (".x".to_string(), "font-size:.875rem".to_string()),
            (".y".to_string(), "font:15px/1.5 var(--font)".to_string()),
        ]
    );
}

/// B8 (P12): four type tokens, and every font size of the stylesheet is one of them, but for
/// the exceptions P17 lists.
#[test]
fn every_font_size_is_a_type_token() {
    if isolated_in(module_path!(), "every_font_size_is_a_type_token", None) {
        return;
    }
    let css = ok("/style.css");
    let squeezed: String = css.chars().filter(|c| !c.is_whitespace()).collect();
    let mut wrong: Vec<String> = [
        "--t-label:.6875rem",
        "--t-small:.8125rem",
        "--t-body:.9375rem",
        "--t-title:1.25rem",
    ]
    .into_iter()
    .filter(|token| !squeezed.contains(token))
    .map(|token| format!("the stylesheet does not define {token}"))
    .collect();
    let uses = css.matches("var(--t-").count();
    if uses < 50 {
        wrong.push(format!("the sizes read the tokens only {uses} times"));
    }
    let off = off_scale(&css);
    wrong.extend(
        off.iter()
            .map(|(s, d)| format!("off the scale: {s} {{{d}}}")),
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- B9 one pill

/// Every rule of a stylesheet (comments out): `(selector, body)` of the innermost blocks.
fn rules(css: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (close, _) in css.match_indices('}') {
        let Some(open) = css[..close].rfind('{') else {
            continue;
        };
        if css[open + 1..close].contains('}') {
            continue;
        }
        let start = css[..open].rfind(['{', '}']).map_or(0, |i| i + 1);
        out.push((
            css[start..open].trim().to_string(),
            css[open + 1..close].to_string(),
        ));
    }
    out
}

/// B9 (P13): the report's period presets reuse the nav's pill: one rule draws the sliding
/// highlight behind a link, and no `.presets` rule draws its own.
#[test]
fn the_presets_reuse_the_navs_pill() {
    if isolated_in(module_path!(), "the_presets_reuse_the_navs_pill", None) {
        return;
    }
    let css = ok("/style.css");
    let all = rules(&css);
    let pills: Vec<&(String, String)> = all
        .iter()
        .filter(|(_, body)| {
            let body: String = body.chars().filter(|c| !c.is_whitespace()).collect();
            body.contains("z-index:-1") && body.contains("border-radius:inherit")
        })
        .collect();
    assert_eq!(pills.len(), 1, "one pill highlight: {pills:?}");
    let copies: Vec<&String> = all
        .iter()
        .map(|(selector, _)| selector)
        .filter(|s| s.contains(".presets") && s.contains("::before"))
        .collect();
    assert!(
        copies.is_empty(),
        "the presets draw no pill of their own: {copies:?}"
    );
}

// ---------------------------------------------------------------- B10 form_shell

/// B10 (P14): the share and push-preview pop-ups are `form_shell`s: the required note, the
/// error box and the actions row it writes.
#[test]
fn the_share_pop_ups_are_form_shells() {
    if isolated_in(module_path!(), "the_share_pop_ups_are_form_shells", None) {
        return;
    }
    let s = seeded();
    let page = ok(&format!("/org/{}?tab=report&{PERIOD}&share=1", s.org));
    let form = first(modal_box(&page), "form", "method=\"post\"").expect("the share form");
    assert!(
        form.contains("class=\"required-note\""),
        "the share form is a form_shell: {form}"
    );
    let source = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/pages/org/share_dialog.rs"),
    )
    .expect("share_dialog.rs");
    let preview = &source[source.find("fn preview_modal").expect("preview_modal")..];
    let preview = &preview[..preview.find("\nimpl ").unwrap_or(preview.len())];
    assert!(
        preview.contains("form_shell(") && !preview.contains("<div class=\"actions\">"),
        "the push preview's form is a form_shell, not its own actions row"
    );
}

// ---------------------------------------------------------------- B11 error frame

/// The main nav of a page: `(label, href)`.
fn main_nav(html: &str) -> Vec<(String, String)> {
    let Some(nav) = first(html, "nav", "aria-label=\"Main\"") else {
        return Vec::new();
    };
    Html(nav)
        .tags("a")
        .into_iter()
        .map(|(at, tag)| {
            (
                text(element(nav, at, "a")),
                Html::attr(tag, "href").unwrap_or("").to_string(),
            )
        })
        .collect()
}

/// B11 (P15): a 404, a 400 and an unmatched path render the full frame, nav and footer; the
/// nav item for `/boards` reads "Boards".
#[test]
fn an_error_page_is_a_page_like_the_others() {
    if isolated_in(
        module_path!(),
        "an_error_page_is_a_page_like_the_others",
        None,
    ) {
        return;
    }
    let mut wrong = Vec::new();
    let nav = main_nav(&ok("/projects"));
    if !nav
        .iter()
        .any(|(label, href)| label == "Boards" && href == "/boards")
    {
        wrong.push(format!(
            "the nav item for /boards does not read \"Boards\": {nav:?}"
        ));
    }
    for (path, status) in [
        ("/nope", StatusCode::NOT_FOUND),
        ("/task/999999", StatusCode::NOT_FOUND),
        ("/task/abc", StatusCode::BAD_REQUEST),
    ] {
        let page: Answer = get(path);
        if page.status != status {
            wrong.push(format!("{path}: {} not {status}", page.status));
        }
        if main_nav(&page.body).is_empty() {
            wrong.push(format!("{path}: no main nav"));
        }
        if !page.body.contains("class=\"site-foot\"") {
            wrong.push(format!("{path}: no footer"));
        }
        for problem in Html(&page.body).problems() {
            wrong.push(format!("{path}: {problem}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- task 454: one helper each

/// `file:line: text` of every line of the `.rs` sources under `dir` holding `needle`, but in the
/// files `allowed`.
fn lines_with(dir: &str, needle: &str, allowed: &[&str]) -> Vec<String> {
    sources(dir, "rs")
        .into_iter()
        .filter(|(name, _)| !allowed.contains(&name.as_str()))
        .flat_map(|(name, text)| {
            text.lines()
                .enumerate()
                .filter(|(_, line)| line.contains(needle))
                .map(|(n, line)| format!("{name}:{}: {}", n + 1, line.trim()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Task 454 R3 (P3): one helper builds every trail and the line above the h1. The crumbs'
/// markup is `ui/breadcrumb.rs`'s, no page writes an eyebrow, and the crumbs every trail shares
/// (the nav pages that root it, a Notes or Instructions section) are made in `parts/crumbs.rs`,
/// as `trail` and `boards_crumb` are, not by each page.
#[test]
fn every_trail_is_built_by_the_crumbs_helper() {
    let mut wrong = Vec::new();
    for markup in ["class=\"crumbs\"", "aria-label=\"Breadcrumb\""] {
        wrong.extend(lines_with("", markup, &["ui/breadcrumb.rs"]));
    }
    for markup in ["class=\"eyebrow\"", "class=\"kicker\""] {
        wrong.extend(lines_with("", markup, &[]));
    }
    for shared in ["Projects", "Boards", "Agents", "Instructions", "Notes"] {
        wrong.extend(lines_with(
            "",
            &format!("Crumb::link(\"{shared}\""),
            &["parts/crumbs.rs"],
        ));
    }
    assert!(
        wrong.is_empty(),
        "crumbs made by hand, not by parts/crumbs.rs and ui/breadcrumb.rs:\n{}",
        wrong.join("\n")
    );
}

/// Task 454 R4 (P9): every empty or quiet line renders through `ui/empty_line.rs`; no page
/// writes its `<p class="empty-line">` by hand.
#[test]
fn every_empty_line_renders_through_its_helper() {
    let wrong = lines_with("", "class=\"empty-line", &["ui/empty_line.rs"]);
    assert!(
        wrong.is_empty(),
        "empty lines written by hand, not by ui/empty_line.rs:\n{}",
        wrong.join("\n")
    );
}

/// The opening `<form ...>` tags of a source: `(line, tag)`.
fn form_tags(text: &str) -> Vec<(usize, &str)> {
    text.match_indices("<form")
        .filter(|(at, _)| {
            text[at + 5..]
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace() || c == '>')
        })
        .map(|(at, _)| {
            let end = text[at..].find('>').map_or(text.len(), |e| at + e + 1);
            (text[..at].matches('\n').count() + 1, &text[at..end])
        })
        .collect()
}

#[test]
fn the_form_scan_sees_what_it_checks() {
    let text = "a\nview! { <form class=\"form\" method=\"post\"\n action=(x)>\n<formula>\
        <form method=\"get\" action=(y)> }";
    let tags = form_tags(text);
    assert_eq!(tags.len(), 2, "{tags:?}");
    assert_eq!(tags[0].0, 2);
    assert!(tags[0].1.contains("method=\"post\"") && tags[0].1.ends_with('>'));
    assert!(tags[1].1.contains("method=\"get\""));
}

/// Task 454 R5 (P14): a page's form that posts is a `form_shell` (or a `form_modal`, or one of
/// `ui/button.rs`'s one-button forms), never its own `<form method="post">`, but for the share
/// pop-up P17 lists (two submits that script shows one at a time), and the two forms P17 lists
/// for their several `do` submits (the agent's run form, an instruction's Settings). A GET form
/// (a filter, a day pick, a period) is no form to fill in and is left alone.
#[test]
fn every_page_form_that_posts_is_a_form_shell() {
    let allowed = [
        "pages/org/share_dialog.rs",
        "pages/agent/task_compose.rs",
        "pages/agent/instructions/page.rs",
    ];
    let mut wrong = Vec::new();
    for dir in ["pages", "parts"] {
        for (name, text) in sources(dir, "rs") {
            if allowed.contains(&name.as_str()) {
                continue;
            }
            for (line, tag) in form_tags(&text) {
                if tag.contains("method=\"post\"") {
                    wrong.push(format!("{name}:{line}: {tag}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "post forms built by hand, not by form_shell, form_modal or post_button:\n{}",
        wrong.join("\n")
    );
}

/// Task 454 R6: the tests task 179 added read the HTML and fetch pages with `testutil`'s
/// helpers, not with copies of their own of what other test files also define (`ok`, `element`,
/// `text`, `rules`).
#[test]
fn the_179_tests_use_testutils_helpers() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut wrong = Vec::new();
    for file in ["consistency_tests.rs", "shots_tests.rs"] {
        let text = std::fs::read_to_string(src.join(file)).expect("the test file reads");
        for helper in ["ok", "element", "text", "rules"] {
            if [format!("fn {helper}("), format!("fn {helper}<")]
                .iter()
                .any(|def| text.contains(def.as_str()))
            {
                wrong.push(format!("{file} defines its own `{helper}`"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Task 454 R7: the screenshot harness stays small, and keeps what makes it safe to run: it does
/// nothing unless asked (`ITER_SHOTS`), runs on a scratch home, and starts Chrome on a scratch
/// profile that never asks the macOS keychain.
#[test]
fn the_shots_harness_is_small_and_safe() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/shots_tests.rs");
    let text = std::fs::read_to_string(path).expect("shots_tests.rs reads");
    let mut wrong = Vec::new();
    let lines = text.lines().count();
    if lines > 200 {
        wrong.push(format!(
            "shots_tests.rs is {lines} lines, wanted at most 200"
        ));
    }
    for kept in [
        "--use-mock-keychain",
        "--password-store=basic",
        "--user-data-dir=",
        "--headless",
        "\"ITER_SHOTS\"",
        "isolated_",
    ] {
        if !text.contains(kept) {
            wrong.push(format!("shots_tests.rs lost {kept}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
