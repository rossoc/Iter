//! Task 445: the web takes its key store from `cx::keys()` (the real keychain in `iter serve`, an
//! in-memory fake in tests), so no web test ever runs `security` against the user's keychain.

use super::testutil::{get, isolated_with, org};
use iter_core::secret::{KeyStore, Secret};

/// R1/R2: the key hint of /org/<id>/edit reads the store `cx::keys()` gives, which a test build
/// fills in memory: "not set" until the test sets a key there, then "set". The child runs with
/// an empty `ITER_PLATFORM_KEY`, so only the store answers.
#[test]
fn the_org_key_hint_reads_the_test_key_store() {
    let name = "the_org_key_hint_reads_the_test_key_store";
    if isolated_with(
        module_path!(),
        name,
        None,
        &[(iter_core::secret::ENV_KEY, "")],
    ) {
        return;
    }
    // the store is one per process, shared by its threads: a name no other test uses
    let org_name = "Keys Hint Org 445";
    let id = org(org_name);
    let path = format!("/org/{id}/edit");

    let before = get(&path);
    assert!(
        before.body.contains("API key: not set."),
        "no key in the fake store: {}",
        before.body
    );

    crate::cx::keys()
        .set(org_name, &Secret::new("k-445").expect("a key"))
        .expect("the fake store keeps it");
    let after = get(&path);
    assert!(
        after.body.contains("API key: set."),
        "the key set in cx::keys() shows: {}",
        after.body
    );
    assert!(
        !after.body.contains("k-445"),
        "the key itself is never shown"
    );
}

/// R2: no web source names the real keychain except the one accessor in `cx.rs`: the org pages
/// and the org form take the store from `cx::keys()`, and the rename goes through
/// `secret::rename_key` with that store, never `secret::rename_for` (which hardcodes the keychain).
#[test]
fn only_cx_names_the_real_keychain() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let this = std::path::Path::new(file!())
        .file_name()
        .expect("a file name")
        .to_owned();
    let mut offenders = Vec::new();
    let mut dirs = vec![src.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("reads the source folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let file = path.file_name().expect("a file name");
            if path.extension().is_none_or(|e| e != "rs") || file == "cx.rs" || file == this {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("reads a source file");
            for word in ["Keychain", "rename_for"] {
                if text.contains(word) {
                    offenders.push(format!(
                        "{} names {word}",
                        path.strip_prefix(&src).unwrap_or(&path).display()
                    ));
                }
            }
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "only cx.rs may name the real keychain:\n{}",
        offenders.join("\n")
    );
}
