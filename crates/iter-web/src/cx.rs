//! What a handler takes from the request and the process: the `{id}` of the path, the app (database and clock).

use chrono::NaiveDateTime;
use iter_core::{app::App, db::Db};
use topcoat::{Result, context::Cx, router::path_param};

// The `{id}` of every route with one: a number, else a 400.
path_param!(id: i64, error = bad_request);

pub fn path_id(cx: &Cx) -> Result<i64> {
    Ok(*path_param::<Id>(cx)?)
}

pub fn app() -> Result<App> {
    Ok(App::open()?)
}

/// A new connection: one per request.
pub fn fresh_db() -> Result<Db> {
    Ok(app()?.db)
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
