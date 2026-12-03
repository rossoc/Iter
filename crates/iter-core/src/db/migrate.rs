//! Schema migrations: the versioned history and the steps it runs.

use super::*;
use std::path::PathBuf;

/// One migration: what it does and whether the database is copied before it runs.
#[derive(Clone, Copy)]
pub(super) struct Step {
    pub run: fn(&Db) -> Result<()>,
    /// Copy the database to `<db>.before-v7` right before the step runs, once, unless it is a new
    /// database. For a step that cannot be undone from the data left.
    pub copy_first: bool,
}

impl Step {
    const fn new(run: fn(&Db) -> Result<()>) -> Self {
        Step {
            run,
            copy_first: false,
        }
    }

    const fn copying(run: fn(&Db) -> Result<()>) -> Self {
        Step {
            run,
            copy_first: true,
        }
    }
}

impl Db {
    /// Brings the schema up to date. `PRAGMA user_version` counts the [`Self::MIGRATIONS`] run, so an
    /// up-to-date open costs one pragma read (serve and completion open per request/TAB). Each step
    /// and its version bump share one `IMMEDIATE` transaction: the write lock is taken up front
    /// (where `busy_timeout` waits; a mid-step upgrade fails outright) and the version re-read
    /// under it, so a concurrent process skips a step already run.
    ///
    /// Foreign keys are off for the whole run and on again after it: inside a transaction the
    /// pragma is a no-op, and a table rebuild ([`Self::task_titles_repeat`]) would otherwise
    /// cascade-delete every row that points at the dropped table.
    pub(super) fn migrate(&self) -> Result<()> {
        self.migrate_with(Self::MIGRATIONS)
    }

    /// [`Self::migrate`] over `steps` (a seam: tests append or break a step).
    pub(super) fn migrate_with(&self, steps: &[Step]) -> Result<()> {
        if self.user_version()? >= steps.len() {
            return Ok(());
        }
        let had_tasks = self.table_exists("tasks")?;
        self.conn.execute_batch("PRAGMA foreign_keys = OFF")?;
        let run = self.run_pending_steps(steps, had_tasks);
        self.conn.execute_batch("PRAGMA foreign_keys = ON")?;
        run
    }

    fn run_pending_steps(&self, steps: &[Step], had_tasks: bool) -> Result<()> {
        loop {
            let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
            let done = self.user_version()?;
            let Some(step) = steps.get(done) else {
                return Ok(());
            };
            if had_tasks && step.copy_first {
                self.keep_a_copy()?;
            }
            (step.run)(self)?;
            tx.execute_batch(&format!("PRAGMA user_version = {}", done + 1))?;
            tx.commit()?;
        }
    }

    /// Copies a database that held tasks when it was opened to `<db>.before-v7` (the version of the
    /// title rebuild, the step that asks for it) right before that step, once: an existing copy is
    /// kept. The copy is made on a second connection (`VACUUM INTO` reads, so it runs beside our write lock) under a temporary
    /// name and renamed into place.
    fn keep_a_copy(&self) -> Result<()> {
        let Some(path) = self.conn.path().filter(|p| !p.is_empty()) else {
            return Ok(());
        };
        let copy = PathBuf::from(format!("{path}.before-v7"));
        if copy.exists() {
            return Ok(());
        }
        let partial = PathBuf::from(format!("{}.{}", copy.display(), std::process::id()));
        let _ = std::fs::remove_file(&partial);
        Connection::open(path)?.execute("VACUUM INTO ?1", params![partial.to_string_lossy()])?;
        crate::files::make_private(&partial)?;
        std::fs::rename(&partial, &copy)?;
        Ok(())
    }

    pub(super) fn user_version(&self) -> Result<usize> {
        let done: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        Ok(usize::try_from(done).unwrap_or(0))
    }

    /// Oldest first. Append a step; never edit a shipped one.
    pub(super) const MIGRATIONS: &[Step] = &[
        Step::new(Self::baseline),
        Step::new(Self::flags_to_tags),
        Step::new(Self::drop_short_sessions),
        // `notes_path`, then the platform columns: both are declared in `add_missing_columns`
        Step::new(Self::add_missing_columns),
        Step::new(Self::add_missing_columns),
        Step::new(Self::add_pushes),
        Step::copying(Self::task_titles_repeat),
        // `projects.agent_commands`, declared in `add_missing_columns`
        Step::new(Self::add_missing_columns),
        Step::new(Self::index_unfinished_tasks),
        Step::new(Self::record_done_at),
        // `boards.retro_grace`, declared in `add_missing_columns`, and `retrospectives`
        Step::new(Self::add_retrospectives),
    ];

    /// A board's grace and one comment per board and two-week period (task 152).
    pub(super) fn add_retrospectives(&self) -> Result<()> {
        self.add_missing_columns()?;
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS retrospectives (
                board_id     INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
                period_start TEXT NOT NULL,
                comment      TEXT NOT NULL,
                PRIMARY KEY (board_id, period_start)
             );",
        )?;
        Ok(())
    }

    /// `tasks.done_at` (`%Y-%m-%d %H:%M`, local): when a task last became done (task 152). Kept by
    /// triggers, so every path (CLI, MCP, web, sync, a raw `UPDATE`) records it; it is not a
    /// [`Task`] column, so a generic update never overwrites it. The tasks already done are dated
    /// by the end of their last session, if any (and if `sessions` has times). Idempotent: a task
    /// rebuild drops the column and its triggers, and a later run puts them back.
    pub(super) fn record_done_at(&self) -> Result<()> {
        if !self.column_exists("tasks", "done_at")? {
            self.conn
                .execute_batch("ALTER TABLE tasks ADD COLUMN done_at TEXT;")?;
        }
        self.conn.execute_batch(
            "CREATE TRIGGER IF NOT EXISTS tasks_done_at_insert
                AFTER INSERT ON tasks
                WHEN NEW.status = 'done' AND NEW.done_at IS NULL
             BEGIN
                UPDATE tasks SET done_at = strftime('%Y-%m-%d %H:%M', 'now', 'localtime')
                WHERE id = NEW.id;
             END;
             CREATE TRIGGER IF NOT EXISTS tasks_done_at_update
                AFTER UPDATE OF status ON tasks
                WHEN NEW.status IS NOT OLD.status
             BEGIN
                UPDATE tasks SET done_at = CASE NEW.status
                    WHEN 'done' THEN strftime('%Y-%m-%d %H:%M', 'now', 'localtime')
                    ELSE NULL END
                WHERE id = NEW.id;
             END;
             CREATE INDEX IF NOT EXISTS idx_tasks_start ON tasks(start_time);
             CREATE INDEX IF NOT EXISTS idx_tasks_done_at ON tasks(done_at);",
        )?;
        // a store older than the sessions' times (a legacy `sessions` of ids only) has nothing
        // to date them by: they stay undated
        if self.column_exists("sessions", "start")? && self.column_exists("sessions", "end")? {
            self.conn.execute_batch(
                "UPDATE tasks SET done_at = (
                    SELECT substr(MAX(COALESCE(s.end, s.start)), 1, 16) FROM sessions s
                    WHERE s.task_id = tasks.id)
                 WHERE status = 'done' AND done_at IS NULL;",
            )?;
        }
        Ok(())
    }

    /// A partial index of the unfinished tasks by project: a board reads only those, and done
    /// tasks pile up (task 171).
    pub(super) fn index_unfinished_tasks(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_tasks_unfinished
                ON tasks(project_id) WHERE status <> 'done';",
        )?;
        Ok(())
    }

    pub(super) fn add_pushes(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS pushes (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                organization_id INTEGER NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
                from_day        TEXT NOT NULL,
                to_day          TEXT NOT NULL,
                hash            TEXT NOT NULL,
                at              TEXT NOT NULL,
                results         TEXT NOT NULL DEFAULT ''
             );
             CREATE INDEX IF NOT EXISTS idx_pushes_organization ON pushes(organization_id, hash);",
        )?;
        Ok(())
    }

    /// Two tasks of a project may share a title: `tasks` is rebuilt without `UNIQUE (project_id,
    /// name)`, keeping every id (tags, session configs and sessions point at them) and the id
    /// sequence, so a deleted task's id is never handed out again. Foreign keys are off (see
    /// [`Self::migrate`]); the rebuild must leave no new violation.
    pub(super) fn task_titles_repeat(&self) -> Result<()> {
        self.add_missing_columns()?;
        let before = self.foreign_key_violations()?;
        let sequence: Option<i64> = self
            .conn
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name = 'tasks'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        // a database older than the baseline's columns lacks some of the original ones too
        let kept = |column: &str, default: &str| -> Result<String> {
            Ok(if self.column_exists("tasks", column)? {
                column.to_string()
            } else {
                default.to_string()
            })
        };
        let (description, github_issue, status) = (
            kept("description", "''")?,
            kept("github_issue", "NULL")?,
            kept("status", "'queue'")?,
        );
        self.conn.execute_batch(&format!(
            "CREATE TABLE tasks_rebuilt (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id    INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                name          TEXT NOT NULL,
                description   TEXT NOT NULL DEFAULT '',
                github_issue  INTEGER,
                status        TEXT NOT NULL DEFAULT 'queue' CHECK (status IN ('queue', 'wip', 'done')),
                matrix_placed INTEGER NOT NULL DEFAULT 0,
                start_time    TEXT,
                duration      INTEGER,
                branch_prefix TEXT NOT NULL DEFAULT ''
             );
             INSERT INTO tasks_rebuilt (id, project_id, name, description, github_issue, status,
                                        matrix_placed, start_time, duration, branch_prefix)
                SELECT id, project_id, name, {description}, {github_issue}, {status}, matrix_placed,
                       start_time, duration, branch_prefix
                FROM tasks;
             DROP TABLE tasks;
             ALTER TABLE tasks_rebuilt RENAME TO tasks;",
            ))?;
        if let Some(seq) = sequence {
            self.conn.execute(
                "UPDATE sqlite_sequence SET seq = MAX(seq, ?1) WHERE name = 'tasks'",
                params![seq],
            )?;
        }
        if self.foreign_key_violations()? > before {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
                Some("rebuilding tasks broke a foreign key".into()),
            )
            .into());
        }
        Ok(())
    }

    fn foreign_key_violations(&self) -> Result<usize> {
        let mut stmt = self.conn.prepare("PRAGMA foreign_key_check")?;
        Ok(stmt.query_map([], |_| Ok(()))?.count())
    }

    /// Everything before versioning; idempotent. The `CREATE TABLE`s hold the original columns;
    /// later ones are declared once in [`Self::add_missing_columns`].
    pub(super) fn baseline(&self) -> Result<()> {
        self.rename_legacy_tables()?;
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS boards (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS tags (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                name            TEXT NOT NULL UNIQUE,
                color           TEXT NOT NULL,
                description     TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS organizations (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT '',
                github          INTEGER NOT NULL DEFAULT 0,
                tmux            INTEGER NOT NULL DEFAULT 1,
                auto_branch     INTEGER NOT NULL DEFAULT 1,
                branch_template TEXT NOT NULL DEFAULT 'feat/{task}'
             );
             CREATE TABLE IF NOT EXISTS projects (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT '',
                base_path       TEXT NOT NULL,
                github          INTEGER NOT NULL DEFAULT 0,
                tmux            INTEGER NOT NULL DEFAULT 1,
                auto_branch     INTEGER NOT NULL DEFAULT 1,
                branch_template TEXT NOT NULL DEFAULT 'feat/{task}'
             );
             CREATE TABLE IF NOT EXISTS tasks (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id    INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                name          TEXT NOT NULL,
                description   TEXT NOT NULL DEFAULT '',
                github_issue  INTEGER,
                status        TEXT NOT NULL DEFAULT 'queue' CHECK (status IN ('queue', 'wip', 'done')),
                UNIQUE (project_id, name)
             );
             CREATE TABLE IF NOT EXISTS task_tags (
                task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
                tag_id  INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
                PRIMARY KEY (task_id, tag_id)
             );
             CREATE TABLE IF NOT EXISTS session_configs (
                id                INTEGER PRIMARY KEY AUTOINCREMENT,
                task_id           INTEGER NOT NULL UNIQUE REFERENCES tasks(id) ON DELETE CASCADE,
                tmux_session_name TEXT,
                github_branch     TEXT,
                worktree_path     TEXT
             );
             CREATE TABLE IF NOT EXISTS sessions (
                id      INTEGER PRIMARY KEY AUTOINCREMENT,
                task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
                start   TEXT NOT NULL,
                end     TEXT,
                message TEXT
             );",
        )?;
        self.add_missing_columns()?;
        self.seed_tags()?;
        self.create_indexes();
        Ok(())
    }

    /// Urgent/important move from two `tasks` columns onto the two built-in tags (see
    /// [`Priority`]); nothing to move if the columns never existed.
    pub(super) fn flags_to_tags(&self) -> Result<()> {
        for (column, tag) in [("urgency", URGENT_TAG), ("importance", IMPORTANT_TAG)] {
            if !self.column_exists("tasks", column)? {
                continue;
            }
            self.conn.execute(
                &format!(
                    "INSERT OR IGNORE INTO task_tags (task_id, tag_id)
                     SELECT t.id, g.id FROM tasks t, tags g
                     WHERE g.name = ?1 AND t.{column} != 0"
                ),
                params![tag],
            )?;
            self.conn
                .execute_batch(&format!("ALTER TABLE tasks DROP COLUMN {column};"))?;
        }
        Ok(())
    }

    /// Drops closed sessions under [`Session::MIN_SECONDS`]. Whole seconds (`strftime('%s')`):
    /// `julianday` float error puts an exact minute at 59.99... Open sessions stay.
    pub(super) fn drop_short_sessions(&self) -> Result<()> {
        if !self.column_exists("sessions", "start")? || !self.column_exists("sessions", "end")? {
            return Ok(());
        }
        self.conn.execute(
            "DELETE FROM sessions
             WHERE end IS NOT NULL
               AND CAST(strftime('%s', end) AS INTEGER)
                 - CAST(strftime('%s', start) AS INTEGER) < ?1",
            params![Session::MIN_SECONDS],
        )?;
        Ok(())
    }

    /// The two seeded tags; `INSERT OR IGNORE` keeps a user's recolouring.
    pub(super) fn seed_tags(&self) -> Result<()> {
        for tag in Tag::defaults() {
            self.conn.execute(
                "INSERT OR IGNORE INTO tags (name, color, description) VALUES (?1, ?2, ?3)",
                params![tag.name, tag.color, tag.description],
            )?;
        }
        Ok(())
    }

    /// Indexes for lookups that would scan whole tables (`sessions` by `task_id` is walked once
    /// per task in a report; `start` rides along for range and order). Failures are swallowed: an
    /// index is only an optimisation and may name columns an old database lacks yet; it appears on
    /// the first run the schema can take it.
    pub(super) fn create_indexes(&self) {
        const INDEXES: [&str; 5] = [
            "CREATE INDEX IF NOT EXISTS idx_sessions_task_start
                ON sessions(task_id, start);",
            "CREATE INDEX IF NOT EXISTS idx_projects_organization
                ON projects(organization_id);",
            "CREATE INDEX IF NOT EXISTS idx_projects_board
                ON projects(board_id);",
            // Every tmux hook resolves its session this way.
            "CREATE INDEX IF NOT EXISTS idx_session_configs_tmux
                ON session_configs(tmux_session_name);",
            // `task_tags`' primary key leads with `task_id`, so it can't
            // answer "which tasks carry tag X" -- the priority lookup.
            "CREATE INDEX IF NOT EXISTS idx_task_tags_tag
                ON task_tags(tag_id);",
        ];
        for sql in INDEXES {
            let _ = self.conn.execute_batch(sql);
        }
    }

    /// Columns added after a table's creation, each guarded on being absent (`CREATE TABLE IF NOT
    /// EXISTS` won't add them). `organization_id` and `board_id` are `ON DELETE SET NULL`, not
    /// `CASCADE`: groups are containers, so deleting one must not take its projects, tasks and
    /// sessions with it.
    pub(super) fn add_missing_columns(&self) -> Result<()> {
        const ADDED: [(&str, &str, &str); 17] = [
            ("tasks", "matrix_placed", "INTEGER NOT NULL DEFAULT 0"),
            ("tasks", "start_time", "TEXT"),
            ("tasks", "duration", "INTEGER"),
            (
                "projects",
                "organization_id",
                "INTEGER REFERENCES organizations(id) ON DELETE SET NULL",
            ),
            ("tasks", "branch_prefix", "TEXT NOT NULL DEFAULT ''"),
            ("projects", "github_project", "TEXT NOT NULL DEFAULT ''"),
            (
                "organizations",
                "github_project",
                "TEXT NOT NULL DEFAULT ''",
            ),
            ("projects", "default_branch", "TEXT NOT NULL DEFAULT 'main'"),
            (
                "organizations",
                "default_branch",
                "TEXT NOT NULL DEFAULT 'main'",
            ),
            (
                "projects",
                "board_id",
                "INTEGER REFERENCES boards(id) ON DELETE SET NULL",
            ),
            ("projects", "notes_path", "TEXT NOT NULL DEFAULT ''"),
            ("organizations", "notes_path", "TEXT NOT NULL DEFAULT ''"),
            ("organizations", "platform_url", "TEXT NOT NULL DEFAULT ''"),
            (
                "organizations",
                "platform_project",
                "TEXT NOT NULL DEFAULT ''",
            ),
            (
                "organizations",
                "platform_activity",
                "TEXT NOT NULL DEFAULT ''",
            ),
            ("projects", "agent_commands", "TEXT NOT NULL DEFAULT ''"),
            ("boards", "retro_grace", "TEXT NOT NULL DEFAULT 'day'"),
        ];
        for (table, column, decl) in ADDED {
            if !self.column_exists(table, column)? {
                self.conn
                    .execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl};"))?;
            }
        }
        Ok(())
    }

    pub(super) fn column_exists(&self, table: &str, column: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"),
                params![column],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// One-time rename `sessions` -> `session_configs`, `records` -> `sessions`, each guarded on its
    /// target not existing. Order matters: the old `sessions` moves aside first, freeing the name.
    pub(super) fn rename_legacy_tables(&self) -> Result<()> {
        if self.table_exists("sessions")? && !self.table_exists("session_configs")? {
            self.conn
                .execute_batch("ALTER TABLE sessions RENAME TO session_configs;")?;
        }
        if self.table_exists("records")? && !self.table_exists("sessions")? {
            self.conn
                .execute_batch("ALTER TABLE records RENAME TO sessions;")?;
        }
        Ok(())
    }

    pub(super) fn table_exists(&self, name: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
                params![name],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}
