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
}
