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
use crate::ui::status::status_class;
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
    format!("class=\"{}\"", status_class(state))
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
/// look different from each other), and `ui/status.rs` gives each a class of its own (Live's
/// is `recording`, as `live` is the dot's).
#[test]
fn every_new_state_has_its_class_and_rule() {
    let css = source("ui/status.css");
    let rs = source("ui/status.rs");
    let mut rules = Vec::new();
    for state in [TaskState::Live, TaskState::Running, TaskState::Awaiting] {
        let class = status_class(state);
        let selector = format!(".{}", class.replace(' ', "."));
        let at = css
            .find(&format!("{selector}{{"))
            .or_else(|| css.find(&format!("{selector} {{")))
            .unwrap_or_else(|| panic!("no rule for {selector} in status.css:\n{css}"));
        let body = &css[at..];
        let body = &body[body.find('{').expect("{") + 1..body.find('}').expect("}")];
        assert!(!body.trim().is_empty(), "{selector} sets nothing");
        rules.push(body.trim().to_string());
        assert!(
            rs.contains(&format!("\"{class}\"")),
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

/// Every CSS file of the crate, with its path.
fn sheets() -> Vec<(PathBuf, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<(PathBuf, String)>) {
        for entry in std::fs::read_dir(dir).expect("reads the folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "css") {
                let css = std::fs::read_to_string(&path).expect("reads the sheet");
                out.push((path, css));
            }
        }
    }
    let mut out = Vec::new();
    walk(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut out,
    );
    out
}

/// The overflow's cause: the pill's class words (`"status <word>"` in `ui/status.rs`) must not
/// be classes the one bundled stylesheet styles on their own. `.live` is the 7px breathing dot
/// of `sessions_table.css`: a pill of class `status live` became 7px wide and its words spilled
/// out of the box, on the board's cards, the task panel and the task tables alike.
#[test]
fn no_pill_class_is_styled_outside_the_pill() {
    let rs = source("ui/status.rs");
    let words: Vec<&str> = rs
        .split("\"status ")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .flat_map(str::split_whitespace)
        .collect();
    assert!(words.len() >= 6, "the pill classes: {words:?}");
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    for (path, css) in sheets() {
        for word in &words {
            let needle = format!(".{word}");
            for (at, _) in css.match_indices(&needle) {
                // a selector of its own (`.live{`, `,.live`), not a descendant (`.points .done`)
                let before = css[..at].trim_end().chars().next_back();
                let after = css[at + needle.len()..].chars().next();
                let alone = before.is_none_or(|c| "{},".contains(c));
                assert!(
                    !alone || after.is_some_and(ident),
                    "{} styles .{word} on its own, and the pill of class `status {word}` takes it",
                    path.display()
                );
            }
        }
    }
}

/// The Live pill: a task whose time is being recorded (an open `sessions` row; no tmux here at
/// all) shows the breathing dot of `sessions_table.css` and the word "live", never "session
/// open".
#[test]
fn a_task_whose_time_is_recorded_shows_the_live_dot() {
    if isolated_in(
        module_path!(),
        "a_task_whose_time_is_recorded_shows_the_live_dot",
        None,
    ) {
        return;
    }
    let db = db();
    let project = fixtures::add_project(&db, "app");
    let task = add_task(&db, project, "Fix it", TaskStatus::Wip);
    let start = chrono::NaiveDate::from_ymd_opt(2026, 11, 29)
        .and_then(|d| d.and_hms_opt(9, 0, 0))
        .expect("a time");
    fixtures::add_session(&db, task, start, None);
    let page = ok(&format!("/task/{task}"));
    let at = page
        .find(&chip(TaskState::Live))
        .unwrap_or_else(|| panic!("the Live pill: {page}"));
    let pill = &page[at..];
    let pill = &pill[..pill.find("</span></span>").expect("the pill ends") + 14];
    assert!(
        pill.contains("<span class=\"live\" aria-hidden=\"true\"></span>"),
        "the breathing dot: {pill}"
    );
    assert!(
        pill.contains("<span class=\"status-word\">live</span>"),
        "the word: {pill}"
    );
    assert!(!page.contains("session open"), "{page}");
}

/// A pill fits its box wherever it is: it never grows past its container (the card's meta row,
/// the panel's `<dd>`, a table cell) and its word ends in an ellipsis when there is no room.
#[test]
fn a_pill_never_overflows_its_box() {
    let css = source("ui/status.css");
    let rule = |selector: &str| {
        let at = css
            .find(&format!("{selector}{{"))
            .unwrap_or_else(|| panic!("no rule for {selector}:\n{css}"));
        let body = &css[at..];
        body[body.find('{').expect("{") + 1..body.find('}').expect("}")].to_string()
    };
    let pill = rule(".status");
    for decl in ["max-width:100%", "min-width:0", "box-sizing:border-box"] {
        assert!(pill.contains(decl), ".status lacks {decl}: {pill}");
    }
    let word = rule(".status-word");
    for decl in ["overflow:hidden", "text-overflow:ellipsis", "min-width:0"] {
        assert!(word.contains(decl), ".status-word lacks {decl}: {word}");
    }
    assert!(
        source("ui/status.rs").contains("class=\"status-word\""),
        "the word sits in .status-word"
    );
}

// ---- task 351, R46: the Live chip's dot breathes as the ongoing session's does ------------------

/// The one bundled stylesheet (`/style.css`): the sheets `ui/mod.rs` concatenates into its `CSS`
/// asset, in that order, comments removed.
fn bundled_css() -> String {
    let module = source("ui/mod.rs");
    let at = module.find("static CSS").expect("ui/mod.rs: the CSS asset");
    let end = at + module[at..].find("));").expect("the CSS asset ends");
    let mut css = String::new();
    for (i, _) in module[at..end].match_indices("include_str!(\"") {
        let name = &module[at + i + "include_str!(\"".len()..];
        let name = &name[..name.find('"').expect("a closed name")];
        let path = name
            .strip_prefix("../")
            .map_or(format!("ui/{name}"), str::to_string);
        css.push_str(&source(&path));
        css.push('\n');
    }
    let mut out = String::new();
    let mut rest = css.as_str();
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start..]
            .find("*/")
            .map_or("", |e| &rest[start + e + 2..]);
    }
    out.push_str(rest);
    out
}

/// The `animation` the bundled sheet gives the `.live` dot in the context `context` (the
/// classes its ancestors may carry), with whether it sits inside
/// `prefers-reduced-motion:no-preference`: the rule with the most classes, then the later, among
/// those whose last compound is `.live` and whose other classes are all in `context` (no other
/// pseudo-class or attribute). Rules inside a `prefers-reduced-motion:reduce` or `forced-colors`
/// block are left out.
fn live_animation(css: &str, context: &[&str]) -> Option<(String, bool)> {
    let mut best: Option<(usize, String, bool)> = None;
    let mut depth_media: Vec<(usize, String)> = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, c) in css.char_indices() {
        match c {
            '{' => {
                let head = css[start..i].trim().to_string();
                depth += 1;
                if head.starts_with('@') {
                    depth_media.push((depth, head));
                } else {
                    let body_end = css[i..].find('}').map_or(css.len(), |e| i + e);
                    let body = &css[i + 1..body_end];
                    let medias: Vec<&str> = depth_media.iter().map(|(_, h)| h.as_str()).collect();
                    let flat = medias.join(" ").replace(' ', "");
                    let skipped = flat.contains("prefers-reduced-motion:reduce")
                        || flat.contains("forced-colors")
                        || flat.contains("@keyframes");
                    let animation = body.split(';').find_map(|d| {
                        let (n, v) = d.split_once(':')?;
                        (n.trim() == "animation").then(|| v.trim().to_string())
                    });
                    if let (false, Some(animation)) = (skipped, animation) {
                        for selector in head.split(',') {
                            let selector = selector.trim();
                            let parts: Vec<&str> = selector
                                .split(|c: char| c.is_whitespace() || c == '>')
                                .filter(|p| !p.is_empty())
                                .collect();
                            let Some(last) = parts.last() else { continue };
                            if *last != ".live" {
                                continue;
                            }
                            let fits = parts[..parts.len() - 1].iter().all(|p| {
                                !p.contains([':', '[', '#'])
                                    && p.split('.')
                                        .filter(|c| !c.is_empty())
                                        .all(|c| context.contains(&c))
                                    && p.starts_with('.')
                            });
                            if !fits {
                                continue;
                            }
                            let classes = selector.matches('.').count();
                            let motion = flat.contains("prefers-reduced-motion:no-preference");
                            if best.as_ref().is_none_or(|(b, _, _)| classes >= *b) {
                                best = Some((classes, animation.clone(), motion));
                            }
                        }
                    }
                }
                start = i + 1;
            }
            '}' => {
                if depth_media.last().is_some_and(|(d, _)| *d == depth) {
                    depth_media.pop();
                }
                depth = depth.saturating_sub(1);
                start = i + 1;
            }
            _ => {}
        }
    }
    best.map(|(_, a, m)| (a, m))
}

/// R46 (task 351): the Live chip's dot (`.status > .live`) breathes exactly as the ongoing
/// session row's dot does: in the one bundled sheet every page loads, the animation that wins for
/// a `.live` inside a `.status.recording` pill (on a card or the task page) is the one that wins
/// for a `.live` in the sessions table, `breathe 2s ease-in-out 3`, set inside
/// `prefers-reduced-motion:no-preference`, with a `@keyframes breathe`. Passes today by the
/// sheet; it guards the rule while the develop run finds why the user sees no blink on the chip.
#[test]
fn the_live_chip_breathes_like_the_ongoing_session() {
    let css = bundled_css();
    assert!(
        css.contains("@keyframes breathe"),
        "no @keyframes breathe in the bundled sheet"
    );
    let chip = live_animation(&css, &["status", "recording", "tcard", "panel"])
        .expect("no animation for the Live chip's dot (.status > .live)");
    let row = live_animation(&css, &["sessions", "ongoing"])
        .expect("no animation for the ongoing session's dot (.sessions .live)");
    assert_eq!(
        chip, row,
        "the chip's dot and the session's dot do not breathe alike"
    );
    assert!(
        chip.0.split_whitespace().collect::<Vec<_>>() == ["breathe", "2s", "ease-in-out", "3"],
        "the Live chip's dot animates with `{}`, not `breathe 2s ease-in-out 3`",
        chip.0
    );
    assert!(
        chip.1,
        "the Live chip's dot breathes outside prefers-reduced-motion:no-preference"
    );
}

/// R46 (task 351): a Live task's chip on the board's card renders the `.live` dot (as the task
/// page's does: `a_task_whose_time_is_recorded_shows_the_live_dot`). Passes today; a guard for
/// the chip on cards.
#[test]
fn a_live_card_shows_the_live_dot() {
    if isolated_in(module_path!(), "a_live_card_shows_the_live_dot", None) {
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
    let task = add_task(&db, project, "Recorded task", TaskStatus::Wip);
    let start = chrono::NaiveDate::from_ymd_opt(2026, 11, 29)
        .and_then(|d| d.and_hms_opt(9, 0, 0))
        .expect("a time");
    fixtures::add_session(&db, task, start, None);
    let page = ok(&format!("/board/{board}"));
    let card = card(&page, task);
    let at = card
        .find(&chip(TaskState::Live))
        .unwrap_or_else(|| panic!("the Live chip on the card: {card}"));
    assert!(
        card[at..].contains("<span class=\"live\" aria-hidden=\"true\"></span>"),
        "the Live chip on the card has no breathing dot: {card}"
    );
}
