//! What a handler takes from the request and the process: the `{id}` of the path, the app (database and clock).

use chrono::NaiveDateTime;
use iter_core::{app::App, db::Db, error::IterError, secret::KeyStore};
use std::{
    ops::Deref,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Mutex,
};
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
    Ok(kept_db()?.map(|db| App::over(db, now())))
}

/// What a database file is on disk (device, inode): a file removed and made again, or another
/// renamed over it, at the same path is another one.
type FileId = (u64, u64);

/// The identity of the file at `path` now; `None` when there is none.
fn file_id(path: &Path) -> Option<FileId> {
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// A connection no request holds, with the file it is over.
struct Idle {
    path: PathBuf,
    id: FileId,
    db: Db,
}

/// The connections no request holds: opened and migrated once, so their `prepare_cached`
/// statements serve request after request (task 171).
static IDLE: Mutex<Vec<Idle>> = Mutex::new(Vec::new());

/// More idle connections than this (requests that ran at once) are closed when given back.
const MOST_IDLE: usize = 8;

/// A request's connection to the database the config names: an idle one over that file, or a
/// new one (opened and migrated) when there is none. Given back when dropped.
pub fn fresh_db() -> Result<KeptDb> {
    Ok(kept_db()?)
}

fn kept_db() -> iter_core::error::Result<KeptDb> {
    let path = iter_core::config::load()?.db_path()?;
    // one stat a request: an idle connection serves only the file now at the path (task 453)
    let id = file_id(&path);
    let (idle, stale) = take_idle(&path, id);
    // closed at once, to free the old file's descriptors. Closing one never touches the new
    // file's journal: SQLite skips the checkpoint and the delete of `<path>-wal`/`-shm` when the
    // path no longer names the file it opened (pager.c `databaseIsUnmoved`); a held connection
    // given back with the old identity is closed by the next request just as safely (task 501)
    drop(stale);
    let (db, id) = match idle {
        Some(db) => (db, id),
        None => {
            let db = Db::open(&path).map_err(|source| IterError::OpenDb {
                path: path.clone(),
                source: Box::new(source),
            })?;
            (db, file_id(&path))
        }
    };
    Ok(Kept {
        held: Some(db),
        path,
        id,
    })
}

/// An idle connection over the file `id` at `path`, taken out of the idle ones, and the idle
/// connections over a file the path no longer names (removed or replaced since), taken out to
/// be closed.
fn take_idle(path: &Path, id: Option<FileId>) -> (Option<Db>, Vec<Idle>) {
    let Ok(mut idle) = IDLE.lock() else {
        return (None, Vec::new());
    };
    let stale: Vec<Idle> = idle
        .extract_if(.., |i| i.path == path && Some(i.id) != id)
        .collect();
    let at = idle.iter().rposition(|i| i.path == path);
    (at.map(|at| idle.swap_remove(at).db), stale)
}

/// Puts `kept` with the idle connections, unless there are enough.
fn give_back(kept: Idle) {
    if let Ok(mut idle) = IDLE.lock()
        && idle.len() < MOST_IDLE
    {
        idle.push(kept);
    }
}

/// What a kept connection can be held as: the connection itself, or an app over it.
pub trait OverDb {
    /// The connection, to give back.
    fn into_db(self) -> Db;
}

impl OverDb for Db {
    fn into_db(self) -> Db {
        self
    }
}

impl OverDb for App {
    fn into_db(self) -> Db {
        self.db
    }
}

/// A connection held by one request, as a `T` ([`Db`] or an [`App`] over it); it derefs to the
/// `T` and its connection goes back to the idle ones when dropped.
pub struct Kept<T: OverDb> {
    held: Option<T>,
    path: PathBuf,
    /// The file the connection opened; `None` (not given back) when it could not be read.
    id: Option<FileId>,
}

/// A kept connection: what [`fresh_db`] gives.
pub type KeptDb = Kept<Db>;

/// An [`App`] over a kept connection: what [`app`] gives.
pub type KeptApp = Kept<App>;

impl<T: OverDb> Kept<T> {
    /// The same connection, held as what `f` makes of it.
    fn map<U: OverDb>(mut self, f: impl FnOnce(T) -> U) -> Kept<U> {
        Kept {
            held: self.held.take().map(f),
            path: std::mem::take(&mut self.path),
            id: self.id,
        }
    }
}

impl<T: OverDb> Deref for Kept<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.held.as_ref().expect("held until dropped")
    }
}

impl<T: OverDb> Drop for Kept<T> {
    fn drop(&mut self) {
        if let (Some(held), Some(id)) = (self.held.take(), self.id) {
            give_back(Idle {
                path: std::mem::take(&mut self.path),
                id,
                db: held.into_db(),
            });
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

    /// The idle connections now: what the R2 test bounds.
    fn idle_count() -> usize {
        IDLE.lock().expect("the idle list locks").len()
    }

    /// Task 453 R1: `app()` takes and gives back the same kept connections as `fresh_db()`: an
    /// `app()` after an `app()` gets its connection, and so does a `fresh_db()` after it (one
    /// idle list). Characterisation: passes today.
    #[test]
    fn an_app_reuses_a_kept_connection() {
        let name = "an_app_reuses_a_kept_connection";
        if crate::testutil::isolated_in(module_path!(), name, None) {
            return;
        }
        {
            let first = app().expect("opens");
            first.db.mark_connection();
        }
        {
            let second = app().expect("opens");
            assert!(
                second.db.connection_marked(),
                "the second app() opened its own connection"
            );
        }
        let db = fresh_db().expect("opens");
        assert!(
            db.connection_marked(),
            "fresh_db() after app() opened its own connection"
        );
    }

    /// Task 453 R2: more requests than `MOST_IDLE` holding a connection at once each hold their
    /// own (the one idle connection goes to exactly one of them); given back, at most
    /// `MOST_IDLE` stay idle and the next request reuses one. Characterisation: passes today.
    #[test]
    fn many_requests_at_once_each_hold_their_own_connection() {
        let name = "many_requests_at_once_each_hold_their_own_connection";
        if crate::testutil::isolated_in(module_path!(), name, None) {
            return;
        }
        // one marked connection idle before the rush
        fresh_db().expect("opens").mark_connection();
        assert_eq!(idle_count(), 1, "the first connection went back");

        const AT_ONCE: usize = 2 * MOST_IDLE;
        let held = std::sync::Barrier::new(AT_ONCE);
        let checked = std::sync::Barrier::new(AT_ONCE);
        let marked: usize = std::thread::scope(|s| {
            let threads: Vec<_> = (0..AT_ONCE)
                .map(|_| {
                    s.spawn(|| {
                        let db = fresh_db().expect("opens");
                        held.wait(); // every request holds a connection now
                        let was = db.connection_marked();
                        checked.wait(); // every request has looked before any marks
                        db.mark_connection();
                        usize::from(was)
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|t| t.join().expect("the request ran"))
                .sum()
        });
        assert_eq!(
            marked, 1,
            "the one idle connection was held by {marked} requests at once"
        );
        let idle = idle_count();
        assert!(
            idle <= MOST_IDLE,
            "{idle} idle connections, more than {MOST_IDLE}"
        );
        assert!(idle > 0, "no connection was kept");
        assert!(
            fresh_db().expect("opens").connection_marked(),
            "the next request opened its own instead of reusing one"
        );
    }

    /// An organization named `name` in `db`.
    fn org_named(db: &Db, name: &str) {
        db.insert(&iter_core::models::Organization {
            name: name.into(),
            ..iter_core::models::Organization::template(&iter_core::models::Settings::default())
        })
        .expect("the organization inserts");
    }

    /// The names of the organizations of the request's database.
    fn org_names() -> Vec<String> {
        let db = fresh_db().expect("opens");
        db.list::<iter_core::models::Organization>()
            .expect("the organizations read")
            .into_iter()
            .map(|o| o.name)
            .collect()
    }

    /// The files `path` + each of `suffixes`, removed (`""`: the database file itself).
    fn remove_files(path: &std::path::Path, suffixes: &[&str]) {
        for suffix in suffixes {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            let _ = std::fs::remove_file(file);
        }
    }

    /// Task 453 R3: a database file replaced at the same path between two requests (removed and
    /// made again; another file renamed over it) is read anew by the next request, never through
    /// the idle connection to the old file. Fails today: only a missing file is caught
    /// (`path.exists()`), so the next request reads the old, unlinked file.
    #[test]
    fn a_database_replaced_at_the_same_path_is_read_anew() {
        let name = "a_database_replaced_at_the_same_path_is_read_anew";
        if crate::testutil::isolated_in(module_path!(), name, None) {
            return;
        }
        let path = iter_core::config::config()
            .db_path()
            .expect("a scratch database path");
        org_named(&fresh_db().expect("opens"), "first");
        assert_eq!(org_names(), ["first"], "the first file's row");

        // removed and made again
        remove_files(&path, &["", "-wal", "-shm"]);
        org_named(&Db::open(&path).expect("opens"), "remade");
        assert_eq!(
            org_names(),
            ["remade"],
            "a file removed and made again was read through the old connection"
        );

        // another file renamed over it
        let other = path.with_file_name("other.db");
        org_named(&Db::open(&other).expect("opens"), "renamed");
        // the old file's journal goes with it, as a whole database copied in would
        remove_files(&path, &["-wal", "-shm"]);
        std::fs::rename(&other, &path).expect("renames over the database");
        assert_eq!(
            org_names(),
            ["renamed"],
            "a file renamed over the database was read through the old connection"
        );
    }

    /// The bytes of `<path>-wal`; 0 when there is none.
    fn wal_len(path: &std::path::Path) -> u64 {
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        std::fs::metadata(wal).map_or(0, |m| m.len())
    }

    /// Another database file, with the organization `name` (checkpointed: its journal is gone),
    /// renamed over the one at `path`, whose journal goes with it.
    fn replace_with(path: &std::path::Path, name: &str) {
        let other = path.with_file_name("other.db");
        org_named(&Db::open(&other).expect("opens"), name);
        remove_files(path, &["-wal", "-shm"]);
        std::fs::rename(&other, path).expect("renames over the database");
    }

    /// The names of the organizations of a connection opened apart, as another process would.
    fn org_names_apart(path: &std::path::Path) -> Vec<String> {
        Db::open(path)
            .expect("opens")
            .list::<iter_core::models::Organization>()
            .expect("the organizations read")
            .into_iter()
            .map(|o| o.name)
            .collect()
    }

    /// Task 501 R1: a request holds its connection while the database file is replaced; a second
    /// request opens the new file and commits a row, left in `<path>-wal`, and still holds its
    /// connection; the first gives its connection back and a third request runs. The row stays:
    /// `<path>-wal` is the new file's journal and was not deleted. Characterisation: passes today.
    /// The first is given back with the old file's identity and the third closes it, but SQLite's
    /// close skips its checkpoint and its delete of `<path>-wal`/`-shm` when the path no longer
    /// names the file it opened (pager.c `databaseIsUnmoved`, `SQLITE_FCNTL_HAS_MOVED`).
    #[test]
    fn a_connection_held_across_a_replace_keeps_the_new_files_journal() {
        let name = "a_connection_held_across_a_replace_keeps_the_new_files_journal";
        if crate::testutil::isolated_in(module_path!(), name, None) {
            return;
        }
        let path = iter_core::config::config()
            .db_path()
            .expect("a scratch database path");
        let held = fresh_db().expect("opens");
        org_named(&held, "old");

        replace_with(&path, "new");
        let second = fresh_db().expect("opens");
        org_named(&second, "committed");
        assert!(
            wal_len(&path) > 0,
            "the second request's row is not in <path>-wal, so the test shows nothing"
        );

        drop(held);
        drop(fresh_db().expect("opens"));
        assert!(
            wal_len(&path) > 0,
            "<path>-wal, the new file's journal, was deleted by closing the old file's connection"
        );
        assert_eq!(
            org_names_apart(&path),
            ["committed", "new"],
            "the row committed into the new file was lost"
        );
        drop(second);
    }

    /// Task 501 R2: an idle connection over a replaced file is closed by the next request, while
    /// a connection opened apart (another `iter` process) has the new file open with a committed
    /// row in `<path>-wal`. The row stays. Characterisation: passes today, for the same reason as
    /// R1 (SQLite does not clean up the journal of a file the path no longer names), not because
    /// `kept_db` closes stale connections before it opens, which orders only this process's.
    #[test]
    fn closing_a_stale_idle_connection_keeps_another_connections_journal() {
        let name = "closing_a_stale_idle_connection_keeps_another_connections_journal";
        if crate::testutil::isolated_in(module_path!(), name, None) {
            return;
        }
        let path = iter_core::config::config()
            .db_path()
            .expect("a scratch database path");
        org_named(&fresh_db().expect("opens"), "old");

        replace_with(&path, "new");
        let apart = Db::open(&path).expect("opens");
        org_named(&apart, "committed");
        assert!(
            wal_len(&path) > 0,
            "the row opened apart is not in <path>-wal, so the test shows nothing"
        );

        drop(fresh_db().expect("opens"));
        assert!(
            wal_len(&path) > 0,
            "<path>-wal, the new file's journal, was deleted by closing the stale idle connection"
        );
        assert_eq!(
            org_names_apart(&path),
            ["committed", "new"],
            "the row committed apart into the new file was lost"
        );
        drop(apart);
    }
}
