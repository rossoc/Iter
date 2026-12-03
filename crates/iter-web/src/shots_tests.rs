//! Task 179: screenshots of every page `design/04` section 3 talks about, so a rule can show
//! what the user sees today ("before") and once it is built ("after").
//!
//! Runs only when asked: with `ITER_SHOTS` unset the test does nothing and passes. Set it to the
//! folder the PNGs go to (relative to the repository root, or absolute):
//!
//! ```text
//! ITER_SHOTS=design/04-shots/before cargo test -p iter-web shots_tests
//! ```
//!
//! Like every router test it runs again in a child process whose `$HOME` and config folder are a
//! scratch folder (`testutil::isolated_with`), seeds a small store there, renders each page
//! through the real router in process (no `iter serve`, no tmux server), writes the HTML with the
//! stylesheet next to it in the scratch home, and screenshots it with headless Chrome at
//! 1280x900 in the light theme (`ITER_SHOTS_THEME=dark` for the dark one). `ITER_SHOTS_CHROME`
//! names another Chrome binary.

use super::testutil::{db, get, isolated_with};
use iter_core::models::{
    Board, Duration, IMPORTANT_TAG, Organization, Project, Session, Settings, Tag, Task,
    TaskStatus, URGENT_TAG,
};
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use topcoat::router::StatusCode;

const SHOTS: &str = "ITER_SHOTS";
pub(super) const CHROME: &str = "ITER_SHOTS_CHROME";
/// `dark` takes the shots in the dark theme (task 448); anything else, or unset, light.
const THEME: &str = "ITER_SHOTS_THEME";
pub(super) const DEFAULT_CHROME: &str =
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

/// The day the agenda shows and the report's period: fixed, so two runs draw the same pages.
pub(super) const DAY: &str = "2026-12-02";
pub(super) const PERIOD: &str = "from=2026-11-01&to=2026-12-31";

/// The ids of the seeded rows the pages are about (`consistency_tests` seeds the same store).
pub(super) struct Store {
    pub(super) org: i64,
    pub(super) app: i64,
    pub(super) loose: i64,
    pub(super) board: i64,
    pub(super) empty_board: i64,
    pub(super) task: i64,
    pub(super) unplaced: i64,
}

fn tag_ids(names: &[&str]) -> Vec<i64> {
    let tags: Vec<Tag> = db().list().expect("tags");
    names
        .iter()
        .map(|name| {
            tags.iter()
                .find(|t| t.name == *name)
                .and_then(|t| t.id)
                .unwrap_or_else(|| panic!("the seeded tag {name}"))
        })
        .collect()
}

/// A task of `project` named `name`, changed by `edit`, tagged `tags`: its id.
fn add_task(
    db: &iter_core::db::Db,
    project: i64,
    name: &str,
    edit: fn(&mut Task),
    tags: &[&str],
) -> i64 {
    let mut row = Task {
        description: format!("{name}: what is to be done, in a sentence or two."),
        ..iter_core::fixtures::task(project, name)
    };
    edit(&mut row);
    let id = db.insert(&row).expect("task inserts");
    if !tags.is_empty() {
        db.set_task_tags(id, &tag_ids(tags)).expect("tagged");
    }
    id
}

fn at(text: &str) -> chrono::NaiveDateTime {
    iter_core::fixtures::dt(text)
}

/// An organization with two projects (one on the board), a project of no organization, a
/// board, an empty board, and tasks in every place the board has: scheduled, overdue,
/// important, urgent, neither, placed in the matrix, done; sessions in the report's period.
pub(super) fn seed(home: &Path) -> Store {
    let db = db();
    let org = db
        .insert(&Organization {
            name: "Acme".into(),
            description: "The client work: the app and its website.".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("org inserts");
    let board = db
        .insert(&iter_core::fixtures::board("Week"))
        .expect("board inserts");
    let empty_board = db
        .insert(&Board {
            name: "Later".into(),
            ..Board::template()
        })
        .expect("board inserts");
    let project = |name: &str, org: Option<i64>, board: Option<i64>, description: &str| {
        db.insert(&Project {
            organization_id: org,
            board_id: board,
            description: description.into(),
            base_path: home.join("src").join(name).display().to_string(),
            ..iter_core::fixtures::project(name)
        })
        .expect("project inserts")
    };
    let app = project("app", Some(org), Some(board), "The mobile app.");
    project("website", Some(org), None, "The marketing site.");
    let loose = project("dotfiles", None, Some(board), "My own configuration.");

    let task = |project: i64, name: &str, edit: fn(&mut Task), tags: &[&str]| {
        add_task(&db, project, name, edit, tags)
    };
    let both = [URGENT_TAG, IMPORTANT_TAG];
    let main = task(
        app,
        "Fix the login screen",
        |t| {
            t.status = TaskStatus::Wip;
            t.matrix_placed = true;
            t.start_time = Some(at(&format!("{DAY} 10:00")));
            t.duration = Some(Duration(90));
            t.github_issue = Some(42);
        },
        &both,
    );
    task(
        app,
        "Plan the release",
        |t| t.start_time = Some(at("2026-11-20 09:00")),
        &[IMPORTANT_TAG],
    );
    task(
        app,
        "Write the onboarding copy",
        |t| t.matrix_placed = true,
        &[IMPORTANT_TAG],
    );
    let unplaced = task(app, "Answer the support mail", |_| {}, &[URGENT_TAG]);
    task(app, "Tidy the icons", |_| {}, &[]);
    task(
        app,
        "Ship 1.2",
        |t| t.status = TaskStatus::Done,
        &[IMPORTANT_TAG],
    );
    task(
        loose,
        "Update the shell prompt",
        |t| {
            t.start_time = Some(at(&format!("{DAY} 15:00")));
            t.duration = Some(Duration(30));
        },
        &[],
    );
    for (start, end) in [
        ("2026-12-01 09:00", "2026-12-01 11:30"),
        ("2026-11-28 14:00", "2026-11-28 15:15"),
    ] {
        db.insert(&Session {
            id: None,
            task_id: main,
            start: at(start),
            end: Some(at(end)),
            message: Some("Worked on the form's errors.".into()),
        })
        .expect("session inserts");
    }
    Store {
        org,
        app,
        loose,
        board,
        empty_board,
        task: main,
        unplaced,
    }
}

/// Every page section 3 of design/04 shows: (file name, path, the status it answers with).
fn pages(s: &Store) -> Vec<(&'static str, String, StatusCode)> {
    let ok = StatusCode::OK;
    let Store {
        org,
        app,
        loose,
        board,
        empty_board,
        task,
        unplaced,
    } = *s;
    vec![
        ("home", "/".into(), ok),
        ("projects", "/projects".into(), ok),
        ("boards", "/boards".into(), ok),
        ("agents", "/agents".into(), ok),
        ("instructions", "/instructions".into(), ok),
        ("settings", "/settings".into(), ok),
        ("board-agenda", format!("/board/{board}?date={DAY}"), ok),
        ("board-matrix", format!("/board/{board}/matrix"), ok),
        ("board-info", format!("/board/{board}/info"), ok),
        ("board-settings", format!("/board/{board}/edit"), ok),
        (
            "board-empty",
            format!("/board/{empty_board}?date={DAY}"),
            ok,
        ),
        (
            "pick-agenda",
            format!("/board/{board}?date={DAY}&pick={unplaced}"),
            ok,
        ),
        (
            "pick-matrix",
            format!("/board/{board}/matrix?pick={unplaced}"),
            ok,
        ),
        ("org-info", format!("/org/{org}?tab=info"), ok),
        ("org-projects", format!("/org/{org}?tab=projects"), ok),
        ("org-tasks", format!("/org/{org}?tab=tasks"), ok),
        ("org-notes", format!("/org/{org}?tab=notes"), ok),
        ("org-report", format!("/org/{org}?tab=report&{PERIOD}"), ok),
        (
            "org-report-empty",
            format!("/org/{org}?tab=report&from=2025-01-01&to=2025-01-31"),
            ok,
        ),
        ("org-settings", format!("/org/{org}/edit"), ok),
        ("project-info", format!("/project/{app}?tab=info"), ok),
        ("project-tasks", format!("/project/{app}?tab=tasks"), ok),
        ("project-settings", format!("/project/{app}/edit"), ok),
        ("project-no-org", format!("/project/{loose}?tab=info"), ok),
        ("task-info", format!("/task/{task}"), ok),
        ("task-sessions", format!("/task/{task}?tab=sessions"), ok),
        ("task-settings", format!("/task/{task}/edit"), ok),
        (
            "modal-new-task",
            format!("/project/{app}?tab=tasks&new=task"),
            ok,
        ),
        (
            "modal-new-task-org",
            format!("/org/{org}?tab=tasks&new=task"),
            ok,
        ),
        (
            "modal-new-project",
            format!("/org/{org}?tab=projects&new=project"),
            ok,
        ),
        (
            "modal-new-session",
            format!("/task/{task}?tab=sessions&new=session"),
            ok,
        ),
        (
            "modal-share",
            format!("/org/{org}?tab=report&{PERIOD}&share=1"),
            ok,
        ),
        ("error-404", "/task/999999".into(), StatusCode::NOT_FOUND),
        ("error-unmatched", "/nope".into(), StatusCode::NOT_FOUND),
        ("error-400", "/task/abc".into(), StatusCode::BAD_REQUEST),
    ]
}

/// The stylesheet with the dark theme's media queries made to never match: the shots are light
/// whatever the machine's setting.
pub(super) fn light(css: &str) -> String {
    css.replace("prefers-color-scheme:dark", "prefers-color-scheme:none")
        .replace("prefers-color-scheme: dark", "prefers-color-scheme:none")
}

/// Task 448: the stylesheet with the dark theme's media queries made to always match
/// (`@media all`), so the shots are dark whatever the machine's setting. Chosen by
/// `ITER_SHOTS_THEME=dark`.
pub(super) fn dark(css: &str) -> String {
    css.replace("@media (prefers-color-scheme:dark)", "@media all")
        .replace("@media (prefers-color-scheme: dark)", "@media all")
}

/// The page as a file next to `style.css`; the server's other assets (scripts, favicon) are
/// left out, so a shot shows the page as it is before any script runs.
pub(super) fn local(html: &str) -> String {
    html.replace("href=\"/style.css\"", "href=\"style.css\"")
}

pub(super) fn shoot(chrome: &str, profile: &Path, html: &Path, png: &Path) -> Result<(), String> {
    let out = Command::new(chrome)
        .args([
            "--headless=new",
            // a fresh profile must never ask the macOS keychain for Chrome Safe Storage
            "--use-mock-keychain",
            "--password-store=basic",
            "--disable-gpu",
            "--hide-scrollbars",
            "--no-first-run",
            "--no-default-browser-check",
            "--force-prefers-reduced-motion",
            "--window-size=1280,900",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--screenshot={}", png.display()))
        .arg(format!("file://{}", html.display()))
        .output()
        .map_err(|e| format!("{chrome}: {e}"))?;
    if out.status.success() && png.exists() {
        Ok(())
    } else {
        Err(format!(
            "{}: {}",
            png.display(),
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

pub(super) fn target(value: &std::ffi::OsStr) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.join(value)
}

#[test]
fn every_page_of_design_04_is_screenshotted() {
    let Some(value) = std::env::var_os(SHOTS) else {
        return;
    };
    if isolated_with(
        module_path!(),
        "every_page_of_design_04_is_screenshotted",
        None,
        &[],
    ) {
        return;
    }
    let out = target(&value);
    std::fs::create_dir_all(&out).expect("the shots folder");
    let home = PathBuf::from(std::env::var_os("HOME").expect("the scratch home"));
    let pages_dir = home.join("shots");
    std::fs::create_dir_all(&pages_dir).expect("the pages folder");
    let css = get("/style.css");
    assert_eq!(css.status, StatusCode::OK, "the stylesheet");
    let theme = if std::env::var(THEME).is_ok_and(|t| t == "dark") {
        dark
    } else {
        light
    };
    std::fs::write(pages_dir.join("style.css"), theme(&css.body)).expect("style.css");

    let store = seed(&home);
    let chrome = std::env::var(CHROME).unwrap_or_else(|_| DEFAULT_CHROME.into());
    let profile = home.join("chrome");
    let mut problems = Vec::new();
    for (name, path, status) in pages(&store) {
        let page = get(&path);
        if page.status != status {
            problems.push(format!("{name} {path}: {} not {status}", page.status));
        }
        let html = pages_dir.join(format!("{name}.html"));
        std::fs::write(&html, local(&page.body)).expect("the page");
        if let Err(e) = shoot(&chrome, &profile, &html, &out.join(format!("{name}.png"))) {
            problems.push(e);
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_shots_are_light_and_read_the_local_stylesheet() {
    assert_eq!(
        light("@media (prefers-color-scheme:dark){a{}}"),
        "@media (prefers-color-scheme:none){a{}}"
    );
    assert_eq!(
        local("<link rel=\"stylesheet\" href=\"/style.css\">"),
        "<link rel=\"stylesheet\" href=\"style.css\">"
    );
    assert!(target(std::ffi::OsStr::new("/abs")).ends_with("/abs"));
}

/// Task 448 R5: with `ITER_SHOTS_THEME=dark` the shots are dark: the dark media queries (with or
/// without a space after the colon) always match, the rules inside them are kept as they are,
/// and nothing else changes. Fails today: `dark` returns the stylesheet unchanged.
#[test]
fn the_dark_shots_always_match_the_dark_media_query() {
    for query in [
        "@media (prefers-color-scheme:dark){:root{--bg:#000}}",
        "@media (prefers-color-scheme: dark){:root{--bg:#000}}",
    ] {
        assert_eq!(dark(query), "@media all{:root{--bg:#000}}", "{query}");
    }
    assert_eq!(dark("a{color:red}"), "a{color:red}");
    // the real stylesheet keeps no dark query that could fail to match
    let css = super::focus_border_tests::source("base.css");
    assert!(
        css.contains("prefers-color-scheme:dark"),
        "base.css has a dark theme"
    );
    assert!(
        !dark(&css).contains("prefers-color-scheme"),
        "a dark query is left in the dark shots' stylesheet"
    );
}
