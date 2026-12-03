//! Task 179: screenshots of every page `design/04` section 3 talks about ("before" and "after").
//! Runs only when asked, `ITER_SHOTS` naming the PNGs' folder (from the repository root, or
//! absolute): `ITER_SHOTS=design/04-shots/before cargo test -p iter-web shots_tests`.
//! In a scratch `$HOME` and config (`testutil::isolated_in`) it seeds `testutil::seed`, renders
//! each page through the router in process (no `iter serve`, no tmux), and shoots it with
//! headless Chrome on a scratch profile at 1280x900, light (`ITER_SHOTS_THEME=dark`: dark, task
//! 448; anything else or unset: light). `ITER_SHOTS_CHROME` names another Chrome binary.

use super::testutil::{DAY, PERIOD, Store, get, isolated_in, ok, seed, source};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const SHOTS: &str = "ITER_SHOTS";
pub(super) const CHROME: &str = "ITER_SHOTS_CHROME";
const THEME: &str = "ITER_SHOTS_THEME";
/// A fresh profile (`--user-data-dir`) must never ask the macOS keychain for Chrome Safe Storage.
const FLAGS: &str = "--headless=new --use-mock-keychain --password-store=basic --disable-gpu \
    --hide-scrollbars --no-first-run --no-default-browser-check --force-prefers-reduced-motion \
    --window-size=1280,900";
pub(super) const DEFAULT_CHROME: &str =
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

/// Every page section 3 of design/04 shows: file name, path (`{org}`... the seeded rows, `{DAY}`
/// and `{PERIOD}` the fixed ones), and the status when not 200.
const PAGES: &str = "
home /
projects /projects
boards /boards
agents /agents
instructions /instructions
settings /settings
board-agenda /board/{board}?date={DAY}
board-matrix /board/{board}/matrix
board-retrospective /board/{board}/retrospective?from={DAY}
board-info /board/{board}/info
board-settings /board/{board}/edit
board-empty /board/{empty_board}?date={DAY}
pick-agenda /board/{board}?date={DAY}&pick={unplaced}
pick-matrix /board/{board}/matrix?pick={unplaced}
org-info /org/{org}?tab=info
org-projects /org/{org}?tab=projects
org-tasks /org/{org}?tab=tasks
org-notes /org/{org}?tab=notes
org-report /org/{org}?tab=report&{PERIOD}
org-report-empty /org/{org}?tab=report&from=2025-01-01&to=2025-01-31
org-settings /org/{org}/edit
project-info /project/{app}?tab=info
project-tasks /project/{app}?tab=tasks
project-settings /project/{app}/edit
project-no-org /project/{loose}?tab=info
task-info /task/{task}
task-sessions /task/{task}?tab=sessions
task-settings /task/{task}/edit
modal-new-task /project/{app}?tab=tasks&new=task
modal-new-task-org /org/{org}?tab=tasks&new=task
modal-new-project /org/{org}?tab=projects&new=project
modal-new-session /task/{task}?tab=sessions&new=session
modal-share /org/{org}?tab=report&{PERIOD}&share=1
error-404 /task/999999 404
error-unmatched /nope 404
error-400 /task/abc 400
";

/// [`PAGES`] with the seeded ids filled in: (file name, path, status).
fn pages(s: &Store) -> Vec<(&'static str, String, u16)> {
    let ids = [
        ("{org}", s.org.to_string()),
        ("{app}", s.app.to_string()),
        ("{loose}", s.loose.to_string()),
        ("{board}", s.board.to_string()),
        ("{empty_board}", s.empty_board.to_string()),
        ("{task}", s.task.to_string()),
        ("{unplaced}", s.unplaced.to_string()),
        ("{DAY}", DAY.into()),
        ("{PERIOD}", PERIOD.into()),
    ];
    PAGES
        .lines()
        .filter(|l| !l.is_empty())
        .map(|line| {
            let mut words = line.split(' ');
            let (name, mut path) = (words.next().unwrap(), words.next().unwrap().to_string());
            for (key, value) in &ids {
                path = path.replace(key, value);
            }
            (name, path, words.next().map_or(200, |c| c.parse().unwrap()))
        })
        .collect()
}

/// The dark theme's media queries made to never match: light whatever the machine's setting.
pub(super) fn light(css: &str) -> String {
    css.replace("prefers-color-scheme:dark", "prefers-color-scheme:none")
        .replace("prefers-color-scheme: dark", "prefers-color-scheme:none")
}

/// Task 448: the dark theme's media queries made to always match (`@media all`).
pub(super) fn dark(css: &str) -> String {
    css.replace("@media (prefers-color-scheme:dark)", "@media all")
        .replace("@media (prefers-color-scheme: dark)", "@media all")
}

/// The page as a file next to `style.css` in the scratch home; the server's other assets (scripts, favicon) are
/// left out, so a shot shows the page as it is before any script runs.
pub(super) fn local(html: &str) -> String {
    html.replace("href=\"/style.css\"", "href=\"style.css\"")
}

pub(super) fn shoot(chrome: &str, profile: &Path, html: &Path, png: &Path) -> Result<(), String> {
    let out = Command::new(chrome)
        .args(FLAGS.split_whitespace())
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--screenshot={}", png.display()))
        .arg(format!("file://{}", html.display()))
        .output()
        .map_err(|e| format!("{chrome}: {e}"))?;
    let why = String::from_utf8_lossy(&out.stderr);
    (out.status.success() && png.exists())
        .then_some(())
        .ok_or_else(|| format!("{}: {why}", png.display()))
}

pub(super) fn target(value: &std::ffi::OsStr) -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join(value)
}

#[test]
fn every_page_of_design_04_is_screenshotted() {
    let Some(value) = std::env::var_os(SHOTS) else {
        return;
    };
    if isolated_in(
        module_path!(),
        "every_page_of_design_04_is_screenshotted",
        None,
    ) {
        return;
    }
    let out = target(&value);
    std::fs::create_dir_all(&out).expect("the shots folder");
    let home = PathBuf::from(std::env::var_os("HOME").expect("the scratch home"));
    let css = ok("/style.css");
    let dark_theme = std::env::var(THEME).is_ok_and(|t| t == "dark");
    let css = if dark_theme { dark(&css) } else { light(&css) };
    std::fs::write(home.join("style.css"), css).expect("style.css");
    let store = seed(&home);
    let chrome = std::env::var(CHROME).unwrap_or_else(|_| DEFAULT_CHROME.into());
    let profile = home.join("chrome");
    let mut problems = Vec::new();
    for (name, path, status) in pages(&store) {
        let page = get(&path);
        if page.status.as_u16() != status {
            problems.push(format!("{name} {path}: {} not {status}", page.status));
        }
        let html = home.join(format!("{name}.html"));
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
/// and nothing else changes.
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
    let css = source("base.css");
    assert!(
        css.contains("prefers-color-scheme:dark"),
        "base.css has a dark theme"
    );
    assert!(
        !dark(&css).contains("prefers-color-scheme"),
        "a dark query is left in the dark shots' stylesheet"
    );
}
