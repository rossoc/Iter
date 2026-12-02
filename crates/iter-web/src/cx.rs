//! What a handler takes from the request and the process: the `{id}` of the path, the app (database and clock).

use chrono::NaiveDateTime;
use iter_core::{app::App, db::Db};
use std::{ops::Deref, path::PathBuf, sync::Mutex};
use topcoat::{Result, context::Cx, router::path_param};

// The `{id}` of every route with one: a number, else a 400.
path_param!(id: i64, error = bad_request);

pub fn path_id(cx: &Cx) -> Result<i64> {
    Ok(*path_param::<Id>(cx)?)
}

pub fn app() -> Result<App> {
    Ok(App::open()?)
}

/// The connections no request holds, with the file each is over: opened and migrated once, so
/// their `prepare_cached` statements serve request after request (task 171).
static IDLE: Mutex<Vec<(PathBuf, Db)>> = Mutex::new(Vec::new());

/// More idle connections than this (requests that ran at once) are closed when given back.
const MOST_IDLE: usize = 8;

/// A request's connection to the database the config names: an idle one over that file, or a
/// new one (opened and migrated) when there is none. Given back when dropped.
pub fn fresh_db() -> Result<KeptDb> {
    let path = iter_core::config::load()?.db_path()?;
    let idle = IDLE.lock().ok().and_then(|mut idle| {
        let at = idle.iter().rposition(|(file, _)| *file == path)?;
        Some(idle.swap_remove(at).1)
    });
    // a file removed since (a scratch database made again) is opened anew
    let db = match idle {
        Some(db) if path.exists() => db,
        _ => App::open_db(path.clone())?,
    };
    Ok(KeptDb { db: Some(db), path })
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
        let Some(db) = self.db.take() else { return };
        if let Ok(mut idle) = IDLE.lock()
            && idle.len() < MOST_IDLE
        {
            idle.push((std::mem::take(&mut self.path), db));
        }
    }
}

/// The local wall time, without a zone.
pub fn now() -> NaiveDateTime {
    chrono::Local::now().naive_local()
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
        if crate::toast_tests::isolated_in(module_path!(), name, None) {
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
