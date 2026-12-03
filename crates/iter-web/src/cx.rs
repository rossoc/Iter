//! What a handler takes from the request and the process: the `{id}` of the path, the app (database and clock).

use chrono::NaiveDateTime;
use iter_core::{app::App, db::Db, error::IterError, secret::KeyStore};
use std::{ops::Deref, path::PathBuf, sync::Mutex};
use topcoat::{Result, context::Cx, router::path_param};

// The `{id}` of every route with one: a number, else a 400.
path_param!(id: i64, error = bad_request);

pub fn path_id(cx: &Cx) -> Result<i64> {
    Ok(*path_param::<Id>(cx)?)
}

/// The app of a request: a kept connection ([`fresh_db`]) and the request's `now`. Its
/// connection goes back to the idle ones when it is dropped. An iter error, so a form's save
/// (which answers one) can open it too.
pub fn app() -> iter_core::error::Result<KeptApp> {
    let mut kept = kept_db()?;
    let db = kept.db.take().expect("held until dropped");
    Ok(KeptApp {
        app: Some(App::over(db, now())),
        path: std::mem::take(&mut kept.path),
    })
}

/// The connections no request holds, with the file each is over: opened and migrated once, so
/// their `prepare_cached` statements serve request after request (task 171).
static IDLE: Mutex<Vec<(PathBuf, Db)>> = Mutex::new(Vec::new());

/// More idle connections than this (requests that ran at once) are closed when given back.
const MOST_IDLE: usize = 8;

/// A request's connection to the database the config names: an idle one over that file, or a
/// new one (opened and migrated) when there is none. Given back when dropped.
pub fn fresh_db() -> Result<KeptDb> {
    Ok(kept_db()?)
}

fn kept_db() -> iter_core::error::Result<KeptDb> {
    let path = iter_core::config::load()?.db_path()?;
    let idle = IDLE.lock().ok().and_then(|mut idle| {
        let at = idle.iter().rposition(|(file, _)| *file == path)?;
        Some(idle.swap_remove(at).1)
    });
    // a file removed since (a scratch database made again) is opened anew
    let db = match idle {
        Some(db) if path.exists() => db,
        _ => Db::open(&path).map_err(|source| IterError::OpenDb {
            path: path.clone(),
            source: Box::new(source),
        })?,
    };
    Ok(KeptDb { db: Some(db), path })
}

/// Puts `db` (over the file `path`) with the idle connections, unless there are enough.
fn give_back(path: PathBuf, db: Db) {
    if let Ok(mut idle) = IDLE.lock()
        && idle.len() < MOST_IDLE
    {
        idle.push((path, db));
    }
}

/// A connection held by one request; it derefs to [`Db`] and goes back to the idle ones when
/// dropped.
pub struct KeptDb {
    db: Option<Db>,
    path: PathBuf,
}

impl Deref for KeptDb {
    type Target = Db;

    fn deref(&self) -> &Db {
        self.db.as_ref().expect("held until dropped")
    }
}

impl Drop for KeptDb {
    fn drop(&mut self) {
        if let Some(db) = self.db.take() {
            give_back(std::mem::take(&mut self.path), db);
        }
    }
}

/// An [`App`] over a kept connection, held by one request; it derefs to the app and gives its
/// connection back when dropped.
pub struct KeptApp {
    app: Option<App>,
    path: PathBuf,
}

impl Deref for KeptApp {
    type Target = App;

    fn deref(&self) -> &App {
        self.app.as_ref().expect("held until dropped")
    }
}

impl Drop for KeptApp {
    fn drop(&mut self) {
        if let Some(app) = self.app.take() {
            give_back(std::mem::take(&mut self.path), app.db);
        }
    }
}

/// Where the org pages keep and read an organization's API key: the macOS keychain in `iter
/// serve`; in tests, one in-memory store per process (its threads share it, so tests use names
/// of their own), so no web test ever runs `security` against the user's keychain (task 445).
#[cfg(not(test))]
pub fn keys() -> &'static (impl KeyStore + Sync) {
    &iter_core::secret::Keychain
}

#[cfg(test)]
pub fn keys() -> &'static (impl KeyStore + Sync) {
    static KEYS: std::sync::LazyLock<iter_core::secret::fake::MemoryKeys> =
        std::sync::LazyLock::new(Default::default);
    &*KEYS
}

/// The local wall time, without a zone. In tests, the time `set_now` gave, if any.
pub fn now() -> NaiveDateTime {
    #[cfg(test)]
    if let Some(t) = *CLOCK.lock().unwrap_or_else(|e| e.into_inner()) {
        return t;
    }
    chrono::Local::now().naive_local()
}

// Process-wide, not thread-local: the router runs handlers on other threads. Tests that set it
// run in a child process, so one test's clock never reaches another.
#[cfg(test)]
static CLOCK: std::sync::Mutex<Option<NaiveDateTime>> = std::sync::Mutex::new(None);

/// Stops the web clock at `t` for the rest of this process.
#[cfg(test)]
pub fn set_now(t: NaiveDateTime) {
    *CLOCK.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_web_clock_is_the_local_wall_time() {
        let off = (chrono::Local::now().naive_local() - now())
            .num_seconds()
            .abs();
        assert!(off < 5, "{off}s from the local time");
    }

    /// Task 171 R13: two requests in a row on the same database file get the same connection
    /// (opened and migrated once, so `prepare_cached` hits across requests); a connection opened
    /// apart is another one. Runs in a scratch config, so the database is a scratch file. Fails
    /// today: `fresh_db` opens a new connection per call.
    #[test]
    fn requests_on_one_database_share_a_connection() {
        let name = "requests_on_one_database_share_a_connection";
        if crate::testutil::isolated_in(module_path!(), name, None) {
            return;
        }
        {
            let first = fresh_db().expect("opens");
            first.mark_connection();
            assert!(first.connection_marked(), "the probe marks a connection");
        }
        let second = fresh_db().expect("opens");
        assert!(
            second.connection_marked(),
            "the second request opened its own"
        );
        let path = iter_core::config::config()
            .db_path()
            .expect("a scratch database path");
        let apart = Db::open(path).expect("opens");
        assert!(
            !apart.connection_marked(),
            "a connection of its own is not marked"
        );
    }
}
