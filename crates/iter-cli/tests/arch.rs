//! The architecture of the crates: the manifests, the names each crate may use, and, in
//! [`layers`], the ranks of the core modules and the placement
//! rules of the isolation steps. It reads the manifests and `crates/*/src/**/*.rs` as text
//! and runs no iter code, so it touches no tmux, config or database.

#[path = "arch/layers.rs"]
mod layers;

use std::fs;
use std::path::{Path, PathBuf};

/// The workspace root, two levels above `iter-cli`.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn crate_dir(name: &str) -> PathBuf {
    root().join("crates").join(name)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{} cannot be read: {e}", path.display()))
}

fn manifest(name: &str) -> String {
    read(&crate_dir(name).join("Cargo.toml"))
}

/// The lines of `[header]` (the table named exactly), without comments and blanks.
fn table(toml: &str, header: &str) -> Vec<String> {
    let mut inside = false;
    let mut lines = Vec::new();
    for line in toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == format!("[{header}]");
            continue;
        }
        let line = line.split('#').next().unwrap_or("").trim();
        if inside && !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    lines
}

/// The key of a `key = value` or `key.workspace = true` line.
fn key(line: &str) -> &str {
    line.split(['=', '.']).next().unwrap_or("").trim()
}

fn dependency<'a>(deps: &'a [String], name: &str) -> Option<&'a String> {
    deps.iter().find(|l| key(l) == name)
}

fn sources(crate_name: &str) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push((path.clone(), read(&path)));
            }
        }
    }
    let mut out = Vec::new();
    walk(&crate_dir(crate_name).join("src"), &mut out);
    assert!(
        !out.is_empty(),
        "crates/{crate_name}/src holds no Rust file: the crate is not split out yet"
    );
    out
}

/// Production code and tests alike: a name that must not appear anywhere in the crate. A crate
/// is named by a path (`iter_web::serve`): the bare word also starts `@iter_client_session_`.
fn files_naming<'a>(files: &'a [(PathBuf, String)], word: &str) -> Vec<&'a Path> {
    let path = format!("{word}::");
    files
        .iter()
        .filter(|(_, text)| text.contains(&path))
        .map(|(p, _)| p.as_path())
        .collect()
}

#[test]
fn the_workspace_is_the_four_crates_and_the_macros() {
    for name in [
        "iter-macros",
        "iter-core",
        "iter-cli",
        "iter-web",
        "iter-voice",
        "iter-mcp",
    ] {
        assert!(
            crate_dir(name).join("Cargo.toml").is_file(),
            "crates/{name}/Cargo.toml is missing"
        );
    }
    let root = read(&root().join("Cargo.toml"));
    let workspace = table(&root, "workspace");
    assert!(
        workspace.iter().any(|l| l == r#"members = ["crates/*"]"#),
        "members: {workspace:?}"
    );
    assert!(
        workspace
            .iter()
            .any(|l| l == r#"default-members = ["crates/iter-cli"]"#),
        "default-members: {workspace:?}"
    );
    assert!(
        workspace
            .iter()
            .any(|l| l.starts_with("resolver") && l.contains('3')),
        "resolver 3: {workspace:?}"
    );
    assert!(
        table(&root, "profile.release")
            .iter()
            .any(|l| l.starts_with("incremental")),
        "profiles live at the root"
    );
    assert!(
        !root.lines().any(|l| l.trim() == "[package]"),
        "the root is a virtual workspace"
    );
}

#[test]
fn the_core_depends_on_neither_interface_and_has_no_web_feature() {
    let toml = manifest("iter-core");
    let deps = table(&toml, "dependencies");
    for banned in [
        "iter-web",
        "iter-cli",
        "topcoat",
        "tokio",
        "pulldown-cmark",
        "clap_complete",
    ] {
        assert!(
            dependency(&deps, banned).is_none(),
            "iter-core depends on {banned}"
        );
    }
    let clap = dependency(&deps, "clap")
        .expect("iter-core keeps clap, optional, for the ValueEnum derives");
    assert!(
        clap.contains("optional") || clap.contains("workspace"),
        "{clap}"
    );
    let features = table(&toml, "features");
    assert!(
        features
            .iter()
            .any(|l| l.starts_with("clap") && l.contains("dep:clap")),
        "feature clap: {features:?}"
    );
    assert!(
        features.iter().any(|l| key(l) == "test-support"),
        "feature test-support: {features:?}"
    );
    assert!(
        !features.iter().any(|l| key(l) == "web"),
        "iter-core has no web feature: {features:?}"
    );
    for owned in ["rusqlite", "oxigraph", "ureq"] {
        assert!(dependency(&deps, owned).is_some(), "iter-core owns {owned}");
    }
}

#[test]
fn the_web_crate_does_not_know_the_cli_or_the_storage_crates() {
    let toml = manifest("iter-web");
    let deps = table(&toml, "dependencies");
    for banned in [
        "iter-cli",
        "rusqlite",
        "oxigraph",
        "ureq",
        "clap",
        "clap_complete",
    ] {
        assert!(
            dependency(&deps, banned).is_none(),
            "iter-web depends on {banned}"
        );
    }
    for needed in ["iter-core", "topcoat", "tokio", "pulldown-cmark"] {
        assert!(
            dependency(&deps, needed).is_some(),
            "iter-web needs {needed}"
        );
    }
}

#[test]
fn the_cli_is_the_iter_binary_and_reaches_the_server_only_through_its_feature() {
    let toml = manifest("iter-cli");
    let deps = table(&toml, "dependencies");
    for banned in [
        "rusqlite",
        "oxigraph",
        "ureq",
        "topcoat",
        "tokio",
        "pulldown-cmark",
    ] {
        assert!(
            dependency(&deps, banned).is_none(),
            "iter-cli depends on {banned}"
        );
    }
    let web = dependency(&deps, "iter-web").expect("iter-cli names iter-web");
    assert!(
        web.contains("optional = true"),
        "iter-web is optional: {web}"
    );
    assert!(
        dependency(&deps, "iter-core").is_some_and(|l| l.contains("clap")),
        "iter-core with feature clap"
    );
    let features = table(&toml, "features");
    assert!(
        features
            .iter()
            .any(|l| l.starts_with("default") && l.contains("web")),
        "default has web: {features:?}"
    );
    assert!(
        features
            .iter()
            .any(|l| l.starts_with("web") && l.contains("dep:iter-web")),
        "{features:?}"
    );
    let bin = table_array(&toml, "bin");
    assert!(
        bin.iter().any(|l| l.replace(' ', "") == r#"name="iter""#),
        "the binary is `iter`: {bin:?}"
    );
}

/// V8 of task 344: `iter-voice` is an interface like the web: it reaches iter through the core
/// only (no CLI, no web, no storage crate, no clap), and the CLI starts it only through the
/// feature `voice`, which is off by default (whisper.cpp is a C++ build the tests should not pay).
#[test]
fn the_voice_crate_is_an_interface_over_the_core_behind_the_voice_feature() {
    let toml = manifest("iter-voice");
    let deps = table(&toml, "dependencies");
    assert!(
        dependency(&deps, "iter-core").is_some(),
        "iter-voice needs iter-core"
    );
    for banned in [
        "iter-cli",
        "iter-web",
        "rusqlite",
        "oxigraph",
        "ureq",
        "clap",
        "clap_complete",
        "topcoat",
        "tokio",
    ] {
        assert!(
            dependency(&deps, banned).is_none(),
            "iter-voice depends on {banned}"
        );
    }
    let cli = manifest("iter-cli");
    let voice = dependency(&table(&cli, "dependencies"), "iter-voice")
        .cloned()
        .expect("iter-cli names iter-voice");
    assert!(
        voice.contains("optional = true"),
        "iter-voice is optional: {voice}"
    );
    let features = table(&cli, "features");
    assert!(
        features
            .iter()
            .any(|l| key(l) == "voice" && l.contains("dep:iter-voice")),
        "feature voice: {features:?}"
    );
    let default = features
        .iter()
        .find(|l| key(l) == "default")
        .expect("a default feature list");
    // task 351 (R17): voice is on by default; it used to be off
    assert!(
        default.contains("voice"),
        "voice is on by default: {default}"
    );
    let root = read(&root().join("Cargo.toml"));
    assert!(
        table(&root, "workspace.dependencies")
            .iter()
            .any(|l| key(l) == "iter-voice"),
        "the workspace names iter-voice beside iter-web"
    );
}

/// V8 of task 344: `listen` is wired like `serve`: only `main.rs` names `iter_voice`, under the
/// feature; no other crate names it, and it names no sibling interface.
#[test]
fn only_main_names_the_voice_crate_under_its_feature() {
    let cli = sources("iter-cli");
    let named: Vec<_> = files_naming(&cli, "iter_voice");
    assert_eq!(
        named
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect::<Vec<_>>(),
        ["main.rs"],
        "iter_voice is named only in cli/main.rs: {named:?}"
    );
    let main = read(&crate_dir("iter-cli").join("src/main.rs"));
    assert!(
        main.contains(r#"cfg(feature = "voice")"#),
        "main.rs starts listen under the feature"
    );
    let voice = sources("iter-voice");
    for (word, files) in [
        ("iter_voice", &sources("iter-core")),
        ("iter_voice", &sources("iter-web")),
        ("iter_cli", &voice),
        ("iter_web", &voice),
    ] {
        let found = files_naming(files, word);
        assert!(found.is_empty(), "{word} named in {found:?}");
    }
}

/// The lines of the first `[[header]]` array table.
fn table_array(toml: &str, header: &str) -> Vec<String> {
    let mut inside = false;
    let mut lines = Vec::new();
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == format!("[[{header}]]");
        } else if inside && !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    lines
}

#[test]
fn the_core_source_has_no_web_gate_and_clap_only_in_its_derives() {
    let files = sources("iter-core");
    let gated: Vec<_> = files_naming(&files, r#"feature = "web""#);
    assert!(
        gated.is_empty(),
        r#"`feature = "web"` in the core: {gated:?}"#
    );
    let mut clap_lines = Vec::new();
    for (path, text) in &files {
        for line in text.lines().filter(|l| l.contains("clap")) {
            clap_lines.push((path.display().to_string(), line.trim().to_string()));
        }
    }
    let stray: Vec<_> = clap_lines
        .iter()
        .filter(|(_, l)| !l.contains(r#"cfg_attr(feature = "clap""#))
        .collect();
    assert!(stray.is_empty(), "clap outside a cfg_attr line: {stray:?}");
    assert_eq!(
        clap_lines.len(),
        4,
        "ValueEnum on Format, Depth, Harness and State: {clap_lines:?}"
    );
}

#[test]
fn only_main_names_the_server_crate_and_nothing_names_a_sibling_interface() {
    let cli = sources("iter-cli");
    let named: Vec<_> = files_naming(&cli, "iter_web");
    assert_eq!(
        named
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect::<Vec<_>>(),
        ["main.rs"],
        "iter_web is named only in cli/main.rs: {named:?}"
    );
    let core = sources("iter-core");
    for (word, files) in [
        ("iter_web", &core),
        ("iter_cli", &core),
        ("iter_cli", &sources("iter-web")),
    ] {
        let found = files_naming(files, word);
        assert!(found.is_empty(), "{word} named in {found:?}");
    }
}

#[test]
fn the_views_carry_the_recursion_limit_and_the_binary_does_not() {
    let web = read(&crate_dir("iter-web").join("src/lib.rs"));
    assert!(
        web.contains("recursion_limit"),
        "the topcoat views need the limit in iter-web"
    );
    let main = read(&crate_dir("iter-cli").join("src/main.rs"));
    assert!(
        !main.contains("recursion_limit"),
        "main.rs no longer holds the views"
    );
}

#[test]
fn the_web_crate_exports_serve_and_nothing_else() {
    let lib = read(&crate_dir("iter-web").join("src/lib.rs"));
    let public: Vec<_> = lib
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("pub "))
        .collect();
    assert_eq!(public.len(), 1, "one public item: {public:?}");
    assert!(public[0].starts_with("pub fn serve("), "{public:?}");
}

/// Task 346: `iter-mcp` is an interface like the web and the voice: it reaches iter through the
/// core only, and a protocol library is not needed (the JSON-RPC is written by hand), so its
/// dependencies are exactly the core, serde and serde_json.
#[test]
fn the_mcp_crate_is_an_interface_over_the_core_with_three_dependencies() {
    let toml = manifest("iter-mcp");
    let deps = table(&toml, "dependencies");
    let mut keys: Vec<&str> = deps.iter().map(|l| key(l)).collect();
    keys.sort();
    assert_eq!(
        keys,
        ["iter-core", "serde", "serde_json"],
        "iter-mcp depends on the core, serde and serde_json only: {deps:?}"
    );
    for banned in [
        "iter-cli",
        "iter-web",
        "iter-voice",
        "rusqlite",
        "oxigraph",
        "ureq",
        "clap",
        "clap_complete",
        "topcoat",
        "tokio",
    ] {
        assert!(
            dependency(&deps, banned).is_none(),
            "iter-mcp depends on {banned}"
        );
    }
    let root = read(&root().join("Cargo.toml"));
    assert!(
        table(&root, "workspace.dependencies")
            .iter()
            .any(|l| key(l) == "iter-mcp"),
        "the workspace names iter-mcp beside iter-web and iter-voice"
    );
}

/// Task 346: the CLI starts the server only through the feature `mcp`, which is on by default
/// (an agent finds `iter mcp` in every normal build); `--no-default-features` still builds.
#[test]
fn the_cli_reaches_the_mcp_server_only_through_its_default_feature() {
    let cli = manifest("iter-cli");
    let mcp = dependency(&table(&cli, "dependencies"), "iter-mcp")
        .cloned()
        .expect("iter-cli names iter-mcp");
    assert!(
        mcp.contains("optional = true"),
        "iter-mcp is optional: {mcp}"
    );
    let features = table(&cli, "features");
    assert!(
        features
            .iter()
            .any(|l| key(l) == "mcp" && l.contains("dep:iter-mcp")),
        "feature mcp: {features:?}"
    );
    let default = features
        .iter()
        .find(|l| key(l) == "default")
        .expect("a default feature list");
    assert!(default.contains("mcp"), "mcp is on by default: {default}");
    assert!(default.contains("web"), "and web still is: {default}");
}

/// Task 346: `mcp` is wired like `serve` and `listen`: only `main.rs` names `iter_mcp`, under the
/// feature; no other crate names it, and it names no sibling interface.
#[test]
fn only_main_names_the_mcp_crate_under_its_feature() {
    let cli = sources("iter-cli");
    let named: Vec<_> = files_naming(&cli, "iter_mcp");
    assert_eq!(
        named
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect::<Vec<_>>(),
        ["main.rs"],
        "iter_mcp is named only in cli/main.rs: {named:?}"
    );
    let main = read(&crate_dir("iter-cli").join("src/main.rs"));
    assert!(
        main.contains(r#"cfg(feature = "mcp")"#),
        "main.rs starts mcp under the feature"
    );
    let mcp = sources("iter-mcp");
    for (word, files) in [
        ("iter_mcp", &sources("iter-core")),
        ("iter_mcp", &sources("iter-web")),
        ("iter_mcp", &sources("iter-voice")),
        ("iter_cli", &mcp),
        ("iter_web", &mcp),
        ("iter_voice", &mcp),
    ] {
        let found = files_naming(files, word);
        assert!(found.is_empty(), "{word} named in {found:?}");
    }
}

/// Task 346: a server is the only thing that reads or writes the protocol, so the library holds
/// the `serve` entry and `Ctx`, and the tool table is not public API.
#[test]
fn the_mcp_crate_exports_serve_and_its_context() {
    let lib = read(&crate_dir("iter-mcp").join("src/lib.rs"));
    let public: Vec<&str> = lib
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("pub "))
        .collect();
    assert!(
        public.iter().any(|l| {
            l.starts_with("pub fn serve") || (l.starts_with("pub use") && l.contains("serve"))
        }),
        "pub fn serve: {public:?}"
    );
    assert!(
        public.iter().any(|l| {
            l.starts_with("pub struct Ctx") || (l.starts_with("pub use") && l.contains("Ctx"))
        }),
        "pub struct Ctx: {public:?}"
    );
    assert!(
        !public.iter().any(|l| l.starts_with("pub mod")),
        "the modules (rpc, tools, observe) are private: {public:?}"
    );
}

/// Every design page `design/NN-*.md` has its row in the index table of `design/README.md`,
/// so a new page cannot be written and left out of the table (task 344 forgot 06, task 349);
/// the row's NN, en dash, cells, order and alignment are right too (task 405).
#[test]
fn every_design_page_is_linked_from_the_design_index() {
    let dir = root().join("design");
    let index = read(&dir.join("README.md"));
    let mut pages: Vec<String> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{} cannot be listed: {e}", dir.display()))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| {
            let b = name.as_bytes();
            name.ends_with(".md")
                && b.len() > 3
                && b[0].is_ascii_digit()
                && b[1].is_ascii_digit()
                && b[2] == b'-'
        })
        .collect();
    pages.sort();
    assert!(
        pages.iter().any(|p| p.starts_with("01-")),
        "the design pages were not found: {pages:?}"
    );
    let problems = design_index_problems(&index, &pages);
    assert!(
        problems.is_empty(),
        "design/README.md, the index table:\n{}",
        problems.join("\n")
    );
}

/// The voice design page says what is built: its header said "Nothing is built" after task
/// 344 shipped `iter listen`, and its built section kept facts later tasks changed (`voice`
/// became a default feature, transcripts hold both sides since task 347) (task 404).
#[test]
fn the_voice_design_page_says_iter_listen_is_built() {
    let page = read(&root().join("design/06-voice-orchestrator.md"));
    let header = page
        .split("\n## 1.")
        .next()
        .expect("design/06 has a text before its section 1");
    assert!(
        !header.contains("Nothing is built"),
        "design/06's header still says nothing is built"
    );
    assert!(
        header.contains("iter listen"),
        "design/06's header does not name iter listen as built"
    );
    assert!(
        header.contains("What was built"),
        "design/06's header does not point to the section \"What was built\""
    );
    assert!(
        !header.contains("a way to answer an awaiting session"),
        "design/06's header names answering an awaiting session as missing; iter session say does it"
    );
    for stale in [
        "off by default",
        "with only the user's words",
        "only for a question",
        "never into its shell",
    ] {
        assert!(
            !page.contains(stale),
            "design/06 still says {stale:?}, which the code no longer does"
        );
    }
}

/// The problems with the design index table in `index` for the sorted design `pages`
/// (`NN-name.md`), one line each naming the page or line and what is wrong; empty when the
/// table has one aligned row `[NN – Title](NN-name.md) | what it covers` per page, in order.
///
/// The table is the first block of lines starting with `|`: a header, a separator, then the
/// rows. A link anywhere else does not count. Widths and pipe columns are counted in chars,
/// so the en dash is one column (task 405).
fn design_index_problems(index: &str, pages: &[String]) -> Vec<String> {
    let lines: Vec<(usize, &str)> = index
        .lines()
        .enumerate()
        .skip_while(|(_, l)| !l.starts_with('|'))
        .take_while(|(_, l)| l.starts_with('|'))
        .map(|(i, l)| (i + 1, l))
        .collect();
    let mut problems = Vec::new();
    let pipes = |line: &str| -> Vec<usize> {
        line.chars()
            .enumerate()
            .filter(|(_, c)| *c == '|')
            .map(|(i, _)| i)
            .collect()
    };
    let cells = |line: &str| -> Vec<String> {
        let inner = line
            .trim_end()
            .trim_start_matches('|')
            .trim_end_matches('|');
        inner.split('|').map(|c| c.trim().to_string()).collect()
    };
    if let Some(&(_, header)) = lines.first() {
        let (width, columns) = (header.chars().count(), pipes(header));
        for &(n, line) in &lines[1..] {
            if line.chars().count() != width || pipes(line) != columns {
                problems.push(format!(
                    "line {n}: not aligned with the table header (width {}, pipes at {:?}; \
                     the header has width {width}, pipes at {columns:?})",
                    line.chars().count(),
                    pipes(line)
                ));
            }
        }
    }
    if let Some(&(n, separator)) = lines.get(1) {
        let inner = separator.trim_end_matches('|').trim_start_matches('|');
        let good = inner.split('|').all(|cell| {
            let dashes = cell.strip_prefix(' ').and_then(|c| c.strip_suffix(' '));
            dashes.is_some_and(|d| !d.is_empty() && d.chars().all(|c| c == '-'))
        });
        if !good {
            problems.push(format!(
                "line {n}: the separator is not `| --- |` cells (only dashes, one space \
                 each side): {separator:?}"
            ));
        }
    }
    let mut listed: Vec<String> = Vec::new();
    for &(n, line) in lines.iter().skip(2) {
        let row = cells(line);
        let [link, what] = row.as_slice() else {
            problems.push(format!(
                "line {n}: a row has {} cells, not 2: {line:?}",
                row.len()
            ));
            continue;
        };
        let parsed = link
            .strip_prefix('[')
            .and_then(|l| l.strip_suffix(')'))
            .and_then(|l| l.split_once("]("));
        let Some((text, file)) = parsed else {
            problems.push(format!(
                "line {n}: the first cell is not a link `[NN – Title](NN-name.md)`: {link:?}"
            ));
            continue;
        };
        if !pages.iter().any(|p| p == file) {
            problems.push(format!(
                "{file}: a row in the design index (line {n}) for no such page"
            ));
        }
        if listed.iter().any(|l| l == file) {
            problems.push(format!(
                "{file}: duplicate row in the design index (line {n})"
            ));
        } else {
            listed.push(file.to_string());
        }
        let (nn, rest) = text.split_at(text.char_indices().nth(2).map_or(text.len(), |(i, _)| i));
        if file.get(..2) != Some(nn) {
            problems.push(format!(
                "{file}: the link text says NN {nn:?} (line {n}), the file is {:?}",
                file.get(..2).unwrap_or(file)
            ));
        }
        match rest.strip_prefix(" –") {
            None => problems.push(format!(
                "{file}: no en dash ` – ` after the NN in the link text {text:?} (line {n})"
            )),
            Some(title) if title.trim().is_empty() => {
                problems.push(format!("{file}: empty title in the link text (line {n})"))
            }
            Some(_) => {}
        }
        if what.is_empty() {
            problems.push(format!(
                "{file}: empty description, what it covers (line {n})"
            ));
        }
    }
    let known: Vec<&String> = listed.iter().filter(|l| pages.contains(l)).collect();
    if known.windows(2).any(|w| w[0] > w[1]) {
        problems.push(format!(
            "the design index rows are out of order (they must follow NN): {known:?}"
        ));
    }
    for page in pages {
        if !listed.contains(page) {
            problems.push(format!("{page}: no row in the design index table"));
        }
    }
    problems
}

/// A small design index that is right: three pages, one aligned row each, in order, with a
/// paragraph before and after the table.
const DESIGN_INDEX: &str = "# Design

Intro text.

| Page                      | What it covers |
| ------------------------- | -------------- |
| [01 – Alpha](01-alpha.md) | First page     |
| [02 – Beta](02-beta.md)   | Second page    |
| [03 – Gamma](03-gamma.md) | Third page     |

## More

Closing text.
";

/// Each broken design index yields a problem naming what is wrong: a link in prose is not a
/// row, a row for no page, a wrong NN, no en dash, an empty cell, rows out of order or
/// duplicated, a shifted pipe, a separator with something other than dashes (task 405).
#[test]
fn design_index_problems_finds_each_broken_row() {
    let pages: Vec<String> = ["01-alpha.md", "02-beta.md", "03-gamma.md"]
        .iter()
        .map(|p| p.to_string())
        .collect();
    let row1 = "| [01 – Alpha](01-alpha.md) | First page     |\n";
    let row2 = "| [02 – Beta](02-beta.md)   | Second page    |\n";
    let row3 = "| [03 – Gamma](03-gamma.md) | Third page     |\n";
    let rows12 = format!("{row1}{row2}");
    let rows21 = format!("{row2}{row1}");
    let rows22 = format!("{row2}{row2}");
    let rows3_4 = format!("{row3}| [04 – Delta](04-delta.md) | Fourth page    |\n");
    // (case, each (from, to) replaced once in DESIGN_INDEX, the words one problem must hold)
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);
    let cases: &[Case] = &[
        (
            "link only in prose above the table",
            &[(row2, ""), ("Intro text.", "See [02 – Beta](02-beta.md).")],
            &["02-beta.md", "no row"],
        ),
        (
            "link only in prose below the table",
            &[
                (row2, ""),
                ("Closing text.", "See [02 – Beta](02-beta.md)."),
            ],
            &["02-beta.md", "no row"],
        ),
        (
            "row for a page that does not exist",
            &[(row3, &rows3_4)],
            &["04-delta.md", "no such page"],
        ),
        (
            "NN in the link text is not the file's",
            &[("[02 – Beta](02-beta.md)", "[07 – Beta](02-beta.md)")],
            &["02-beta.md", "07"],
        ),
        (
            "hyphen instead of en dash",
            &[("[02 – Beta](02-beta.md)", "[02 - Beta](02-beta.md)")],
            &["02-beta.md", "en dash"],
        ),
        (
            "empty title",
            &[("[02 – Beta](02-beta.md)   |", "[02 – ](02-beta.md)       |")],
            &["02-beta.md", "title"],
        ),
        (
            "empty description",
            &[("| Second page    |", "|                |")],
            &["02-beta.md", "description"],
        ),
        ("rows swapped", &[(&rows12, &rows21)], &["order"]),
        (
            "row duplicated",
            &[(row2, &rows22)],
            &["02-beta.md", "duplicate"],
        ),
        (
            "row one character short",
            &[(row2, "| [02 – Beta](02-beta.md)  | Second page    |\n")],
            &["align"],
        ),
        (
            "pipe shifted, same width",
            &[(row2, "| [02 – Beta](02-beta.md)    | Second page   |\n")],
            &["align"],
        ),
        (
            "separator with a non-dash",
            &[("| -------------- |", "| -------=------ |")],
            &["separator"],
        ),
    ];
    assert_eq!(
        design_index_problems(DESIGN_INDEX, &pages),
        Vec::<String>::new(),
        "the right index has no problems"
    );
    let mut unseen = Vec::new();
    for (case, edits, words) in cases {
        let mut broken = DESIGN_INDEX.to_string();
        for (from, to) in *edits {
            assert!(broken.contains(from), "{case}: the fixture has no {from:?}");
            broken = broken.replacen(from, to, 1);
        }
        let problems = design_index_problems(&broken, &pages);
        if !problems.iter().any(|p| words.iter().all(|w| p.contains(w))) {
            unseen.push(format!(
                "{case}: no problem holds {words:?}; got {problems:?}"
            ));
        }
    }
    assert!(unseen.is_empty(), "{}", unseen.join("\n"));
}
