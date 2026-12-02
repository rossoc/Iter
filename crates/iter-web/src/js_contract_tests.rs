//! Task 181, round 2 (R12): the `data-` attributes the scripts read are written by the Rust
//! views. A script that looks for `[data-x]` the markup no longer has finds nothing and fails
//! quietly; this test names it instead.
//!
//! Read from the sources: every `.js` file under `src`, and the `.rs` files that are not tests.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

fn files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            files(&path, ext, out);
        } else if path.extension().is_some_and(|e| e == ext) {
            out.push(path);
        }
    }
}

fn sources(ext: &str) -> Vec<(PathBuf, String)> {
    let mut paths = Vec::new();
    files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        ext,
        &mut paths,
    );
    paths
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p).expect("a source");
            (p, text)
        })
        .collect()
}

/// `dataset.fooBar` is `data-foo-bar`.
fn kebab(camel: &str) -> String {
    let mut out = String::from("data-");
    for c in camel.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// The word starting at `text[at..]` made of `is_name` characters.
fn word(text: &str, at: usize, is_name: fn(char) -> bool) -> &str {
    let rest = &text[at..];
    &rest[..rest.find(|c| !is_name(c)).unwrap_or(rest.len())]
}

/// What one script reads and writes: (`data-` names read, names it sets itself).
fn reads_and_writes(js: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut reads, mut writes) = (BTreeSet::new(), BTreeSet::new());
    for (at, m) in js.match_indices("dataset.") {
        let name = word(js, at + m.len(), |c| c.is_ascii_alphanumeric());
        if name.is_empty() {
            continue;
        }
        let after = js[at + m.len() + name.len()..].trim_start();
        let assigned = after.starts_with('=') && !after.starts_with("==");
        let object =
            js[..at].trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '.' || c == '_');
        let deleted = object.trim_end().ends_with("delete");
        if assigned || deleted {
            writes.insert(kebab(name));
        } else {
            reads.insert(kebab(name));
        }
    }
    for call in [
        "getAttribute(",
        "hasAttribute(",
        "closest(",
        "querySelector(",
        "querySelectorAll(",
        "matches(",
    ] {
        for (at, m) in js.match_indices(call) {
            let arg = &js[at + m.len()..];
            let arg = &arg[..arg.find(')').unwrap_or(arg.len())];
            for (d, _) in arg.match_indices("data-") {
                let name = word(arg, d, is_name_char);
                // a prefix (`[data-voice-`) is a family, not a name
                if !name.ends_with('-') {
                    reads.insert(name.to_string());
                }
            }
        }
    }
    for call in ["setAttribute(", "toggleAttribute(", "removeAttribute("] {
        for (at, m) in js.match_indices(call) {
            let arg = js[at + m.len()..].trim_start_matches(['"', '\'']);
            if arg.starts_with("data-") {
                writes.insert(word(arg, 0, is_name_char).to_string());
            }
        }
    }
    (reads, writes)
}

/// Every `data-` name a script reads is in a Rust view (or set by a script itself, as its own
/// state). Fails with the names no view writes, and the script that reads each.
#[test]
fn every_data_attribute_a_script_reads_is_in_a_view() {
    let views: String = sources("rs")
        .into_iter()
        .filter(|(p, _)| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            !name.ends_with("_tests.rs") && name != "tests.rs" && name != "testutil.rs"
        })
        .map(|(_, text)| text)
        .collect();
    let scripts = sources("js");
    assert!(
        scripts.len() >= 10,
        "the scripts are found: {}",
        scripts.len()
    );
    let written: BTreeSet<String> = scripts
        .iter()
        .flat_map(|(_, js)| reads_and_writes(js).1)
        .collect();
    let mut missing = Vec::new();
    let mut checked = 0;
    for (path, js) in &scripts {
        for name in reads_and_writes(js).0 {
            checked += 1;
            let in_a_view = views
                .match_indices(name.as_str())
                .any(|(at, _)| !views[at + name.len()..].starts_with(is_name_char));
            if !in_a_view && !written.contains(&name) {
                let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                missing.push(format!("{name} (read by {file})"));
            }
        }
    }
    assert!(checked >= 20, "the reads are found: {checked}");
    assert!(
        missing.is_empty(),
        "read by a script, written by no view:\n{}",
        missing.join("\n")
    );
}

/// The scan reads `dataset`, the attribute calls and selectors, and tells a read from a write.
#[test]
fn the_scan_tells_reads_from_writes() {
    let js = r#"
        el.dataset.taskId; el.dataset.armed = "1"; delete el.dataset.gone;
        el.getAttribute("data-place"); el.closest('[data-post]');
        document.querySelectorAll("[data-voice-"+x+"]"); el.setAttribute("data-open", "");
        if (el.dataset.mode === "x") {}
    "#;
    let (reads, writes) = reads_and_writes(js);
    let names = |s: &[&str]| s.iter().map(|n| n.to_string()).collect::<BTreeSet<_>>();
    assert_eq!(
        reads,
        names(&["data-mode", "data-place", "data-post", "data-task-id"])
    );
    assert_eq!(writes, names(&["data-armed", "data-gone", "data-open"]));
}
