//! The API key of an organization's time platform.
//!
//! It lives in the operating system's keychain (or in `ITER_PLATFORM_KEY`
//! for a single run), and nowhere else: not the database, not `iter.yaml`,
//! not a report. Everything that holds it prints as `***`, and any text that
//! may have echoed it goes through [`Secret::redact`] first.

use crate::error::{IterError, Result};
use std::io::Write;
use std::process::{Command, Stdio};

/// The environment variable that supplies a key for one run.
pub const ENV_KEY: &str = "ITER_PLATFORM_KEY";

/// An API key. Never `Display`ed or `Debug`ged in the clear.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: &str) -> Option<Self> {
        let value = value.trim();
        (!value.is_empty()).then(|| Secret(value.to_string()))
    }

    /// The key itself, for the one place that sends it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn redact(&self, text: &str) -> String {
        text.replace(&self.0, "***")
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl std::fmt::Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// Where an organization's key is kept, by the organization's name.
pub trait KeyStore {
    fn get(&self, organization: &str) -> Result<Option<Secret>>;
    fn set(&self, organization: &str, key: &Secret) -> Result<()>;
    fn delete(&self, organization: &str) -> Result<()>;
}

/// Moves the key kept under `old` to `new`, when there is one: keys are
/// kept by the organization's name, so a rename that left it behind would
/// lose the key (and leave a secret nothing can reach or clear).
pub fn rename_key(store: &dyn KeyStore, old: &str, new: &str) -> Result<()> {
    if old == new {
        return Ok(());
    }
    if let Some(key) = store.get(old)? {
        store.set(new, &key)?;
        store.delete(old)?;
    }
    Ok(())
}

/// After an organization was renamed: moves the key kept under its former name `old` to `new`
/// (a no-op when the name is unchanged).
pub fn rename_for(old: &str, new: &str) -> Result<()> {
    rename_key(&Keychain, old, new)
}

/// The key to use for `organization`: `ITER_PLATFORM_KEY` when set, else the
/// store's. A missing key is an error that says how to set one.
pub fn resolve(store: &dyn KeyStore, organization: &str, env: Option<&str>) -> Result<Secret> {
    if let Some(key) = env.and_then(Secret::new) {
        return Ok(key);
    }
    store
        .get(organization)?
        .ok_or_else(|| IterError::MissingKey(organization.to_string()))
}

/// `ITER_PLATFORM_KEY` as it was when iter started; see [`take_env_key`].
static ENV_VALUE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

/// Moves `ITER_PLATFORM_KEY` out of the environment into iter's memory, so no process iter starts
/// (`claude`, `gh`, `git`, `tmux`, the editor, a run worker) inherits the key. Called first thing in
/// `main`, while there is only one thread: that is what makes the `remove_var` sound.
pub fn take_env_key() {
    let value = std::env::var(ENV_KEY).ok();
    if value.is_some() {
        // SAFETY: called at the top of `main`, before any other thread exists.
        unsafe { std::env::remove_var(ENV_KEY) };
    }
    let _ = ENV_VALUE.set(value);
}

/// The key from the environment: the one [`take_env_key`] took, else (tests) the variable itself.
fn env_key() -> Option<&'static str> {
    ENV_VALUE
        .get_or_init(|| std::env::var(ENV_KEY).ok())
        .as_deref()
}

/// [`resolve`] with the environment key [`take_env_key`] took.
pub fn resolve_env(store: &dyn KeyStore, organization: &str) -> Result<Secret> {
    resolve(store, organization, env_key())
}

/// Whether [`resolve_env`] finds a key.
pub fn is_set(store: &dyn KeyStore, organization: &str) -> bool {
    resolve_env(store, organization).is_ok()
}

/// The macOS keychain, driven through the `security` tool. The key is handed
/// over on its standard input (`security -i`), never as an argument, so it
/// does not show in `ps`.
pub struct Keychain;

const SERVICE: &str = "iter-time-platform";

fn spawn_error(source: std::io::Error) -> IterError {
    IterError::Spawn {
        tool: "security",
        source,
    }
}

/// The `security` tool, the only way iter reaches the keychain. A test build (`cfg(test)` or the
/// feature `test-support`) panics here instead: a keychain prompt during a test run once forced a
/// reboot (task 445), so tests use `fake::MemoryKeys` and never the user's login keychain.
fn security() -> Command {
    #[cfg(any(test, feature = "test-support"))]
    panic!("a test reached the real keychain: use secret::fake::MemoryKeys instead");
    #[cfg(not(any(test, feature = "test-support")))]
    Command::new("security")
}

impl Keychain {
    fn session(&self, command: &str) -> Result<bool> {
        let mut child = security()
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(spawn_error)?;
        if let Some(mut stdin) = child.stdin.take() {
            writeln!(stdin, "{command}")?;
        }
        Ok(child.wait()?.success())
    }
}

/// A word safe to put between double quotes in a `security -i` line.
fn quotable(value: &str) -> Result<&str> {
    if value.chars().any(|c| matches!(c, '"' | '\\' | '\n' | '\r')) {
        return Err(IterError::CommandFailed(
            "the keychain cannot store a name or key containing quotes, backslashes or newlines"
                .into(),
        ));
    }
    Ok(value)
}

impl KeyStore for Keychain {
    fn get(&self, organization: &str) -> Result<Option<Secret>> {
        let out = security()
            .args([
                "find-generic-password",
                "-s",
                SERVICE,
                "-a",
                organization,
                "-w",
            ])
            .stderr(Stdio::null())
            .output()
            .map_err(spawn_error)?;
        if !out.status.success() {
            return Ok(None);
        }
        Ok(Secret::new(&String::from_utf8_lossy(&out.stdout)))
    }

    fn set(&self, organization: &str, key: &Secret) -> Result<()> {
        let line = format!(
            "add-generic-password -U -s \"{SERVICE}\" -a \"{}\" -w \"{}\"",
            quotable(organization)?,
            quotable(key.expose())?
        );
        self.session(&line)?
            .then_some(())
            .ok_or_else(|| IterError::CommandFailed("the keychain refused to store the key".into()))
    }

    fn delete(&self, organization: &str) -> Result<()> {
        // Deleting a key that is not there is fine: the end state is the same.
        self.session(&format!(
            "delete-generic-password -s \"{SERVICE}\" -a \"{}\"",
            quotable(organization)?
        ))?;
        Ok(())
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod fake {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard};

    /// Keys in memory. `Sync`, so a process-wide static can hold one (the web's test store).
    #[derive(Default)]
    pub struct MemoryKeys(Mutex<HashMap<String, Secret>>);

    impl MemoryKeys {
        fn keys(&self) -> MutexGuard<'_, HashMap<String, Secret>> {
            self.0.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    impl KeyStore for MemoryKeys {
        fn get(&self, organization: &str) -> Result<Option<Secret>> {
            Ok(self.keys().get(organization).cloned())
        }
        fn set(&self, organization: &str, key: &Secret) -> Result<()> {
            self.keys().insert(organization.into(), key.clone());
            Ok(())
        }
        fn delete(&self, organization: &str) -> Result<()> {
            self.keys().remove(organization);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::MemoryKeys;
    use super::*;

    #[test]
    fn a_renamed_organization_keeps_its_key() {
        let store = MemoryKeys::default();
        store.set("acme", &Secret::new("k").unwrap()).unwrap();
        rename_key(&store, "acme", "acme-corp").unwrap();
        assert!(store.get("acme").unwrap().is_none());
        assert_eq!(store.get("acme-corp").unwrap().unwrap().expose(), "k");
        // nothing to move is fine, and so is the same name
        rename_key(&store, "none", "other").unwrap();
        rename_key(&store, "acme-corp", "acme-corp").unwrap();
        assert!(store.get("acme-corp").unwrap().is_some());
    }

    #[test]
    fn the_environment_overrides_the_store() {
        let store = MemoryKeys::default();
        store.set("acme", &Secret::new("stored").unwrap()).unwrap();
        let key = resolve(&store, "acme", Some("from-env")).unwrap();
        assert_eq!(key.expose(), "from-env");
        assert_eq!(resolve(&store, "acme", None).unwrap().expose(), "stored");
    }

    #[test]
    fn a_missing_key_says_how_to_set_one() {
        let err = resolve(&MemoryKeys::default(), "acme", Some("  ")).unwrap_err();
        assert!(matches!(err, IterError::MissingKey(_)));
        assert!(err.to_string().contains("iter org key acme"));
    }

    #[test]
    fn deleting_removes_the_key() {
        let store = MemoryKeys::default();
        store.set("acme", &Secret::new("k").unwrap()).unwrap();
        store.delete("acme").unwrap();
        assert!(!is_set_in(&store, "acme"));
    }

    fn is_set_in(store: &MemoryKeys, org: &str) -> bool {
        store.get(org).unwrap().is_some()
    }

    #[test]
    fn a_secret_never_prints_or_survives_redaction() {
        let key = Secret::new("s3cr3t-token").unwrap();
        assert_eq!(format!("{key:?}"), "Secret(***)");
        assert_eq!(format!("{key}"), "***");
        assert_eq!(key.redact("bad token s3cr3t-token!"), "bad token ***!");
    }

    /// A test build must never run `security` against the user's login keychain: a keychain
    /// prompt during a test run once forced a reboot (task 445). Its Keychain panics instead.
    #[test]
    #[should_panic(expected = "real keychain")]
    fn a_test_build_never_reaches_the_real_keychain() {
        let _ = Keychain.get("iter-test-org-that-does-not-exist");
    }

    #[test]
    fn the_keychain_refuses_names_it_cannot_quote() {
        assert!(quotable("a\"b").is_err());
        assert!(quotable("fine").is_ok());
    }
}
