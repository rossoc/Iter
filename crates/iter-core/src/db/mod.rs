//! The SQLite store: [`Db`] opens and migrates the file and runs the generic CRUD that every
//! [`Table`] gets; the query modules add what is specific to tasks, groups and sessions.

use crate::error::{IterError, Result};
use crate::models::Organization;
use crate::models::{
    Board, Card, IMPORTANT_TAG, ListFilter, Named, Priority, Project, ProjectGroup, Push, Session,
    SessionConfig, Tag, Task, TaskLabel, TaskStatus, URGENT_TAG,
};
use chrono::NaiveDate;
use rusqlite::types::Value;
use rusqlite::{
    Connection, OptionalExtension, Params, Row, Transaction, TransactionBehavior, params,
    params_from_iter,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

mod groups;
mod migrate;
#[cfg(test)]
mod rebuild_tests;
mod retro;
mod sessions;
mod tasks;
#[cfg(test)]
mod tests;

pub use crate::models::Table;

/// Names bound per `ids_by_name` query (older SQLite allows 999 variables).
const NAME_CHUNK: usize = 500;

/// ` AND {alias}status <> 'done'` when `unfinished` (a task is finished when `done`), else
/// nothing; `alias` is the task table's prefix (`"t."` or empty).
fn and_unfinished(alias: &str, unfinished: bool) -> String {
    match unfinished {
        true => format!(" AND {alias}status <> 'done'"),
        false => String::new(),
    }
}

/// A `UNIQUE` violation (by extended result code, not message) on a unique-name table is
/// [`IterError::NameTaken`]; anything else is a database error.
fn write_error(error: rusqlite::Error, table: &str) -> IterError {
    let unique = matches!(
        &error,
        rusqlite::Error::SqliteFailure(e, _)
            if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
    );
    let kind = match table {
        "organizations" => "organization",
        "projects" => "project",
        "tasks" => "task",
        "boards" => "board",
        "tags" => "tag",
        _ => return error.into(),
    };
    if unique {
        IterError::NameTaken { kind }
    } else {
        error.into()
    }
}

/// `ids` as a JSON array for `json_each`: one bound variable however many ids.
fn json_ids(ids: &[i64]) -> String {
    format!(
        "[{}]",
        ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
    )
}

/// The half-open `[from 00:00:00, to+1day 00:00:00)` window of a date range, as stored text.
/// Half-open so no sub-second tail is dropped; an absent `from` is open-ended. Text comparison
/// is exact because [`crate::models::sqltypes::DATETIME_FMT`] is fixed-width and zero-padded.
fn range_bounds(from: Option<NaiveDate>, to: NaiveDate) -> (String, String) {
    let lower = from.map_or_else(
        || "0000-01-01 00:00:00".to_string(),
        |from| format!("{from} 00:00:00"),
    );
    let upper = to.succ_opt().map_or_else(
        || "9999-12-31 23:59:59".to_string(),
        |after| format!("{after} 00:00:00"),
    );
    (lower, upper)
}

/// `SELECT id, {columns} FROM {table} {tail}`; the only place a select list is spelled out.
fn select_sql<T: Table>(tail: &str) -> String {
    format!(
        "SELECT id, {} FROM {} {tail}",
        T::COLUMNS.join(", "),
        T::NAME
    )
}

/// A task's columns as `select_sql` lists them (`id, {COLUMNS}`), each prefixed with `alias`
/// (`"t."`) for a join. When `listed`, the long text a list never shows (`description`,
/// `branch_prefix`) is read as `''`: such a [`Task`] has both empty, whatever is stored.
fn task_columns(alias: &str, listed: bool) -> String {
    std::iter::once("id")
        .chain(Task::COLUMNS.iter().copied())
        .map(|column| match column {
            "description" | "branch_prefix" if listed => "''".to_string(),
            column => format!("{alias}{column}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `INSERT INTO {table} ({columns}) VALUES (?1, ..., ?n)` in `COLUMNS` order.
fn insert_sql<T: Table>() -> String {
    let placeholders: Vec<String> = (1..=T::COLUMNS.len()).map(|i| format!("?{i}")).collect();
    format!(
        "INSERT INTO {} ({}) VALUES ({})",
        T::NAME,
        T::COLUMNS.join(", "),
        placeholders.join(", ")
    )
}

/// `UPDATE {table} SET c1 = ?1, ... WHERE id = ?n+1`: `insert_sql`'s bindings plus the id.
fn update_sql<T: Table>() -> String {
    let assignments: Vec<String> = T::COLUMNS
        .iter()
        .enumerate()
        .map(|(i, column)| format!("{column} = ?{}", i + 1))
        .collect();
    format!(
        "UPDATE {} SET {} WHERE id = ?{}",
        T::NAME,
        assignments.join(", "),
        T::COLUMNS.len() + 1
    )
}

fn delete_sql<T: Table>() -> String {
    format!("DELETE FROM {} WHERE id = ?1", T::NAME)
}

pub struct Db {
    conn: Connection,
    /// The tasks whose rows a transaction in progress has written: published on the bus once it
    /// commits (a reader woken before the commit would read the old rows); none outside one.
    pending: RefCell<Option<Vec<i64>>>,
    /// The file as it was opened (SQLite reports it resolved, and a path of a socket beside it
    /// must stay short).
    file: Option<PathBuf>,
}

/// Switches to WAL (stored in the file). On a brand-new file two processes can race and SQLite
/// reports the loser busy at once, bypassing `busy_timeout`, so retry for about that long.
fn enable_wal(conn: &Connection) -> Result<()> {
    const ATTEMPTS: u32 = 500;
    for attempt in 1.. {
        match conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())) {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy && attempt < ATTEMPTS =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => return Ok(result?),
        }
    }
    unreachable!("the last attempt returns")
}

impl Db {
    /// A connection as it is, not migrated.
    fn over(conn: Connection) -> Self {
        Db {
            conn,
            pending: RefCell::new(None),
            file: None,
        }
    }

    /// Opens the file, creating it and its directory (which may not exist yet).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        // the WAL and shm files sqlite makes beside it take the database's permissions
        crate::files::make_private(path)?;
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;",
        )?;
        enable_wal(&conn)?;
        let db = Db {
            file: std::path::absolute(path).ok(),
            ..Db::over(conn)
        };
        db.migrate()?;
        Ok(db)
    }

    /// The file this connection is over; none for a database in memory.
    pub fn path(&self) -> Option<PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .and_then(|resolved| self.file.clone().or_else(|| Some(PathBuf::from(resolved))))
    }

    /// SQLite's `data_version`: it moves when another connection commits, never for this one's
    /// own writes, so a connection kept open only for it sees every outside change.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }

    fn find_one<T: Table>(&self, tail: &str, params: impl Params) -> Result<Option<T>> {
        Ok(self
            .conn
            .prepare_cached(&select_sql::<T>(tail))?
            .query_row(params, T::from_row)
            .optional()?)
    }

    fn find_all<T: Table>(&self, tail: &str, params: impl Params) -> Result<Vec<T>> {
        self.query_all(&select_sql::<T>(tail), params, T::from_row)
    }

    fn query_all<R>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnMut(&Row) -> rusqlite::Result<R>,
    ) -> Result<Vec<R>> {
        let mut stmt = self.conn.prepare_cached(sql)?;
        let rows = stmt
            .query_map(params, map)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn find_by_name<T: Named>(&self, name: &str) -> Result<Option<T>> {
        self.find_one("WHERE name = ?1", params![name])
    }

    pub fn resolve<T: Named>(&self, name: &str) -> Result<T> {
        self.find_by_name(name)?.ok_or_else(|| IterError::NotFound {
            kind: T::KIND,
            name: name.to_string(),
        })
    }

    /// Ids of the `T`s named `names`, all or nothing: an unknown name errors before anything is
    /// written. Chunked by [`NAME_CHUNK`].
    pub fn ids_by_name<T: Named>(&self, names: &[String]) -> Result<Vec<i64>> {
        let mut seen = HashSet::new();
        let wanted: Vec<&str> = names
            .iter()
            .map(String::as_str)
            .filter(|n| seen.insert(*n))
            .collect();
        let mut found: HashMap<String, i64> = HashMap::with_capacity(wanted.len());
        for chunk in wanted.chunks(NAME_CHUNK) {
            let marks = vec!["?"; chunk.len()].join(",");
            found.extend(self.query_all(
                &format!("SELECT name, id FROM {} WHERE name IN ({marks})", T::NAME),
                params_from_iter(chunk),
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )?);
        }
        wanted
            .iter()
            .map(|n| {
                found.get(*n).copied().ok_or_else(|| IterError::NotFound {
                    kind: T::KIND,
                    name: n.to_string(),
                })
            })
            .collect()
    }

    /// The one check before a task is saved, shared by the CLI editor and the web form: the task
    /// must have a name, then its tags must all exist. Nothing is written, so a refusal leaves the
    /// task untouched.
    pub fn checked_tag_ids(&self, task: &Task, tags: &[String]) -> Result<Vec<i64>> {
        crate::models::require_name("task", &task.name)?;
        self.ids_by_name::<Tag>(tags)
    }

    /// Every `T`'s name in listing order. Reads only `name`: completion runs this on every TAB.
    pub fn names<T: Named>(&self) -> Result<Vec<String>> {
        self.query_all(
            &format!("SELECT name FROM {} {}", T::NAME, T::LIST_TAIL),
            [],
            |row| row.get(0),
        )
    }

    /// One transaction; an error rolls everything back. `writes` must not open its own.
    pub fn atomically<R>(&self, writes: impl FnOnce() -> Result<R>) -> Result<R> {
        let tx = self.conn.unchecked_transaction()?;
        self.pending.replace(Some(Vec::new()));
        let done = writes();
        let committed = match &done {
            Ok(_) => tx.commit().map_err(IterError::from),
            Err(_) => Ok(()),
        };
        match (&done, committed.is_ok()) {
            (Ok(_), true) => self.publish_pending(),
            _ => drop(self.pending.take()),
        }
        committed?;
        done
    }

    /// One transaction to batch commits (one fsync). Work done is committed even if `writes` then
    /// fails. `writes` must not open its own.
    pub fn batched<R>(&self, writes: impl FnOnce() -> Result<R>) -> Result<R> {
        let tx = self.conn.unchecked_transaction()?;
        self.pending.replace(Some(Vec::new()));
        let result = writes();
        let committed = tx.commit();
        match committed.is_ok() {
            true => self.publish_pending(),
            false => drop(self.pending.take()),
        }
        committed?;
        result
    }

    pub fn insert<T: Table>(&self, item: &T) -> Result<i64> {
        self.conn
            .prepare_cached(&insert_sql::<T>())?
            .execute(params_from_iter(item.values()?))
            .map_err(|e| write_error(e, T::NAME))?;
        let id = self.conn.last_insert_rowid();
        self.announce(T::NAME, id);
        Ok(id)
    }

    pub fn update<T: Table>(&self, id: i64, item: &T) -> Result<()> {
        let mut values = item.values()?;
        values.push(id.into());
        self.conn
            .prepare_cached(&update_sql::<T>())?
            .execute(params_from_iter(values))
            .map_err(|e| write_error(e, T::NAME))?;
        self.announce(T::NAME, id);
        Ok(())
    }

    pub fn delete<T: Table>(&self, id: i64) -> Result<()> {
        // the row says whose task it was, and is gone after the delete
        let task = self.task_of_row(T::NAME, id);
        self.conn
            .prepare_cached(&delete_sql::<T>())?
            .execute(params![id])?;
        self.publish_task(task);
        Ok(())
    }

    /// The task a row of `table` (`tasks`, `sessions`, `session_configs`: what a task's state is
    /// made of) belongs to; none for any other table, or a row that is not there.
    fn task_of_row(&self, table: &str, id: i64) -> Option<i64> {
        match table {
            "tasks" => Some(id),
            "sessions" | "session_configs" => self
                .conn
                .query_row(
                    &format!("SELECT task_id FROM {table} WHERE id = ?1"),
                    params![id],
                    |row| row.get(0),
                )
                .ok(),
            _ => None,
        }
    }

    /// Tells the bus the row `id` of `table` changed, if it is part of a task's state.
    fn announce(&self, table: &str, id: i64) {
        let task = self.task_of_row(table, id);
        self.publish_task(task);
    }

    /// Publishes `task` on the bus beside this database (a file, with listeners): at once, or
    /// when the transaction that holds the write commits.
    fn publish_task(&self, task: Option<i64>) {
        let Some(task) = task else { return };
        if let Some(pending) = self.pending.borrow_mut().as_mut() {
            if !pending.contains(&task) {
                pending.push(task);
            }
            return;
        }
        if let Some(dir) = self.bus_dir() {
            crate::bus::publish(&dir, task);
        }
    }

    fn publish_pending(&self) {
        let tasks = self.pending.take().unwrap_or_default();
        if let Some(dir) = self.bus_dir() {
            for task in tasks {
                crate::bus::publish(&dir, task);
            }
        }
    }

    /// The bus folder of this database, when it exists: nobody has listened otherwise.
    fn bus_dir(&self) -> Option<PathBuf> {
        let dir = crate::bus::dir_of(&self.path()?);
        dir.is_dir().then_some(dir)
    }

    pub fn get<T: Table>(&self, id: i64) -> Result<Option<T>> {
        self.find_one("WHERE id = ?1", params![id])
    }

    /// The row `id` points at, or the error saying `what` the `of` named is gone.
    pub fn require<T: Table>(&self, id: i64, what: &'static str, of: &'static str) -> Result<T> {
        self.get(id)?.ok_or(IterError::Orphan { what, of })
    }

    /// How many tasks match `condition` (one `?1`-bound id), unread: tab badges.
    pub(super) fn count_tasks(&self, condition: &str, id: i64) -> Result<usize> {
        let n: i64 = self
            .conn
            .prepare_cached(&format!("SELECT COUNT(*) FROM tasks WHERE {condition}"))?
            .query_row(params![id], |row| row.get(0))?;
        Ok(n as usize)
    }

    pub fn list<T: Table>(&self) -> Result<Vec<T>> {
        self.find_all(T::LIST_TAIL, [])
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Db {
    /// Test support: from now on every write of a task's tag aborts, so a test can prove a save
    /// that fails at its tag step leaves nothing behind.
    pub fn fail_task_tag_writes(&self) {
        self.conn
            .execute_batch(
                "CREATE TRIGGER fail_task_tags BEFORE INSERT ON task_tags
                 BEGIN SELECT RAISE(ABORT, 'injected tag failure'); END;",
            )
            .expect("the failure trigger installs");
    }

    /// Test support: drops the table of the tasks' tags, so any later query that reads it
    /// errors; a test proves a path never reads tags this way (task 171 R6).
    pub fn drop_task_tags(&self) {
        self.conn
            .execute_batch("DROP TABLE task_tags")
            .expect("the tag table drops");
    }

    /// Test support: dates task `id`'s completion at `at` (`START_TIME_FMT`), which only the
    /// triggers write otherwise, and with the clock's now (task 152).
    pub fn set_done_at(&self, id: i64, at: &str) {
        self.conn
            .execute(
                "UPDATE tasks SET done_at = ?2 WHERE id = ?1",
                params![id, at],
            )
            .expect("done_at is set");
    }

    /// Test support: marks this connection with a `TEMP` table, which no other connection sees,
    /// even to the same file; [`Self::connection_marked`] then tells whether a `Db` is this
    /// connection again (task 171 R13).
    pub fn mark_connection(&self) {
        self.conn
            .execute_batch("CREATE TEMP TABLE IF NOT EXISTS iter_test_mark (x)")
            .expect("the mark is made");
    }

    /// Test support: whether [`Self::mark_connection`] was called on this connection.
    pub fn connection_marked(&self) -> bool {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM temp.sqlite_master WHERE name = 'iter_test_mark'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .expect("temp.sqlite_master reads")
            > 0
    }
}
