//! Task 176: values that must match live in one place each (doc/review_dry.md F5-F9, F12, F13,
//! F15). Most tests scan the non-test sources (`testutil::sources`, `#[cfg(test)]` modules blanked
//! out) and fail with `file:line` of each copy; each asserts it scanned files, so a moved folder
//! cannot make it pass by reading nothing. R6 also measures the sticky heights in headless Chrome
//! when one is installed (and says loudly when it skipped).

use super::{
    shots_tests::{CHROME, DEFAULT_CHROME, FLAGS},
    testutil::{CHILD as TEST_CHILD, DAY, get, isolated_in, ok, rules, seed, source, sources},
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

/// The sources under `dir` with extension `ext`, their top-level `#[cfg(test)] mod ... { }`
/// blanked (line numbers kept): `(path under src, text)`. At least one, or the scan is void.
fn scanned(dir: &str, ext: &str) -> Vec<(String, String)> {
    let files: Vec<_> = sources(dir, ext)
        .into_iter()
        .map(|(name, text)| (name, without_test_modules(&text)))
        .collect();
    assert!(!files.is_empty(), "no .{ext} file under src/{dir}");
    files
}

/// `text` with every top-level `#[cfg(test)]` module (from the attribute to its closing `}` at
/// column 0) replaced by empty lines.
fn without_test_modules(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let opens_module = lines[i] == "#[cfg(test)]"
            && lines
                .get(i + 1)
                .is_some_and(|l| l.starts_with("mod ") && l.ends_with('{'));
        if opens_module {
            while i < lines.len() && lines[i] != "}" {
                out.push("");
                i += 1;
            }
        }
        if i < lines.len() {
            out.push(if opens_module { "" } else { lines[i] });
        }
        i += 1;
    }
    out.join("\n")
}

/// `file:line: text` of every line of `files` holding one of `needles`.
fn lines_with_any(files: &[(String, String)], needles: &[&str]) -> Vec<String> {
    files
        .iter()
        .flat_map(|(name, text)| {
            text.lines()
                .enumerate()
                .filter(|(_, line)| needles.iter().any(|n| line.contains(n)))
                .map(move |(n, line)| format!("{name}:{}: {}", n + 1, line.trim()))
        })
        .collect()
}

fn others(files: Vec<(String, String)>, allowed: &[&str]) -> Vec<(String, String)> {
    files
        .into_iter()
        .filter(|(name, _)| !allowed.contains(&name.as_str()))
        .collect()
}

#[test]
fn the_scan_blanks_test_modules_and_keeps_line_numbers() {
    let text = "a\n#[cfg(test)]\nmod tests {\n    x\n}\nb\n#[cfg(test)]\npub fn keep() {}";
    let out = without_test_modules(text);
    assert_eq!(out.lines().count(), text.lines().count());
    assert!(!out.contains('x') && out.contains("keep") && out.ends_with("keep() {}"));
    assert_eq!(out.lines().nth(5), Some("b"));
}

// ---------------------------------------------------------------- R1, R2: query parameters

/// The query parameters' names, written once in `url.rs`.
const PARAMS: [&str; 9] = [
    "side", "pick", "moved", "new", "tab", "q", "from", "to", "date",
];

/// R1: a view's hidden or visible field, a `page_url` tuple and a reader name a parameter (and the
/// `side=off`, `new=task|project` values) through `url.rs`'s constants, never a literal of its
/// own: `name=(url::SIDE)`, `(url::TAB, ...)`, `url::is_folded(...)`, `Some(url::NEW_TASK)`.
#[test]
fn query_parameters_are_named_only_in_url_rs() {
    let files = others(scanned("", "rs"), &["url.rs"]);
    let mut needles: Vec<String> = PARAMS
        .iter()
        .flat_map(|p| [format!("name=\"{p}\""), format!("(\"{p}\",")])
        .collect();
    needles.extend(
        [
            "Some(\"off\")",
            "value=\"off\"",
            "Some(\"task\")",
            "Some(\"project\")",
            "new.as_deref() == Some(\"",
            ".new == Some(\"",
            "PICK: &'static str = \"pick\"",
        ]
        .map(String::from),
    );
    let needles: Vec<&str> = needles.iter().map(String::as_str).collect();
    let wrong = lines_with_any(&files, &needles);
    assert!(
        wrong.is_empty(),
        "a query parameter or its value spelled outside url.rs:\n{}",
        wrong.join("\n")
    );
}

/// R2: the agenda and the matrix read one `BoardQuery { pick, moved, side }`, not a struct each.
#[test]
fn the_board_pages_share_one_query() {
    let files = scanned("", "rs");
    let wrong = lines_with_any(&files, &["struct AgendaQuery", "struct MatrixQuery"]);
    assert!(
        wrong.is_empty(),
        "a board page's own query:\n{}",
        wrong.join("\n")
    );
    let shared = lines_with_any(&files, &["struct BoardQuery"]);
    assert_eq!(shared.len(), 1, "one struct BoardQuery: {shared:?}");
}

// ---------------------------------------------------------------- R3, R4: iter-core's constants

/// R3: the matrix's backlog target is iter-core's `BACKLOG_TARGET`, not a `"left"` of its own.
#[test]
fn the_matrix_names_the_backlog_target_once() {
    let files: Vec<_> = scanned("pages/board", "rs")
        .into_iter()
        .filter(|(name, _)| name == "pages/board/matrix.rs")
        .collect();
    assert_eq!(files.len(), 1, "pages/board/matrix.rs is scanned");
    let wrong = lines_with_any(&files, &["\"left\""]);
    assert!(
        wrong.is_empty(),
        "the backlog target spelled in the matrix page:\n{}",
        wrong.join("\n")
    );
}

/// The non-test text of iter-core's `src/{path}`.
fn core_source(path: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../iter-core/src")
        .join(path);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    without_test_modules(&text)
}

/// R4: a day's 24 hours are iter-core's `HOURS` (the `Day` struct and the agenda's labels), and a
/// task dropped on an hour gets the model's `DEFAULT_DURATION`, not a `Duration(60)` of its own.
#[test]
fn the_hours_and_the_default_duration_are_named_once() {
    let mut files = vec![(
        "iter-core/src/front/day.rs".to_string(),
        core_source("front/day.rs"),
    )];
    files.extend(scanned("pages/board", "rs"));
    files.extend(scanned("ui", "rs"));
    let wrong = lines_with_any(&files, &["; 24]", "0..24", "Duration(60)"]);
    assert!(
        wrong.is_empty(),
        "hours per day or the default duration spelled by hand:\n{}",
        wrong.join("\n")
    );
}

// ---------------------------------------------------------------- R5: the calendar icon

/// R5: the date field's calendar icon is `--cal-w` wide after a `--cal-gap` margin, declared once
/// on `input[type=date]` in `ui/control.css`; the indicator rule uses them and `org.js` reads them
/// with `getComputedStyle`, not `edge - 14 - 8`.
#[test]
fn the_calendar_icon_size_is_read_from_css() {
    let css = source("ui/control.css");
    let rules = rules(&css);
    assert!(!rules.is_empty(), "ui/control.css has rules");
    let declared = rules.iter().any(|(selector, body)| {
        selector.contains("input[type=date]")
            && !selector.contains("::")
            && body.contains("--cal-w:14px")
            && body.contains("--cal-gap:8px")
    });
    assert!(
        declared,
        "an input[type=date] rule declares --cal-w:14px and --cal-gap:8px"
    );
    let indicator = rules
        .iter()
        .find(|(s, _)| s == "input[type=date]::-webkit-calendar-picker-indicator")
        .map(|(_, body)| body.as_str())
        .expect("the indicator rule");
    for token in ["var(--cal-w)", "var(--cal-gap)"] {
        assert!(indicator.contains(token), "the indicator rule uses {token}");
    }
    assert!(
        !indicator.contains("14px") && !indicator.contains("8px"),
        "the indicator rule keeps a literal size: {indicator}"
    );
    let js = source("pages/org/org.js");
    assert!(!js.contains("14 - 8"), "org.js hard-codes the icon's size");
    for token in ["--cal-w", "--cal-gap", "getPropertyValue"] {
        assert!(js.contains(token), "org.js reads {token}");
    }
}

// ---------------------------------------------------------------- R6: the sticky heights

/// The `src` of every `<script>` of a page.
fn script_paths(html: &str) -> Vec<String> {
    html.match_indices("<script src=\"")
        .map(|(at, m)| {
            let rest = &html[at + m.len()..];
            rest[..rest.find('"').expect("a closed src")].to_string()
        })
        .collect()
}

/// The `--sticky-head-h` / `--pickbar-h` the page publishes, and the element's real height, as
/// Chrome measures them after `extra` CSS changed the element's height: one `name=value;` line
/// per measure in the dumped DOM's `data-measured`.
const PROBE: &str = r#"<script>addEventListener("load",function(){setTimeout(function(){
var root=document.documentElement,cs=getComputedStyle(root),out=[];
[[".sticky-head","--sticky-head-h"],[".pickbar","--pickbar-h"]].forEach(function(p){
var el=document.querySelector(p[0]);if(!el)return;
out.push(p[1]+"="+parseFloat(cs.getPropertyValue(p[1]))+"/"+el.getBoundingClientRect().height);});
document.body.setAttribute("data-measured",out.join(";"));},500);});</script>"#;

/// The page with its scripts and stylesheet as files next to it (`/x.js` read through the router),
/// `extra` CSS and the probe added; Chrome's dump of the DOM after the probe ran.
fn measure(chrome: &str, dir: &Path, name: &str, path: &str, extra: &str) -> String {
    let page = get(path);
    assert_eq!(page.status.as_u16(), 200, "{path}");
    std::fs::write(dir.join("style.css"), ok("/style.css")).expect("the stylesheet");
    let mut html = page
        .body
        .replace("href=\"/style.css\"", "href=\"style.css\"");
    for src in script_paths(&page.body) {
        let file = src.trim_start_matches('/');
        std::fs::write(dir.join(file), ok(&src)).expect("the script");
        html = html.replace(&format!("src=\"{src}\""), &format!("src=\"{file}\""));
    }
    let html = html.replace("</head>", &format!("<style>{extra}</style>{PROBE}</head>"));
    let file = dir.join(format!("{name}.html"));
    std::fs::write(&file, html).expect("the page");
    let out = Command::new(chrome)
        .args(FLAGS.split_whitespace())
        .arg(format!("--user-data-dir={}", dir.join("chrome").display()))
        .args(["--dump-dom", "--virtual-time-budget=3000"])
        .arg(format!("file://{}", file.display()))
        .output()
        .expect("chrome runs");
    let dom = String::from_utf8_lossy(&out.stdout).to_string();
    let at = dom.find("data-measured=\"").unwrap_or_else(|| {
        panic!(
            "{name}: the probe did not run:\n{}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let rest = &dom[at + "data-measured=\"".len()..];
    rest[..rest.find('"').expect("closed")].to_string()
}

/// R6: `--sticky-head-h` and `--pickbar-h` are published from the real `.sticky-head` and
/// `.pickbar` by a `ResizeObserver` in a script the agenda (with and without a pick) loads; with
/// headless Chrome present each published height equals the element's, after the element was
/// made taller than the CSS fallback (76px, 164px). Skipped, and says so, without Chrome.
#[test]
fn the_sticky_heights_are_measured_not_guessed() {
    let chrome = std::env::var(CHROME).unwrap_or_else(|_| DEFAULT_CHROME.into());
    let has_chrome = Path::new(&chrome).exists();
    if !has_chrome && std::env::var_os(TEST_CHILD).is_none() {
        // Said by the parent, whose stderr is the terminal's: the child's goes into the parent's
        // `output()` and is never shown. Straight to the handle, not `eprintln!`: the harness
        // captures the macros' output of a passing test, and a skip nobody sees reads as a pass.
        use std::io::Write;
        let _ = writeln!(
            std::io::stderr(),
            "SKIPPED the Chrome half of R6: no Chrome at {chrome} (set {CHROME})"
        );
    }
    if isolated_in(
        module_path!(),
        "the_sticky_heights_are_measured_not_guessed",
        None,
    ) {
        return;
    }
    let home = PathBuf::from(std::env::var_os("HOME").expect("the scratch home"));
    let store = seed(&home);
    let agenda = format!("/board/{}?date={DAY}", store.board);
    let pick = format!("{agenda}&pick={}", store.unplaced);
    for (path, element) in [(&agenda, "sticky-head"), (&pick, "pickbar")] {
        let page = get(path);
        assert!(page.body.contains(element), "{path} has a .{element}");
        let property = format!("--{element}-h");
        let publishes = script_paths(&page.body).into_iter().any(|src| {
            let js = ok(&src);
            js.contains("ResizeObserver") && js.contains(&property)
        });
        assert!(
            publishes,
            "{path}: no script it loads publishes {property} from a ResizeObserver"
        );
    }
    if !has_chrome {
        // the parent said so before running this child
        return;
    }
    let dir = home.join("r6");
    std::fs::create_dir_all(&dir).expect("the shots folder");
    let mut wrong = Vec::new();
    for (name, path, extra, property) in [
        (
            "agenda",
            &agenda,
            ".sticky-head{min-height:230px}",
            "--sticky-head-h",
        ),
        ("pick", &pick, ".pickbar{min-height:310px}", "--pickbar-h"),
    ] {
        let measured = measure(&chrome, &dir, name, path, extra);
        let Some(pair) = measured
            .split(';')
            .find_map(|m| m.strip_prefix(&format!("{property}=")))
        else {
            wrong.push(format!(
                "{name}: nothing measured for {property}: {measured:?}"
            ));
            continue;
        };
        let (published, real) = pair.split_once('/').expect("published/real");
        let (published, real): (f64, f64) = (
            published.parse().unwrap_or(f64::NAN),
            real.parse().expect("a height"),
        );
        if published.is_nan() || (published - real).abs() > 1.0 {
            wrong.push(format!(
                "{name}: {property} is {published}px, the element is {real}px"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- R7: breakpoints

/// The media-query widths and heights the stylesheets may use; base.css's comment lists them.
const BREAKPOINTS: [&str; 6] = [
    "max-width:900px",
    "max-width:700px",
    "max-width:600px",
    "max-width:420px",
    "min-width:901px",
    "max-height:600px",
];

/// Every `(feature:Npx)` of the `@media` queries in `css` not in [`BREAKPOINTS`], with its line.
fn stray_breakpoints(css: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (at, _) in css.match_indices("@media") {
        let query = &css[at..at + css[at..].find('{').unwrap_or(css.len() - at)];
        for part in query.split('(').skip(1) {
            let feature: String = part
                .split(')')
                .next()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            if feature.ends_with("px") && !BREAKPOINTS.contains(&feature.as_str()) {
                out.push((css[..at].matches('\n').count() + 1, feature));
            }
        }
    }
    out
}

#[test]
fn the_breakpoint_scan_sees_a_stray_value() {
    let css =
        "a{}\n@media (max-width:900px),(max-height: 600px){b{}}\n@media (max-width:640px){c{}}";
    assert_eq!(stray_breakpoints(css), [(3, "max-width:640px".to_string())]);
}

/// R7: every `@media` of every stylesheet uses a width or height from [`BREAKPOINTS`], and
/// base.css's comment lists the whole table (a media query cannot read a token).
#[test]
fn every_media_query_uses_a_listed_breakpoint() {
    let files = scanned("", "css");
    let mut wrong = Vec::new();
    for (name, css) in &files {
        for (line, feature) in stray_breakpoints(css) {
            wrong.push(format!("{name}:{line}: {feature}"));
        }
    }
    let base = source("base.css");
    let comment = &base[..base.find(":root").expect("base.css has :root")];
    let px: BTreeSet<&str> = BREAKPOINTS
        .iter()
        .map(|p| p.split_once(':').expect("feature:px").1)
        .collect();
    for value in px {
        if !comment.contains(value) {
            wrong.push(format!(
                "base.css's breakpoint comment does not list {value}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------- R8: tokens

/// The page-level layers: `--z-*` in base.css, each used by name.
const LAYERS: [(&str, u32); 7] = [
    ("--z-sticky", 5),
    ("--z-bar", 10),
    ("--z-pop", 20),
    ("--z-modal", 30),
    ("--z-menu", 35),
    ("--z-overlay", 40),
    ("--z-voice", 45),
];

/// R8: base.css's `:root` holds the control heights, the page layers and the colour/background
/// transitions; the dark theme's `--on-accent` is its `--bg`.
#[test]
fn base_css_declares_the_shared_tokens() {
    let base = source("base.css");
    let root: String = rules(&base)
        .into_iter()
        .filter(|(s, _)| s == ":root")
        .map(|(_, body)| body)
        .collect();
    let mut wrong = Vec::new();
    let mut declared: Vec<String> = vec!["--control-h:36px".into(), "--control-h-lg:38px".into()];
    declared.extend(LAYERS.iter().map(|(name, z)| format!("{name}:{z}")));
    declared.extend(["--t-color:".into(), "--t-bg:".into()]);
    for token in &declared {
        if !root.contains(token.as_str()) {
            wrong.push(format!("base.css :root has no {token}"));
        }
    }
    let dark = &base[base
        .find("prefers-color-scheme:dark")
        .expect("a dark theme")..];
    let dark = &dark[..dark.find('}').expect("closed")];
    if !dark.contains("--on-accent:var(--bg)") {
        wrong.push("the dark theme's --on-accent is not var(--bg)".into());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// R8: outside base.css no stylesheet writes a page-level `z-index` (5 and up: a `--z-*`), the
/// colour or background transition by hand (`var(--t-color)`, `var(--t-bg)`), or a control's
/// height (`--control-h`, `--control-h-lg`) in the files that had one; org.css no longer sets
/// its own `--control-h` nor a fallback for it.
#[test]
fn stylesheets_use_the_shared_tokens() {
    let files = others(scanned("", "css"), &["base.css"]);
    let mut wrong = Vec::new();
    for (name, css) in &files {
        for (n, line) in css.lines().enumerate() {
            let at = |what: &str| format!("{name}:{}: {what}", n + 1);
            for (i, _) in line.match_indices("z-index:") {
                let value: String = line[i + 8..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '-')
                    .collect();
                if value.parse::<i32>().is_ok_and(|z| z >= 5) {
                    wrong.push(at(&format!("z-index:{value}")));
                }
            }
            for spelled in [
                "color var(--fast) var(--ease-out)",
                "background var(--fast) var(--ease-out)",
            ] {
                if [":", ","]
                    .iter()
                    .any(|sep| line.contains(&format!("{sep}{spelled}")))
                    && line.contains("transition")
                {
                    wrong.push(at(spelled));
                }
            }
        }
    }
    let sized = [
        "org.css",
        "ui/modal.css",
        "ui/hour_grid.css",
        "ui/filter_bar.css",
        "ui/day_nav.css",
    ];
    for (name, css) in files.iter().filter(|(n, _)| sized.contains(&n.as_str())) {
        for (n, line) in css.lines().enumerate() {
            for literal in [
                "height:36px",
                "min-height:38px",
                "--control-h:",
                "var(--control-h,",
            ] {
                if line.contains(literal) {
                    wrong.push(format!("{name}:{}: {literal}", n + 1));
                }
            }
        }
    }
    assert_eq!(
        files
            .iter()
            .filter(|(n, _)| sized.contains(&n.as_str()))
            .count(),
        sized.len(),
        "every sized stylesheet is scanned"
    );
    wrong.dedup();
    assert!(
        wrong.is_empty(),
        "literal tokens outside base.css:\n{}",
        wrong.join("\n")
    );
}

// ---------------------------------------------------------------- R9: asset paths

/// Every `"/name.ext"` literal of a served asset in `text`.
fn asset_paths(text: &str) -> Vec<String> {
    text.match_indices("\"/")
        .filter_map(|(at, _)| {
            let rest = &text[at + 2..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
                .collect();
            let closed = rest[name.len()..].starts_with('"');
            [".css", ".js", ".ico"]
                .iter()
                .any(|ext| name.ends_with(ext))
                .then_some(())
                .filter(|()| closed)
                .map(|()| format!("/{name}"))
        })
        .collect()
}

/// R9: each served asset's path is written once, as a constant in `assets.rs`; the `serve` tables
/// and the views' `<link>`/`<script>` use the constant.
#[test]
fn every_asset_path_is_one_constant_in_assets_rs() {
    let files = scanned("", "rs");
    let mut seen: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (name, text) in &files {
        for (n, line) in text.lines().enumerate() {
            for path in asset_paths(line) {
                seen.entry(path)
                    .or_default()
                    .push(format!("{name}:{}", n + 1));
            }
        }
    }
    for path in [
        "/style.css",
        "/live.js",
        "/board.js",
        "/org.js",
        "/favicon.ico",
    ] {
        assert!(
            seen.contains_key(path),
            "{path} is found by the scan: {seen:?}"
        );
    }
    let wrong: Vec<String> = seen
        .iter()
        .filter(|(_, at)| at.len() != 1 || !at[0].starts_with("assets.rs:"))
        .map(|(path, at)| format!("{path}: {}", at.join(", ")))
        .collect();
    assert!(
        wrong.is_empty(),
        "asset paths not written once, in assets.rs:\n{}",
        wrong.join("\n")
    );
}

/// R1: `side=off` folds a board's column; no `side`, or any other value, leaves it open.
#[test]
fn only_side_off_is_folded() {
    use crate::url::{FOLDED, SIDE, is_folded};
    assert_eq!((SIDE, FOLDED), ("side", "off"));
    assert!(is_folded(Some(FOLDED)));
    assert!(!is_folded(None));
    assert!(!is_folded(Some("on")));
    assert!(!is_folded(Some("")));
}
