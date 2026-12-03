//! The router test harness every web test shares: a test that reads or writes the config or the
//! database runs again in a child process of this test binary whose `$XDG_CONFIG_HOME` and
//! `$HOME` are a scratch folder ([`isolated_in`]), then drives the real [`router`] in process
//! (no socket) with [`send`], [`get`] or [`post`]. The user's own `iter.yaml`, database and
//! tmux server are never read or written (wiki: `web-router-tests-run-on-a-scratch-config`).

use crate::router;
use std::{path::Path, process::Command};
use topcoat::router::{Body, Method, StatusCode, request::Request, to_bytes};

/// Set in the child: the test body runs there.
const CHILD: &str = "ITER_WEB_TEST_CHILD";

pub(crate) const HOST: &str = "127.0.0.1:3000";
pub(crate) const ORIGIN: &str = "http://127.0.0.1:3000";

/// What a browser's `<form method="post">` sends from one of this server's tabs.
pub(crate) const FROM_A_TAB: [(&str, &str); 6] = [
    ("host", HOST),
    ("origin", ORIGIN),
    ("sec-fetch-site", "same-origin"),
    ("sec-fetch-mode", "navigate"),
    ("sec-fetch-dest", "document"),
    ("content-type", "application/x-www-form-urlencoded"),
];

/// In the parent: runs test `name` of `module` (that file's `module_path!()`) again in a child
/// whose config folder is a scratch one holding `yaml` as `iter.yaml` (none if `None`), asserts
/// it passed, and returns `true` (the caller then returns). In the child: `false`, and the caller
/// runs its body.
pub(crate) fn isolated_in(module: &str, name: &str, yaml: Option<&str>) -> bool {
    isolated_with(module, name, yaml, &[])
}

/// [`isolated_in`] with `env` also set in the child (a `TZ`, say).
pub(crate) fn isolated_with(
    module: &str,
    name: &str,
    yaml: Option<&str>,
    env: &[(&str, &str)],
) -> bool {
    if std::env::var_os(CHILD).is_some() {
        iter_core::config::load().expect("the scratch config loads");
        return false;
    }
    let home = iter_core::fixtures::scratch(&format!("web-{name}"));
    let config_home = home.join("config");
    let dir = config_home.join("iter");
    std::fs::create_dir_all(&dir).expect("scratch config folder");
    if let Some(yaml) = yaml {
        std::fs::write(dir.join("iter.yaml"), yaml).expect("scratch config");
    }
    let module = module.split_once("::").map_or("", |(_, m)| m);
    let test = format!("{module}::{name}");
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env("XDG_CONFIG_HOME", &config_home)
        .env("HOME", &home)
        // a tmux the code asks (the tasks' states list the sessions) finds no server: its
        // socket would be in the scratch home, never the user's
        .env("TMUX_TMPDIR", &home)
        .env_remove("TMUX")
        .envs(env.iter().copied())
        .output()
        .expect("the test binary runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let saved = read(&dir.join("iter.yaml"));
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{test} in a scratch config folder failed:\n--- stdout\n{stdout}\n--- stderr\n{stderr}\n--- iter.yaml\n{saved}"
    );
    true
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// A script of the pages run under node by its harness: `harness` (`tests/<x>_js/harness.js`)
/// against `script` (`src/...js`), both from the crate's folder.
pub(crate) struct NodeHarness {
    pub harness: &'static str,
    pub script: &'static str,
}

impl NodeHarness {
    /// `node <harness> <script> <args>`; `None` (the caller skips and says so) when node is not
    /// installed.
    fn run(&self, args: &[&str]) -> Option<std::process::Output> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let script = dir.join(self.script);
        assert!(script.exists(), "{} does not exist", script.display());
        match Command::new("node")
            .arg(dir.join(self.harness))
            .arg(&script)
            .args(args)
            .output()
        {
            Ok(out) => Some(out),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => panic!("node runs: {e}"),
        }
    }

    /// Runs scenario `name` of the harness; passes when it prints `ok`. Skipped, and says so,
    /// when node is not installed.
    pub fn scenario(&self, name: &str) {
        let Some(out) = self.run(&[name]) else {
            eprintln!(
                "node is not installed: the {} scenario {name} is skipped",
                self.script
            );
            return;
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.trim_end().ends_with("ok"),
            "{}, {name}:\n{stdout}{stderr}",
            self.script
        );
    }

    /// The harness's `--list` is exactly `tested`, so no scenario is left without a test.
    pub fn lists(&self, tested: &[&str]) {
        let Some(out) = self.run(&["--list"]) else {
            eprintln!("node is not installed: skipped");
            return;
        };
        let mut listed: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        listed.sort();
        let mut tested: Vec<String> = tested.iter().map(|s| s.to_string()).collect();
        tested.sort();
        assert_eq!(listed, tested);
    }
}

/// The scratch database of the child (after [`isolated_in`]).
pub(crate) fn db() -> iter_core::db::Db {
    let path = iter_core::config::config()
        .db_path()
        .expect("a scratch database path");
    iter_core::db::Db::open(path).expect("opens")
}

/// An organization named `name` in the scratch database: its id.
pub(crate) fn org(name: &str) -> i64 {
    use iter_core::models::{Organization, Settings};
    db().insert(&Organization {
        name: name.into(),
        ..Organization::template(&Settings::default())
    })
    .expect("org inserts")
}

/// A board named `board` holding one project named `project` (in `org`, if any): (board,
/// project). The setup the board, agenda and matrix tests share.
pub(crate) fn board_with_a_project(board: &str, project: &str, org: Option<i64>) -> (i64, i64) {
    let db = db();
    let board = db
        .insert(&iter_core::fixtures::board(board))
        .expect("board inserts");
    let project = db
        .insert(&iter_core::models::Project {
            board_id: Some(board),
            organization_id: org,
            ..iter_core::fixtures::project(project)
        })
        .expect("project inserts");
    (board, project)
}

pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl Answer {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub(crate) fn cookies(&self) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k == "set-cookie")
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// The page with its `<main>` cut out: the frame around it, where the toasts live.
    pub(crate) fn outside_main(&self) -> String {
        let start = self.body.find("<main").expect("a page with a <main>");
        let end = self.body.find("</main>").expect("a closed <main>");
        format!("{}{}", &self.body[..start], &self.body[end..])
    }
}

/// Any request through the real router, in process.
pub(crate) fn send(method: Method, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
    let mut req = Request::builder().method(method).uri(path);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let req = req.body(Body::from(body.to_string())).expect("a request");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(async {
            let response = router().handle(req).await;
            let status = response.status();
            let headers = response
                .headers()
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
                .collect();
            let bytes = to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap_or_default();
            Answer {
                status,
                headers,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            }
        })
}

pub(crate) fn get(path: &str) -> Answer {
    send(Method::GET, path, &[("host", HOST)], "")
}

/// The body of a page that answers 200 (else the test fails with what it got).
pub(crate) fn ok(path: &str) -> String {
    let page = get(path);
    assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    page.body
}

/// A POST from a tab on `referer` (`None`: no `Referer`), as a form (`navigate`) or a
/// script's `fetch` (`cors`).
pub(crate) fn post(path: &str, body: &str, mode: &str, referer: Option<&str>) -> Answer {
    let mut headers: Vec<(&str, &str)> = FROM_A_TAB
        .iter()
        .copied()
        .map(|(k, v)| {
            if k == "sec-fetch-mode" {
                (k, mode)
            } else {
                (k, v)
            }
        })
        .collect();
    if let Some(referer) = referer {
        headers.push(("referer", referer));
    }
    send(Method::POST, path, &headers, body)
}

/// A page's HTML, read by a plain scan: enough for the checks below, whose markup topcoat writes
/// in one shape (`name="value"`, double quotes).
pub(crate) struct Html<'a>(pub(crate) &'a str);

impl<'a> Html<'a> {
    /// Every opening tag `<name ...>`: (where it starts, its text up to the `>`).
    pub(crate) fn tags(&self, name: &str) -> Vec<(usize, &'a str)> {
        let html = self.0;
        let open = format!("<{name}");
        html.match_indices(&open)
            .filter(|(at, _)| {
                html[at + open.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_whitespace() || c == '>' || c == '/')
            })
            .map(|(at, _)| {
                let end = html[at..].find('>').map_or(html.len(), |e| at + e + 1);
                (at, &html[at..end])
            })
            .collect()
    }

    pub(crate) fn count(&self, name: &str) -> usize {
        self.tags(name).len()
    }

    /// The element opening at `at` (a `<name ...>` tag), up to its matching close tag.
    pub(crate) fn element(&self, at: usize, name: &str) -> &'a str {
        let html = self.0;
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

    /// The value of attribute `name` in the opening tag `tag`.
    pub(crate) fn attr(tag: &'a str, name: &str) -> Option<&'a str> {
        let key = format!("{name}=\"");
        tag.match_indices(&key)
            .find(|(at, _)| tag[..*at].ends_with(char::is_whitespace))
            .map(|(at, _)| {
                let rest = &tag[at + key.len()..];
                &rest[..rest.find('"').unwrap_or(rest.len())]
            })
            .or_else(|| {
                // a bare attribute (`required`)
                tag.split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                    .any(|w| w == name)
                    .then_some("")
            })
    }

    /// Whether the control at `at` sits inside a `<label>` still open there.
    pub(crate) fn wrapped_in_a_label(&self, at: usize) -> bool {
        let before = &self.0[..at];
        let opened = self.tags("label").into_iter().rfind(|(l, _)| *l < at);
        opened.is_some_and(|(l, _)| !before[l..].contains("</label>"))
    }

    /// The controls a person fills in (not hidden, not a button) that no label names: a
    /// `<label for>`, a wrapping `<label>`, `aria-label` or `aria-labelledby`.
    pub(crate) fn unlabelled(&self) -> Vec<&'a str> {
        let fors: Vec<&str> = self
            .tags("label")
            .into_iter()
            .filter_map(|(_, t)| Html::attr(t, "for"))
            .collect();
        ["input", "select", "textarea"]
            .into_iter()
            .flat_map(|name| self.tags(name))
            .filter(|(_, tag)| {
                !matches!(
                    Html::attr(tag, "type"),
                    Some("hidden" | "submit" | "button" | "reset" | "image")
                )
            })
            .filter(|(at, tag)| {
                let named = Html::attr(tag, "aria-label").is_some_and(|l| !l.trim().is_empty())
                    || Html::attr(tag, "aria-labelledby").is_some_and(|l| !l.is_empty())
                    || Html::attr(tag, "id").is_some_and(|id| !id.is_empty() && fors.contains(&id));
                !named && !self.wrapped_in_a_label(*at)
            })
            .map(|(_, tag)| tag)
            .collect()
    }

    /// The `<nav>` blocks with more than one `aria-current="page"`.
    pub(crate) fn navs_with_two_currents(&self) -> Vec<&'a str> {
        self.tags("nav")
            .into_iter()
            .filter_map(|(at, _)| {
                let rest = &self.0[at..];
                let block = &rest[..rest.find("</nav>").unwrap_or(rest.len())];
                (block.matches("aria-current=\"page\"").count() > 1).then_some(block)
            })
            .collect()
    }

    /// The page's form posting to `action`, as a browser sends it with `field` set to `value`:
    /// the named inputs (a box only if checked), each select's chosen option and the textareas.
    pub(crate) fn filled_with(&self, action: &str, field: &str, value: &str) -> String {
        let html = self.0;
        let (start, _) = self
            .tags("form")
            .into_iter()
            .find(|(_, t)| Html::attr(t, "action") == Some(action))
            .unwrap_or_else(|| panic!("a form posting to {action}"));
        let end = start + html[start..].find("</form>").expect("a closed form");
        let form = Html(&html[..end]);
        let mut pairs: Vec<(String, String)> = Vec::new();
        let inside = |at: usize| at > start;
        for (at, tag) in form.tags("input") {
            let (Some(name), true) = (Html::attr(tag, "name"), inside(at)) else {
                continue;
            };
            let kind = Html::attr(tag, "type").unwrap_or("text");
            if matches!(kind, "checkbox" | "radio") && Html::attr(tag, "checked").is_none() {
                continue;
            }
            if matches!(kind, "submit" | "button") {
                continue;
            }
            pairs.push((name.into(), Html::attr(tag, "value").unwrap_or("").into()));
        }
        for (at, tag) in form.tags("textarea") {
            if let (Some(name), true) = (Html::attr(tag, "name"), inside(at)) {
                let body = &html[at + tag.len()..];
                let text = &body[..body.find("</textarea>").unwrap_or(0)];
                pairs.push((name.into(), text.into()));
            }
        }
        for (at, tag) in form.tags("select") {
            if let (Some(name), true) = (Html::attr(tag, "name"), inside(at)) {
                let body = &html[at..];
                let body = &body[..body.find("</select>").unwrap_or(body.len())];
                let options = Html(body).tags("option");
                let chosen = options
                    .iter()
                    .find(|(_, o)| Html::attr(o, "selected").is_some())
                    .or(options.first())
                    .and_then(|(_, o)| Html::attr(o, "value"))
                    .unwrap_or("");
                pairs.push((name.into(), chosen.into()));
            }
        }
        for pair in pairs.iter_mut().filter(|(k, _)| k == field) {
            pair.1 = value.into();
        }
        // the markup's entities back to text (a value topcoat escaped)
        let text = |v: &str| {
            v.replace("&quot;", "\"")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        };
        pairs
            .iter()
            .map(|(k, v)| {
                format!(
                    "{}={}",
                    iter_core::text::percent_encode(k, b"-._~"),
                    iter_core::text::percent_encode(&text(v), b"-._~")
                )
            })
            .collect::<Vec<_>>()
            .join("&")
    }

    /// What is wrong with the page's frame and controls (empty: nothing).
    pub(crate) fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let h1 = self.count("h1");
        if h1 != 1 {
            out.push(format!("{h1} <h1>"));
        }
        let mains: Vec<_> = self.tags("main");
        if mains.len() != 1 || Html::attr(mains[0].1, "id") != Some("main") {
            out.push(format!("no single main#main: {mains:?}"));
        }
        if !self.0.contains("href=\"#main\"") {
            out.push("no skip link to #main".into());
        }
        let lang = self
            .tags("html")
            .first()
            .and_then(|(_, t)| Html::attr(t, "lang"));
        if lang.is_none_or(str::is_empty) {
            out.push("no <html lang>".into());
        }
        // one document shell, the title in its head (a11y F7, task 440)
        for shell in ["html", "head", "body", "title"] {
            let n = self.count(shell);
            if n != 1 {
                out.push(format!("{n} <{shell}>"));
            }
        }
        let head = self.tags("head").first().map(|(at, _)| *at);
        let head_end = self.0.find("</head>");
        let in_head = |at: usize| head.is_some_and(|h| h < at) && head_end.is_some_and(|e| at < e);
        for (at, _) in self.tags("title") {
            if !in_head(at) {
                out.push("<title> outside <head>".into());
            }
        }
        for control in self.unlabelled() {
            out.push(format!("unlabelled {control}"));
        }
        for nav in self.navs_with_two_currents() {
            out.push(format!("two aria-current=\"page\" in {nav}"));
        }
        out
    }
}

/// The text of a fragment: its tags dropped, the entities topcoat writes decoded, the spaces
/// collapsed.
pub(crate) fn text(fragment: &str) -> String {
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

/// The source file at `path` under `src`.
pub(crate) fn source(path: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(path);
    std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}

/// The `selector { declarations }` rules of a stylesheet, those inside `@media` included (with
/// their own selector); the `@` rules themselves are left out.
pub(crate) fn rules(css: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (open, _) in css.match_indices('{') {
        let before = &css[..open];
        let start = before.rfind(['{', '}']).map_or(0, |i| i + 1);
        let selector = before[start..].trim();
        // a comment before the selector
        let selector = selector
            .rsplit("*/")
            .next()
            .unwrap_or(selector)
            .trim()
            .to_string();
        if selector.starts_with('@') {
            continue;
        }
        let body = &css[open + 1..];
        let end = body.find('}').unwrap_or(body.len());
        out.push((selector, body[..end].to_string()));
    }
    out
}

/// Every `.{ext}` file under `src/{dir}` (`""` for all of `src`), sorted: `(path under src, text)`,
/// the test files (`*_tests.rs`, `testutil.rs`) left out. For the scans that hold the source to a
/// rule (task 454).
pub(crate) fn sources(dir: &str, ext: &str) -> Vec<(String, String)> {
    fn walk(path: &Path, root: &Path, ext: &str, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .map(|e| e.expect("an entry").path())
            .collect();
        entries.sort();
        for path in entries {
            let name = path
                .strip_prefix(root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                walk(&path, root, ext, out);
            } else if path.extension().is_some_and(|e| e == ext)
                && !name.ends_with("_tests.rs")
                && name != "testutil.rs"
            {
                let text = std::fs::read_to_string(&path).expect("the source reads");
                out.push((name, text));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&root.join(dir), &root, ext, &mut out);
    out
}

// ---------------------------------------------------------------- the seeded store

use iter_core::models::{
    Board, Duration, IMPORTANT_TAG, Organization, Project, Session, Settings, Tag, Task,
    TaskStatus, URGENT_TAG,
};

/// The day the agenda shows and the report's period: fixed, so two runs draw the same pages.
pub(crate) const DAY: &str = "2026-12-02";
pub(crate) const PERIOD: &str = "from=2026-11-01&to=2026-12-31";

/// The ids of the seeded rows the pages are about (the screenshots and `consistency_tests`).
pub(crate) struct Store {
    pub(crate) org: i64,
    pub(crate) app: i64,
    pub(crate) loose: i64,
    pub(crate) board: i64,
    pub(crate) empty_board: i64,
    pub(crate) task: i64,
    pub(crate) unplaced: i64,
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
/// important, urgent, neither, placed in the matrix, done (one in the shown day's 08:00 hour, done
/// 20 minutes late); sessions in the report's period.
pub(crate) fn seed(home: &Path) -> Store {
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
    let shipped = task(
        app,
        "Ship 1.2",
        |t| t.status = TaskStatus::Done,
        &[IMPORTANT_TAG],
    );
    // task 152: a task done on the shown day stays in its hour, and the retrospective has dated
    // completions (fixed, not the trigger's now, so two runs draw the same pages)
    let reviewed = task(
        app,
        "Review the crash reports",
        |t| {
            t.status = TaskStatus::Done;
            t.start_time = Some(at(&format!("{DAY} 08:00")));
            t.duration = Some(Duration(60));
        },
        &[URGENT_TAG],
    );
    let raw = rusqlite::Connection::open(
        iter_core::config::config()
            .db_path()
            .expect("a scratch database path"),
    )
    .expect("opens");
    for (done_at, id) in [
        (format!("{DAY} 09:20"), reviewed),
        ("2026-12-01 16:40".to_string(), shipped),
    ] {
        raw.execute(
            "UPDATE tasks SET done_at = ?1 WHERE id = ?2",
            rusqlite::params![done_at, id],
        )
        .expect("dated");
    }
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

/// The day of [`page_files`]' daily notes and chat transcript.
pub(crate) const FILES_DAY: &str = "2026-12-01";
/// The name of [`page_files`]' instruction, task note and sketch.
pub(crate) const FILES_NAME: &str = "seeded";

/// What the agent, instruction, note and chat pages show, for `task` of `project` of `org`, each
/// with `title` and `text` (markdown): run 1 of instruction [`FILES_NAME`] on the task (its log
/// and prompt), that instruction (description and body), a note and a sketch of the task named
/// [`FILES_NAME`], a daily note of [`FILES_DAY`] for the org and the project (each given its own
/// notes folder) and a chat transcript of that day (`title` said, `text` answered on one line).
/// All under the scratch config folder (task 437).
pub(crate) fn page_files(org: i64, project: i64, task: i64, title: &str, text: &str) {
    let db = db();
    let config = iter_core::config::config_dir().expect("the scratch config folder");
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        std::fs::write(path, text).expect("written");
    };
    let (org_notes, project_notes) = (config.join("org-notes"), config.join("project-notes"));
    let mut o: Organization = db.get(org).expect("reads").expect("the org");
    o.notes_path = org_notes.display().to_string();
    db.update(org, &o).expect("org updates");
    let mut p: Project = db.get(project).expect("reads").expect("the project");
    p.notes_path = project_notes.display().to_string();
    db.update(project, &p).expect("project updates");
    // single quotes: YAML keeps a title with `"`, `<`, `&` as it is, and `''` is a quote in it
    let quoted = format!("'{}'", title.replace('\'', "''"));
    let note = format!("title: {quoted}\n---\n\n{title}\n\n{text}\n");
    for dir in [&org_notes, &project_notes] {
        write(&dir.join(format!("{FILES_DAY}.md")), &note);
    }
    // the task's folder, found after the notes paths it may follow
    let t: Task = db.get(task).expect("reads").expect("the task");
    let dir = iter_core::agent::taskdir::of(&db, &p, &t).expect("the task folder");
    dir.ensure().expect("the folder is made");
    let page = format!("# {title}\n\n{text}\n");
    write(&dir.notes_dir().join(format!("{FILES_NAME}.md")), &page);
    write(&dir.sketches_dir().join(format!("{FILES_NAME}.md")), &page);
    dir.write_run(&iter_core::fixtures::run(1, FILES_NAME))
        .expect("the run is written");
    write(&dir.run_log_path(1), &page);
    write(&dir.run_prompt_path(1), &page);
    write(
        &config.join("instructions").join(format!("{FILES_NAME}.md")),
        &format!("---\ndescription: {quoted}\n---\n\n{title}\n\n{text}\n"),
    );
    let transcripts = iter_core::config::config()
        .transcripts_dir()
        .expect("a transcripts folder");
    let answer = text.split_whitespace().collect::<Vec<_>>().join(" ");
    write(
        &transcripts.join(FILES_DAY).join("0900.md"),
        &format!("# {FILES_DAY} 09:00\n\n- 09:00:00 {title}\n- 09:00:03 **iter:** {answer}\n"),
    );
}
