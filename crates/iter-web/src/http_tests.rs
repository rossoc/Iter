//! Task 181, round 1: the HTTP surface through the real `router()` (R1), hostile text rendered on
//! every page that shows it (R2), and the board drops' refusals and writes (R4).
//!
//! Each test runs again in a child process whose config folder and database are a scratch folder
//! (`testutil::isolated_in`); one child per requirement, the cases grouped inside it.

use super::testutil::{
    Answer, FILES_DAY, FILES_NAME, HOST, board_with_a_project, db, get, isolated_in, page_files,
    post, send,
};
use iter_core::{
    fixtures,
    models::{IMPORTANT_TAG, Organization, Project, Settings, Tag, Task, TaskStatus, URGENT_TAG},
};
use topcoat::router::{Method, StatusCode};

/// A board holding one project with one task: (board, project, task).
fn board_with_a_task(board: &str, project: &str) -> (i64, i64, i64) {
    let (board, project) = board_with_a_project(board, project, None);
    let task = fixtures::add_task(&db(), project, "Drop me");
    (board, project, task)
}

/// A script's `fetch` POST (`cors`): the flash layer keeps its status and body.
fn fetch(path: &str, body: &str) -> Answer {
    post(path, body, "cors", None)
}

fn assert_error_document(page: &Answer, status: StatusCode, title: &str, what: &str) {
    assert_eq!(page.status, status, "{what}: {}", page.body);
    assert!(
        page.header("content-type")
            .is_some_and(|t| t.starts_with("text/html")),
        "{what}: an HTML page, {:?}",
        page.header("content-type")
    );
    for wanted in [
        format!("<h1>{title}</h1>"),
        "<html lang=\"en\"".into(),
        "href=\"#main\"".into(),
    ] {
        assert!(
            page.body.contains(&wanted),
            "{what}: {wanted} in {}",
            page.body
        );
    }
    // The frame's <main> carries id="main" among other attributes, in any order.
    let main_tag = page
        .body
        .split("<main")
        .nth(1)
        .and_then(|rest| rest.split('>').next())
        .unwrap_or("");
    assert!(
        main_tag.contains("id=\"main\""),
        "{what}: <main id=\"main\"> in {}",
        page.body
    );
}

/// R1: the error pages of `pages/site/error_page.rs` for GET (and HEAD's status), a foreign origin
/// refused, and a failing POST that keeps topcoat's bare answer (not rewritten into a page).
#[test]
fn the_http_surface_answers_pages_and_statuses() {
    if isolated_in(
        module_path!(),
        "the_http_surface_answers_pages_and_statuses",
        None,
    ) {
        return;
    }
    let home = get("/");
    assert_eq!(home.status, StatusCode::OK, "{}", home.body);
    assert!(
        home.header("content-type")
            .is_some_and(|t| t.starts_with("text/html")),
        "/ is HTML"
    );

    assert_error_document(
        &get("/org/999"),
        StatusCode::NOT_FOUND,
        "Not found",
        "/org/999",
    );
    assert_error_document(&get("/nope"), StatusCode::NOT_FOUND, "Not found", "/nope");
    assert_error_document(
        &get("/org/abc"),
        StatusCode::BAD_REQUEST,
        "Bad request",
        "/org/abc",
    );

    for path in ["/org/999", "/nope"] {
        let head = send(Method::HEAD, path, &[("host", HOST)], "");
        assert_eq!(
            head.status,
            StatusCode::NOT_FOUND,
            "HEAD {path}: {}",
            head.body
        );
    }

    let foreign = send(
        Method::POST,
        "/org/1/edit",
        &[
            ("host", HOST),
            ("origin", "http://evil.example"),
            ("content-type", "application/x-www-form-urlencoded"),
        ],
        "name=x",
    );
    assert_eq!(foreign.status, StatusCode::FORBIDDEN, "{}", foreign.body);

    // GET/HEAD only: a POST's refusal is the bare status and message, for a script or a form
    // with no page to go back to
    for (path, status) in [
        ("/org/999/edit", StatusCode::NOT_FOUND),
        ("/org/abc/edit", StatusCode::BAD_REQUEST),
    ] {
        for (mode, answer) in [
            ("cors", fetch(path, "name=x")),
            ("navigate", post(path, "name=x", "navigate", None)),
        ] {
            assert_eq!(
                answer.status, status,
                "POST {path} ({mode}): {}",
                answer.body
            );
            assert!(
                !answer.body.contains("<h1>") && !answer.body.contains("<html"),
                "POST {path} ({mode}) is not rewritten into the error page: {}",
                answer.body
            );
        }
    }
}

/// The text every hostile row is named: a tag, an attribute break-out and an entity.
const HOSTILE: &str = "<img src=x onerror=1>\"&";
/// A description with raw HTML and a script link.
const HOSTILE_PROSE: &str = "<script>alert(1)</script>\n\n[x](javascript:alert(1))";
/// What [`page_files`] seeds as the title of its notes, run, instruction and chat line: hostile
/// like [`HOSTILE`] but distinct from the row names, so a page is seen to show its own text, and
/// with a single quote, which the YAML front matter must keep (task 437).
const SEEDED: &str = "<b data-x=1>\"&seeded'";
/// [`SEEDED`] as it reads escaped, up to the quotes, which escapers spell differently.
const SEEDED_ESCAPED: [&str; 2] = ["&lt;b data-x=1&gt;", "&amp;seeded"];
/// A tag colour written past validation: CSS that is not `#rrggbb`.
const BAD_COLOR: &str = "red;background:url(x)";

/// An org, a project on a board, a task and a tag all named [`HOSTILE`], written straight to the
/// database: (org, project, task, board).
fn hostile_world() -> (i64, i64, i64, i64) {
    let db = db();
    let org = db
        .insert(&Organization {
            name: HOSTILE.into(),
            description: HOSTILE_PROSE.into(),
            ..Organization::template(&Settings::default())
        })
        .expect("org inserts");
    let board = db
        .insert(&iter_core::models::Board {
            name: HOSTILE.into(),
            ..fixtures::board("")
        })
        .expect("board inserts");
    let project = db
        .insert(&Project {
            organization_id: Some(org),
            board_id: Some(board),
            name: HOSTILE.into(),
            description: HOSTILE_PROSE.into(),
            ..fixtures::project("hostile")
        })
        .expect("project inserts");
    let task = db
        .insert(&Task {
            description: HOSTILE_PROSE.into(),
            ..fixtures::task(project, HOSTILE)
        })
        .expect("task inserts");
    let tag = db
        .insert(&Tag {
            name: HOSTILE.into(),
            color: BAD_COLOR.into(),
            ..Tag::template()
        })
        .expect("a tag inserts without its check");
    db.set_task_tags(task, &[tag]).expect("tagged");
    (org, project, task, board)
}

/// `html` without the values of its quoted attributes: what a browser parses as markup or text.
fn outside_attribute_values(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let (mut in_tag, mut quote) = (false, None);
    for c in html.chars() {
        match (in_tag, quote) {
            (true, Some(q)) => {
                if c == q {
                    quote = None;
                    out.push(c);
                }
            }
            (true, None) => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c == '>' {
                    in_tag = false;
                }
                out.push(c);
            }
            (false, _) => {
                in_tag = c == '<';
                out.push(c);
            }
        }
    }
    out
}

/// Every `style="..."` value of `html`.
fn styles(html: &str) -> Vec<&str> {
    html.match_indices("style=\"")
        .filter_map(|(at, m)| {
            let rest = &html[at + m.len()..];
            rest.find('"').map(|end| &rest[..end])
        })
        .collect()
}

/// Page `path` answers 200, keeps raw HTML and script links out, and builds no `style=` from a
/// colour that is not `#rrggbb`. Returns the page.
fn assert_safe(path: &str) -> Answer {
    let page = get(path);
    assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    let markup = outside_attribute_values(&page.body);
    assert!(
        !markup.contains("<img src=x"),
        "{path}: a raw <img> outside an attribute"
    );
    assert!(
        !page.body.contains("onerror=1>\""),
        "{path}: a raw quote after the name breaks out of an attribute"
    );
    assert!(!markup.contains("<script>alert"), "{path}: a raw <script>");
    assert!(
        !page.body.contains("href=\"javascript:"),
        "{path}: a javascript: link"
    );
    for style in styles(&page.body) {
        assert!(
            !style.contains("url(x)") && !style.contains(BAD_COLOR),
            "{path}: a tag colour that is not #rrggbb reached style=\"{style}\""
        );
    }
    page
}

/// [`assert_safe`], and page `path` shows the hostile name escaped.
fn assert_escaped(path: &str) {
    let page = assert_safe(path);
    assert!(
        page.body.contains("&lt;img"),
        "{path}: the name is shown, escaped"
    );
}

/// R2: every page that shows the hostile rows escapes them, keeps the description's raw HTML and
/// script link out, and builds no chip `style=` from a colour that is not `#rrggbb`.
#[test]
fn hostile_text_is_escaped_on_every_page() {
    if isolated_in(
        module_path!(),
        "hostile_text_is_escaped_on_every_page",
        None,
    ) {
        return;
    }
    let (org, project, task, board) = hostile_world();
    let pages = [
        "/projects".to_string(),
        "/boards".into(),
        format!("/org/{org}"),
        format!("/org/{org}?tab=info"),
        format!("/org/{org}/edit"),
        format!("/project/{project}"),
        format!("/project/{project}?tab=info"),
        format!("/project/{project}/edit"),
        format!("/task/{task}"),
        format!("/task/{task}/edit"),
        format!("/board/{board}"),
        format!("/board/{board}/matrix"),
        format!("/board/{board}/edit"),
        format!("/board/{board}/info"),
        format!("/board/{board}/retrospective"),
    ];
    for path in &pages {
        assert_escaped(path);
    }

    // the style check above passes on a page with no chip at all: the task page draws the
    // hostile tag's chip, named and escaped, with no style
    let page = get(&format!("/task/{task}"));
    let chips: Vec<&str> = page
        .body
        .match_indices("<span class=\"tag\"")
        .map(|(at, _)| {
            let rest = &page.body[at..];
            &rest[..rest.find("</span>").expect("a closed chip")]
        })
        .collect();
    let [chip] = chips[..] else {
        panic!("one tag chip on the task page: {chips:?}");
    };
    let (open, name) = chip.split_once('>').expect("a chip with text");
    assert!(
        name.starts_with("&lt;img src=x onerror=1&gt;"),
        "the chip shows the tag's name, escaped: {chip}"
    );
    assert!(
        !open.contains("style="),
        "a colour that is not #rrggbb gives the chip no style: {chip}"
    );
}

/// R3, R6 (task 437): the agent, instruction, note and chat pages escape what they show of a run,
/// an instruction, a note or a transcript, as [`hostile_text_is_escaped_on_every_page`] checks the
/// others, and each shows its own seeded [`SEEDED`] text, escaped, not only the row names.
#[test]
fn hostile_text_is_escaped_on_the_agent_instruction_note_and_chat_pages() {
    if isolated_in(
        module_path!(),
        "hostile_text_is_escaped_on_the_agent_instruction_note_and_chat_pages",
        None,
    ) {
        return;
    }
    let (org, project, task, _) = hostile_world();
    page_files(org, project, task, SEEDED, HOSTILE_PROSE);
    let (day, name) = (FILES_DAY, FILES_NAME);
    // (page, whether it shows the seeded text; a list page shows only names, given why)
    let mut unseen = Vec::new();
    for (path, shows_seeded) in [
        // the runs list shows names (task, instruction), not a run's log or prompt
        ("/agents".to_string(), false),
        (format!("/agent/{task}/1"), true),
        (format!("/agent/{task}/1?tab=prompt"), true),
        (format!("/agent/{task}/1?tab=output&raw=1"), true),
        // the task's agent tab lists its runs by instruction name
        (format!("/task/{task}?tab=agent"), false),
        ("/instructions".into(), true),
        (format!("/instruction/{name}"), true),
        // the Agents tab is a table of runs: agent, task and status
        (format!("/instruction/{name}?tab=agents"), false),
        (format!("/instruction/{name}?tab=settings"), true),
        (format!("/task/{task}/notes/{name}"), true),
        (format!("/task/{task}/notes/{name}?tab=edit"), true),
        (format!("/task/{task}/sketches/{name}"), true),
        (format!("/task/{task}?tab=notes"), true),
        (format!("/org/{org}/notes/{day}"), true),
        (format!("/org/{org}/notes/{day}?tab=edit"), true),
        (format!("/org/{org}?tab=notes"), true),
        (format!("/project/{project}/notes/{day}"), true),
        (format!("/project/{project}/notes/{day}?tab=edit"), true),
        (format!("/project/{project}?tab=notes"), true),
        ("/".into(), true),
        (format!("/chat/{day}"), true),
    ] {
        let page = assert_safe(&path);
        assert!(
            !outside_attribute_values(&page.body).contains("<b data-x"),
            "{path}: the seeded text's raw <b> outside an attribute"
        );
        if shows_seeded && !SEEDED_ESCAPED.iter().all(|part| page.body.contains(part)) {
            unseen.push(path);
        }
    }
    assert!(
        unseen.is_empty(),
        "these pages do not show their seeded text, escaped: {unseen:?}"
    );
}

/// R4: the matrix and agenda drops refuse a missing task and a task of another board (404) and a
/// target their rule refuses (400), and a good drop stores the task and its flags together.
#[test]
fn board_drops_refuse_and_store() {
    if isolated_in(module_path!(), "board_drops_refuse_and_store", None) {
        return;
    }
    let (board, _, task) = board_with_a_task("Week", "app");
    let (_, _, elsewhere) = board_with_a_task("Other", "web");
    for route in ["matrix", "schedule"] {
        let path = format!("/board/{board}/{route}");
        let good = if route == "matrix" {
            "important"
        } else {
            "2026-09-28+09%3A00"
        };
        for (what, body, status) in [
            (
                "a missing task",
                format!("task_id=99999&target={good}"),
                StatusCode::NOT_FOUND,
            ),
            (
                "a task on another board",
                format!("task_id={elsewhere}&target={good}"),
                StatusCode::NOT_FOUND,
            ),
            (
                "a refused target",
                format!("task_id={task}&target=sideways"),
                StatusCode::BAD_REQUEST,
            ),
            (
                "a date that is no day",
                format!("task_id={task}&target=2026-13-40+09%3A00"),
                StatusCode::BAD_REQUEST,
            ),
        ] {
            let answer = fetch(&path, &body);
            assert_eq!(answer.status, status, "{route}, {what}: {}", answer.body);
        }
        let stored = db().get::<Task>(task).expect("reads").expect("still there");
        assert!(
            !stored.matrix_placed && stored.start_time.is_none(),
            "{route}: a refused drop wrote nothing"
        );
        assert!(
            db().tags_for_task(task).expect("tags").is_empty(),
            "{route}: a refused drop set no flag"
        );
    }

    let placed = fetch(
        &format!("/board/{board}/matrix"),
        &format!("task_id={task}&target=important"),
    );
    assert_eq!(placed.status, StatusCode::OK, "{}", placed.body);
    assert_eq!(placed.body.trim(), "true");
    let stored = db().get::<Task>(task).expect("reads").expect("there");
    assert!(stored.matrix_placed, "the placement is stored");
    let flags: Vec<String> = db()
        .tags_for_task(task)
        .expect("tags")
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert!(
        flags.iter().any(|n| n == IMPORTANT_TAG) && !flags.iter().any(|n| n == URGENT_TAG),
        "the flags are stored with it: {flags:?}"
    );

    let scheduled = fetch(
        &format!("/board/{board}/schedule"),
        &format!("task_id={task}&target=2026-09-28+09%3A00"),
    );
    assert_eq!(scheduled.status, StatusCode::OK, "{}", scheduled.body);
    assert_eq!(scheduled.body.trim(), "true");
    let stored = db().get::<Task>(task).expect("reads").expect("there");
    assert_eq!(
        stored.start_time,
        iter_core::models::parse_start_time("2026-09-28 09:00"),
        "the date is stored"
    );
}

/// Task 152 R16: a done card is history, so `POST /board/{id}/schedule` refuses a done task (a
/// pick bar or a forged form cannot move it to another hour or unschedule it) and writes nothing.
#[test]
fn schedule_refuses_a_done_task() {
    if isolated_in(module_path!(), "schedule_refuses_a_done_task", None) {
        return;
    }
    let (board, _, task) = board_with_a_task("Week", "app");
    let mut done = db().get::<Task>(task).expect("reads").expect("there");
    done.status = TaskStatus::Done;
    done.start_time = iter_core::models::parse_start_time("2026-09-28 09:00");
    db().update(task, &done).expect("marks it done");
    let before = db().get::<Task>(task).expect("reads").expect("there");

    for (what, target) in [
        ("another hour", "2026-09-29+10%3A00"),
        ("the unscheduled list", ""),
    ] {
        let answer = fetch(
            &format!("/board/{board}/schedule"),
            &format!("task_id={task}&target={target}"),
        );
        assert!(
            answer.status.is_client_error(),
            "{what}: a done task is refused, got {}: {}",
            answer.status,
            answer.body
        );
        let stored = db().get::<Task>(task).expect("reads").expect("there");
        assert_eq!(
            (stored.start_time, stored.duration, stored.status),
            (before.start_time, before.duration, before.status),
            "{what}: a refused drop wrote nothing"
        );
    }
}

/// R3, through the router: HEAD is a GET (a cross-site origin does not matter, a foreign host
/// does), OPTIONS from a foreign or `null` origin is the router's 405 (nothing runs), and a POST under `Origin: null` (what
/// `no-referrer` makes a browser send) is refused. Isolated: a refused POST passes through the
/// flash layer, which reads the config.
#[test]
fn head_is_a_get_and_options_is_not() {
    if isolated_in(module_path!(), "head_is_a_get_and_options_is_not", None) {
        return;
    }
    let host = ("host", HOST);
    let cross = [
        host,
        ("origin", "http://evil.example"),
        ("sec-fetch-site", "cross-site"),
    ];
    let head = send(Method::HEAD, "/style.css", &cross, "");
    assert_eq!(head.status, StatusCode::OK, "HEAD with a cross-site origin");
    let head = send(Method::HEAD, "/style.css", &[("host", "evil.example")], "");
    assert_eq!(head.status, StatusCode::FORBIDDEN, "HEAD on a foreign host");
    for origin in ["http://evil.example", "null"] {
        // a route with no side effect: never `/folders/pick`, whose handler opens the system's
        // folder chooser (task 437); the POST's refusal is the guard's, not the route's 400
        let options = send(
            Method::OPTIONS,
            "/org/abc/edit",
            &[host, ("origin", origin)],
            "",
        );
        // pinned: the router answers 405 (no route takes OPTIONS) before the guard looks
        assert_eq!(
            options.status,
            StatusCode::METHOD_NOT_ALLOWED,
            "OPTIONS from {origin}"
        );
        let post = send(
            Method::POST,
            "/org/abc/edit",
            &[
                host,
                ("origin", origin),
                ("content-type", "application/x-www-form-urlencoded"),
            ],
            "name=x",
        );
        assert_eq!(post.status, StatusCode::FORBIDDEN, "POST from {origin}");
    }
}
