use super::*;
use crate::fixtures::{self, board, day, db, dt};
use crate::models::Settings;
use crate::models::{Duration, Organization};

/// Re-runs every migration, as on a pre-versioning database.
fn remigrate(db: &Db) -> Result<()> {
    db.conn.execute_batch("PRAGMA user_version = 0")?;
    db.migrate()
}

#[test]
fn concurrent_opens_migrate_once_without_failing() {
    let path = std::env::temp_dir().join(format!(
        "iter-migrate-race-{}-{:?}.db",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_file(&path);
    let opens: Vec<_> = (0..4)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || Db::open(&path).map(|db| db.user_version()))
        })
        .collect();
    for open in opens {
        let version = open
            .join()
            .expect("no panic")
            .expect("opens")
            .expect("reads");
        assert_eq!(version, Db::MIGRATIONS.len());
    }
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}

fn project(name: &str) -> Project {
    Project {
        description: "notes".to_string(),
        github: true,
        tmux: false,
        branch_template: "fix/{task}".to_string(),
        github_project: "Roadmap".to_string(),
        notes_path: "/tmp/notes".to_string(),
        ..fixtures::project(name)
    }
}

fn insert_project(db: &Db, name: &str) -> i64 {
    db.insert(&project(name)).expect("project inserts")
}

fn insert_task(db: &Db, project_id: i64, name: &str) -> i64 {
    let task = Task {
        description: "task notes".to_string(),
        github_issue: Some(7),
        status: TaskStatus::Wip,
        branch_prefix: "fix/".to_string(),
        ..fixtures::task(project_id, name)
    };
    db.insert(&task).expect("task inserts")
}

#[test]
fn migrating_moves_the_flag_columns_onto_the_builtin_tags() {
    let db = db();
    let project = insert_project(&db, "p");
    let (both, urgent, neither) = (
        insert_task(&db, project, "both"),
        insert_task(&db, project, "urgent"),
        insert_task(&db, project, "neither"),
    );
    db.conn
        .execute_batch(&format!(
            "ALTER TABLE tasks ADD COLUMN urgency INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE tasks ADD COLUMN importance INTEGER NOT NULL DEFAULT 0;
             UPDATE tasks SET urgency = 1 WHERE id IN ({both}, {urgent});
             UPDATE tasks SET importance = 1 WHERE id = {both};"
        ))
        .expect("legacy columns");

    remigrate(&db).expect("migrates");

    assert!(!db.column_exists("tasks", "urgency").expect("check"));
    assert!(!db.column_exists("tasks", "importance").expect("check"));
    let of = |id| {
        let tags = db.tags_for_task(id).expect("tags");
        let has = |name| tags.iter().any(|t| t.name == name);
        Priority {
            urgent: has(URGENT_TAG),
            important: has(IMPORTANT_TAG),
        }
    };
    assert_eq!(
        of(both),
        Priority {
            urgent: true,
            important: true
        }
    );
    assert_eq!(
        of(urgent),
        Priority {
            urgent: true,
            important: false
        }
    );
    assert_eq!(of(neither), Priority::default());
}

#[test]
fn set_priority_toggles_only_the_builtin_tags() {
    let db = db();
    let work = db.insert(&board("work")).expect("board");
    let project = insert_project(&db, "p");
    db.set_projects::<Board>(work, &[project]).expect("roster");
    let task = insert_task(&db, project, "t");
    let other = db
        .insert(&Tag {
            name: "home".to_string(),
            ..Tag::template()
        })
        .expect("tag");
    db.set_task_tags(task, &[other]).expect("tags");

    let flags = Priority {
        urgent: true,
        important: false,
    };
    db.set_priority(task, flags).expect("set");
    let cards = db.cards(work).expect("cards");
    assert_eq!(
        (cards[0].label.as_str(), cards[0].priority),
        (format!("p/t #{task}").as_str(), flags)
    );

    db.set_priority(task, Priority::default()).expect("clear");
    let names: Vec<String> = db
        .tags_for_task(task)
        .expect("tags")
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["home"]);
}

#[test]
fn a_placement_stores_the_task_and_its_flags() {
    let db = db();
    let work = db.insert(&board("work")).expect("board");
    let project = insert_project(&db, "p");
    db.set_projects::<Board>(work, &[project]).expect("roster");
    let id = insert_task(&db, project, "t");
    let mut task = db.get::<Task>(id).expect("get").expect("task");
    task.matrix_placed = true;
    let flags = Priority {
        urgent: true,
        important: true,
    };
    db.update_placed(id, &task, Some(flags)).expect("place");
    let card = db.cards(work).expect("cards").remove(0);
    assert_eq!(card.priority, flags);
    assert!(card.task.matrix_placed);
    task.matrix_placed = false;
    db.update_placed(id, &task, None).expect("unplace");
    let card = db.cards(work).expect("cards").remove(0);
    assert_eq!(card.priority, flags, "flags untouched");
    assert!(!card.task.matrix_placed);
}

#[test]
fn unfinished_cards_leave_out_done_tasks() {
    let db = db();
    let work = db.insert(&board("work")).expect("board");
    let project = insert_project(&db, "p");
    db.set_projects::<Board>(work, &[project]).expect("roster");
    let open = insert_task(&db, project, "open");
    let done = insert_task(&db, project, "done");
    let mut finished = db.get::<Task>(done).expect("get").expect("exists");
    finished.status = TaskStatus::Done;
    db.update(done, &finished).expect("update");
    let urgent = Priority {
        urgent: true,
        important: false,
    };
    db.set_priority(open, urgent).expect("flag");
    db.set_priority(done, urgent).expect("flag");

    let cards = db.cards_unfinished(work).expect("cards");
    assert_eq!(
        cards.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        [format!("p/open #{open}")]
    );
    assert_eq!(cards[0].priority, urgent);
    let all = db.cards(work).expect("cards");
    assert_eq!(all.len(), 2);
    assert!(
        db.priorities_of::<Board>(work, false)
            .expect("map")
            .contains_key(&done)
    );

    assert_eq!(
        db.priority_colors().expect("seeded"),
        ("#facc15".to_string(), "#3b82f6".to_string())
    );
}

/// A step that would fail if re-run shows it was skipped.
#[test]
fn an_up_to_date_database_skips_every_migration() {
    let db = db();
    let version: i64 = db
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, Db::MIGRATIONS.len() as i64);

    db.conn.execute_batch("DROP TABLE boards").expect("drop");
    db.migrate().expect("nothing to do");
    assert!(!db.table_exists("boards").expect("check"));
    remigrate(&db).expect("from scratch");
    assert!(db.table_exists("boards").expect("check"));
}

/// Half-open upper bound: 00:00:00 on `from` and 23:59:59 on `to` are in; the next day's first instant is out.
#[test]
fn a_range_query_includes_both_boundary_days_whole() {
    let db = db();
    let project = insert_project(&db, "proj");
    let task = insert_task(&db, project, "t");
    for start in [
        "2025-03-02 23:59:59", // day before `from` -- out
        "2025-03-03 00:00:00", // first instant of `from` -- in
        "2025-03-04 12:00:00", // inside -- in
        "2025-03-05 23:59:59", // last instant of `to` -- in
        "2025-03-06 00:00:00", // first instant after `to` -- out
    ] {
        let session = fixtures::session(task, dt(&start[..16]), None);
        db.insert(&session).expect("session inserts");
    }

    let starts: Vec<String> = db
        .sessions_for_task_in_range(task, Some(day("2025-03-03")), day("2025-03-05"))
        .expect("range query")
        .iter()
        .map(|s| s.start.to_string())
        .collect();
    assert_eq!(
        starts,
        vec![
            "2025-03-03 00:00:00".to_string(),
            "2025-03-04 12:00:00".to_string(),
            "2025-03-05 23:59:00".to_string(),
        ]
    );
}

#[test]
fn a_malformed_stored_timestamp_is_an_error_not_a_panic() {
    let db = db();
    let project = insert_project(&db, "proj");
    let task = insert_task(&db, project, "t");
    let session = fixtures::session(task, dt("2025-03-04 12:00"), None);
    db.insert(&session).expect("session inserts");
    db.conn
        .execute(
            "UPDATE sessions SET start = 'not a date' WHERE task_id = ?1",
            params![task],
        )
        .expect("corrupts the stored start");

    let error = db
        .sessions_for_task(task)
        .expect_err("a malformed start is an error");
    let message = error.to_string();
    assert!(
        message.contains("bad datetime 'not a date' in column 'start'"),
        "{message}"
    );

    let projects = db.list::<Project>().expect("other reads still work");
    assert_eq!(projects.len(), 1);
}

#[test]
fn an_open_start_reaches_back_past_any_stored_session() {
    let db = db();
    let project = insert_project(&db, "proj");
    let task = insert_task(&db, project, "t");
    let session = fixtures::session(task, dt("1970-01-02 03:04"), None);
    db.insert(&session).expect("session inserts");

    assert_eq!(
        db.sessions_for_task_in_range(task, None, day("2025-03-05"))
            .expect("range query")
            .len(),
        1
    );
}

#[test]
fn a_project_range_query_spans_its_tasks_in_time_order() {
    let db = db();
    let project = insert_project(&db, "proj");
    let other = insert_project(&db, "other");
    let a = insert_task(&db, project, "a");
    let b = insert_task(&db, project, "b");
    let elsewhere = insert_task(&db, other, "c");
    for (task, start) in [
        (b, "2025-03-04 09:00"),
        (a, "2025-03-03 09:00"),
        (elsewhere, "2025-03-03 10:00"), // another project -- excluded
        (a, "2025-03-09 09:00"),         // outside the range -- excluded
    ] {
        let session = fixtures::session(task, dt(start), None);
        db.insert(&session).expect("session inserts");
    }

    let found = db
        .sessions_for_projects_in_range(&[project], Some(day("2025-03-03")), day("2025-03-05"))
        .expect("range query");
    assert_eq!(
        found
            .iter()
            .map(|s| (s.task_id, s.start.to_string()))
            .collect::<Vec<_>>(),
        vec![
            (a, "2025-03-03 09:00:00".to_string()),
            (b, "2025-03-04 09:00:00".to_string()),
        ]
    );
}

#[test]
fn generated_statements_match_the_table_declaration() {
    assert_eq!(
        select_sql::<Session>("WHERE task_id = ?1"),
        "SELECT id, task_id, start, end, message FROM sessions WHERE task_id = ?1"
    );
    assert_eq!(
        insert_sql::<Session>(),
        "INSERT INTO sessions (task_id, start, end, message) VALUES (?1, ?2, ?3, ?4)"
    );
    assert_eq!(
        update_sql::<Session>(),
        "UPDATE sessions SET task_id = ?1, start = ?2, end = ?3, message = ?4 WHERE id = ?5"
    );
    assert_eq!(
        delete_sql::<Session>(),
        "DELETE FROM sessions WHERE id = ?1"
    );
}

#[test]
fn organization_statements_carry_the_downstream_defaults() {
    assert_eq!(
        insert_sql::<Organization>(),
        "INSERT INTO organizations (name, description, github, tmux, auto_branch, \
         branch_template, default_branch, github_project, notes_path, platform_url, \
         platform_project, platform_activity) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
    );
    assert_eq!(
        select_sql::<Organization>("WHERE name = ?1"),
        "SELECT id, name, description, github, tmux, auto_branch, branch_template, \
         default_branch, github_project, notes_path, platform_url, platform_project, \
         platform_activity FROM organizations WHERE name = ?1"
    );
}

/// Every declared column must exist in the migrated schema: the derive adds a column per field,
/// so a missing `migrate` change would otherwise surface as a runtime "no such column".
#[test]
fn every_declared_column_exists_in_the_migrated_schema() {
    let db = db();

    fn columns_of(db: &Db, table: &str) -> Vec<String> {
        let mut stmt = db
            .conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .expect("table_info prepares");
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("table_info runs")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("table_info rows read");
        assert!(!names.is_empty(), "table `{table}` does not exist");
        names
    }

    fn check<T: Table>(db: &Db) {
        let actual = columns_of(db, T::NAME);
        assert!(
            actual.iter().any(|c| c == "id"),
            "table `{}` has no `id` column, but every row is read as `id` first",
            T::NAME
        );
        for column in T::COLUMNS {
            assert!(
                actual.iter().any(|c| c == column),
                "`{}` declares column `{column}`, which the schema doesn't have (got {actual:?})",
                T::NAME
            );
        }
    }

    check::<Organization>(&db);
    check::<Project>(&db);
    check::<Task>(&db);
    check::<SessionConfig>(&db);
    check::<Session>(&db);
    check::<Push>(&db);
}

/// Guards hand-written `Table` impls: values bound must equal columns declared.
#[test]
fn every_table_binds_one_value_per_column() {
    fn check<T: Table>(item: &T) {
        assert_eq!(
            item.values().expect("binds").len(),
            T::COLUMNS.len(),
            "{} binds a different number of values than it declares columns",
            T::NAME
        );
    }
    check(&project("alpha"));
    check(&Organization::template(&Settings::default()));
    check(&fixtures::task(1, "t"));
    check(&SessionConfig {
        id: None,
        task_id: 1,
        tmux_session_name: None,
        github_branch: None,
        worktree_path: None,
    });
    check(&fixtures::session(1, dt("2026-09-01 09:00"), None));
}

#[test]
fn project_round_trips_every_field() {
    let db = db();
    let id = insert_project(&db, "alpha");
    let loaded = db
        .get::<Project>(id)
        .expect("get succeeds")
        .expect("the row just inserted exists");

    assert_eq!(loaded.id, Some(id));
    assert_eq!(loaded.name, "alpha");
    assert_eq!(loaded.description, "notes");
    assert_eq!(loaded.base_path, "/tmp/alpha");
    // The bools matter most: they cross a bool -> INTEGER -> bool round
    // trip, and `tmux` is deliberately the non-default `false` here.
    assert!(loaded.github);
    assert!(!loaded.tmux);
    assert!(loaded.auto_branch);
    assert_eq!(loaded.branch_template, "fix/{task}");
    assert_eq!(loaded.github_project, "Roadmap");
}

/// Databases carry columns this build dropped (`projects.auto_issue`); explicit column names
/// mean an extra defaulted column is simply not written.
#[test]
fn an_unknown_extra_column_does_not_break_writes() {
    let db = db();
    db.conn
        .execute_batch(
            "DROP TABLE projects;
             CREATE TABLE projects (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                organization_id INTEGER REFERENCES organizations(id) ON DELETE SET NULL,
                board_id        INTEGER REFERENCES boards(id) ON DELETE SET NULL,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT '',
                base_path       TEXT NOT NULL,
                github          INTEGER NOT NULL DEFAULT 0,
                tmux            INTEGER NOT NULL DEFAULT 1,
                auto_branch     INTEGER NOT NULL DEFAULT 1,
                branch_template TEXT NOT NULL DEFAULT 'feat/{task}',
                default_branch  TEXT NOT NULL DEFAULT 'main',
                github_project  TEXT NOT NULL DEFAULT '',
                notes_path      TEXT NOT NULL DEFAULT '',
                agent_commands  TEXT NOT NULL DEFAULT '',
                auto_issue      INTEGER NOT NULL DEFAULT 0
             );",
        )
        .expect("drifted schema is created");

    let id = insert_project(&db, "alpha");
    db.update(id, &project("renamed")).expect("update succeeds");

    let loaded = db
        .get::<Project>(id)
        .expect("get succeeds")
        .expect("the row exists");
    assert_eq!(loaded.name, "renamed");
}

/// The mirror: a database missing a declared column (`branch_prefix`) needs `migrate` to add it.
#[test]
fn a_pre_existing_tasks_table_gains_the_branch_prefix_column() {
    let db = db();
    db.conn
        .execute_batch(
            "DROP TABLE tasks;
             CREATE TABLE tasks (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id   INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                name         TEXT NOT NULL,
                description  TEXT NOT NULL DEFAULT '',
                github_issue INTEGER,
                status       TEXT NOT NULL DEFAULT 'queue',
                UNIQUE (project_id, name)
             );",
        )
        .expect("the old schema is created");
    remigrate(&db).expect("migrating adds the column");

    let project_id = insert_project(&db, "alpha");
    let id = insert_task(&db, project_id, "build it");
    let loaded = db
        .get::<Task>(id)
        .expect("get succeeds")
        .expect("the row just inserted exists");
    assert_eq!(loaded.branch_prefix, "fix/");
}

/// `github_project` and `default_branch` must gain their column on both `projects` and `organizations`.
#[test]
fn pre_existing_tables_gain_the_columns_added_since() {
    let db = db();
    db.conn
        .execute_batch(
            "DROP TABLE projects;
             DROP TABLE organizations;
             CREATE TABLE organizations (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT '',
                github          INTEGER NOT NULL DEFAULT 0,
                tmux            INTEGER NOT NULL DEFAULT 1,
                auto_branch     INTEGER NOT NULL DEFAULT 1,
                branch_template TEXT NOT NULL DEFAULT 'feat/{task}'
             );
             CREATE TABLE projects (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                organization_id INTEGER REFERENCES organizations(id) ON DELETE SET NULL,
                board_id        INTEGER REFERENCES boards(id) ON DELETE SET NULL,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT '',
                base_path       TEXT NOT NULL,
                github          INTEGER NOT NULL DEFAULT 0,
                tmux            INTEGER NOT NULL DEFAULT 1,
                auto_branch     INTEGER NOT NULL DEFAULT 1,
                branch_template TEXT NOT NULL DEFAULT 'feat/{task}'
             );",
        )
        .expect("the old schema is created");
    remigrate(&db).expect("migrating adds the columns");

    let id = insert_project(&db, "alpha");
    let loaded = db
        .get::<Project>(id)
        .expect("get succeeds")
        .expect("the row just inserted exists");
    assert_eq!(loaded.github_project, "Roadmap");
    assert_eq!(loaded.default_branch, "main");

    let organization_id = insert_organization(&db, "acme");
    let loaded = db
        .get::<Organization>(organization_id)
        .expect("get succeeds")
        .expect("the row just inserted exists");
    assert_eq!(loaded.github_project, "Acme Roadmap");
    assert_eq!(loaded.default_branch, "dev");
    assert_eq!(loaded.platform_url, "");
    assert_eq!(loaded.platform_project, "");
    assert_eq!(loaded.platform_activity, "");
}

/// R1 of task 245: a `projects` table from before `agent_commands` gains the column; the
/// commands a project's agents may run come back in their order, and an old row has none.
#[test]
fn a_pre_existing_projects_table_gains_the_agent_commands() {
    let db = db();
    db.conn
        .execute_batch(
            "DROP TABLE projects;
             CREATE TABLE projects (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                organization_id INTEGER REFERENCES organizations(id) ON DELETE SET NULL,
                board_id        INTEGER REFERENCES boards(id) ON DELETE SET NULL,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT '',
                base_path       TEXT NOT NULL,
                github          INTEGER NOT NULL DEFAULT 0,
                tmux            INTEGER NOT NULL DEFAULT 1,
                auto_branch     INTEGER NOT NULL DEFAULT 1,
                branch_template TEXT NOT NULL DEFAULT 'feat/{task}',
                default_branch  TEXT NOT NULL DEFAULT 'main',
                github_project  TEXT NOT NULL DEFAULT '',
                notes_path      TEXT NOT NULL DEFAULT ''
             );
             INSERT INTO projects (name, base_path) VALUES ('old', '/tmp/old');",
        )
        .expect("the old schema is created");
    remigrate(&db).expect("migrating adds the column");

    let old: Project = db.find_by_name("old").expect("reads").expect("the old row");
    assert!(old.agent_commands.is_empty(), "{:?}", old.agent_commands);

    let id = db
        .insert(&Project {
            agent_commands: vec!["cargo test".into(), "npm run build".into()],
            ..project("alpha")
        })
        .expect("inserts");
    let loaded = db
        .get::<Project>(id)
        .expect("get succeeds")
        .expect("the row just inserted exists");
    assert_eq!(loaded.agent_commands, ["cargo test", "npm run build"]);
}

#[test]
fn project_update_rewrites_every_column() {
    let db = db();
    let id = insert_project(&db, "alpha");

    let mut changed = project("renamed");
    changed.github = false;
    changed.tmux = true;
    changed.auto_branch = false;
    changed.branch_template = "chore/{task}".to_string();
    db.update(id, &changed).expect("update succeeds");

    let loaded = db
        .get::<Project>(id)
        .expect("get succeeds")
        .expect("the updated row exists");
    assert_eq!(loaded.name, "renamed");
    assert!(!loaded.github);
    assert!(loaded.tmux);
    assert!(!loaded.auto_branch);
    assert_eq!(loaded.branch_template, "chore/{task}");
}

#[test]
fn project_list_is_ordered_by_name() {
    let db = db();
    insert_project(&db, "charlie");
    insert_project(&db, "alpha");
    insert_project(&db, "bravo");

    let names: Vec<String> = db
        .list::<Project>()
        .expect("list succeeds")
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["alpha", "bravo", "charlie"]);
}

#[test]
fn find_project_by_name_matches_and_misses() {
    let db = db();
    insert_project(&db, "alpha");
    assert!(
        db.find_by_name::<Project>("alpha")
            .expect("lookup succeeds")
            .is_some()
    );
    assert!(
        db.find_by_name::<Project>("nope")
            .expect("lookup succeeds")
            .is_none()
    );
}

#[test]
fn task_round_trips_and_is_found_by_project_and_name() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let task_id = insert_task(&db, project_id, "build it");

    let found = db
        .tasks_titled(project_id, "build it")
        .expect("lookup succeeds")
        .pop()
        .expect("the task just inserted exists");
    assert_eq!(found.id, Some(task_id));
    assert_eq!(found.project_id, project_id);
    assert_eq!(found.description, "task notes");
    assert_eq!(found.github_issue, Some(7));
    assert_eq!(found.status, TaskStatus::Wip);
    assert_eq!(found.branch_prefix, "fix/");
}

#[test]
fn task_github_issue_round_trips_as_null_when_absent() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let task = fixtures::task(project_id, "no issue");
    let id = db.insert(&task).expect("task inserts");
    let loaded = db
        .get::<Task>(id)
        .expect("get succeeds")
        .expect("the row just inserted exists");
    assert_eq!(loaded.github_issue, None);
    assert_eq!(loaded.status, TaskStatus::Queue);
}

#[test]
fn deleting_a_project_cascades_to_its_tasks() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    insert_task(&db, project_id, "build it");

    db.delete::<Project>(project_id).expect("delete succeeds");
    assert!(
        db.tasks_for_project(project_id)
            .expect("lookup succeeds")
            .is_empty()
    );
}

#[test]
fn a_task_with_a_session_cannot_move_to_another_project() {
    let db = db();
    let (a, b) = (insert_project(&db, "alpha"), insert_project(&db, "beta"));
    let (from, to) = (
        db.get::<Project>(a).unwrap().unwrap(),
        db.get::<Project>(b).unwrap().unwrap(),
    );
    let task_id = insert_task(&db, a, "build it");
    let mut task = db.get::<Task>(task_id).unwrap().unwrap();

    db.move_task(task_id, &mut task, &from, &from)
        .expect("staying is fine");
    assert_eq!(task.project_id, a);
    db.move_task(task_id, &mut task, &from, &to)
        .expect("no session: it moves");
    assert_eq!(task.project_id, b);

    task.project_id = a;
    db.insert(&SessionConfig {
        id: None,
        task_id,
        tmux_session_name: None,
        github_branch: None,
        worktree_path: None,
    })
    .expect("config inserts");
    let err = db.move_task(task_id, &mut task, &from, &to).unwrap_err();
    assert!(
        matches!(&err, IterError::TaskHasSession(n) if *n == format!("alpha/build it #{task_id}"))
    );
    assert_eq!(task.project_id, a, "a refused move leaves the task alone");
    db.move_task(task_id, &mut task, &from, &from)
        .expect("a session does not stop staying");
}

/// The target project may already hold a task of that title.
#[test]
fn a_task_moves_into_a_project_that_has_a_task_of_its_title() {
    let db = db();
    let (a, b) = (insert_project(&db, "alpha"), insert_project(&db, "beta"));
    let (from, to) = (
        db.get::<Project>(a).unwrap().unwrap(),
        db.get::<Project>(b).unwrap().unwrap(),
    );
    let task_id = insert_task(&db, a, "build it");
    insert_task(&db, b, "build it");
    let mut task = db.get::<Task>(task_id).unwrap().unwrap();
    db.move_task(task_id, &mut task, &from, &to)
        .expect("an equal title in the target is fine");
    assert_eq!(task.project_id, b);
    db.update(task_id, &task).expect("and so is writing it");
}

#[test]
fn session_config_round_trips_its_optional_columns() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let task_id = insert_task(&db, project_id, "build it");

    let config = SessionConfig {
        id: None,
        task_id,
        tmux_session_name: Some("alpha/build-it".to_string()),
        github_branch: None,
        worktree_path: Some("/tmp/wt".to_string()),
    };
    db.insert(&config).expect("config inserts");

    let by_task = db
        .find_session_config_by_task(task_id)
        .expect("lookup succeeds")
        .expect("the config just inserted exists");
    assert_eq!(by_task.tmux_session_name.as_deref(), Some("alpha/build-it"));
    assert_eq!(by_task.github_branch, None);
    assert_eq!(by_task.worktree_path.as_deref(), Some("/tmp/wt"));

    let by_name = db
        .find_session_config_by_tmux_name("alpha/build-it")
        .expect("lookup succeeds")
        .expect("the config is findable by its tmux name");
    assert_eq!(by_name.id, by_task.id);
}

#[test]
fn open_session_is_the_one_without_an_end() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let task_id = insert_task(&db, project_id, "build it");

    let closed = Session {
        message: Some("did a thing".to_string()),
        ..fixtures::session(
            task_id,
            dt("2026-09-01 09:00"),
            Some(dt("2026-09-01 10:00")),
        )
    };
    let open = fixtures::session(task_id, dt("2026-09-01 11:00"), None);
    db.insert(&closed).expect("closed session inserts");
    let open_id = db.insert(&open).expect("open session inserts");

    let found = db
        .open_session_for_task(task_id)
        .expect("lookup succeeds")
        .expect("there is an open session");
    assert_eq!(found.id, Some(open_id));
    assert!(found.is_ongoing());
    assert_eq!(found.start, dt("2026-09-01 11:00"));
}

#[test]
fn short_closed_sessions_are_dropped_by_the_migration() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let task_id = insert_task(&db, project_id, "build it");
    let at = |h, m, s| day("2026-09-01").and_hms_opt(h, m, s).expect("valid time");
    let session = |start, end| fixtures::session(task_id, start, end);
    db.insert(&session(at(9, 0, 0), Some(at(9, 0, 59))))
        .expect("59s");
    db.insert(&session(at(10, 0, 0), Some(at(10, 0, 0))))
        .expect("0s");
    let minute = db
        .insert(&session(at(11, 0, 0), Some(at(11, 1, 0))))
        .expect("60s");
    let open = db.insert(&session(at(12, 0, 0), None)).expect("open");

    db.drop_short_sessions().expect("migration runs");

    let left: Vec<_> = db
        .sessions_for_task(task_id)
        .expect("lookup")
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(left, [Some(minute), Some(open)]);
}

#[test]
fn closing_a_session_persists_its_end_and_message() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let task_id = insert_task(&db, project_id, "build it");

    let session = fixtures::session(task_id, dt("2026-09-01 09:00"), None);
    let id = db.insert(&session).expect("session inserts");

    let mut closed = session;
    closed.end = Some(dt("2026-09-01 10:30"));
    closed.message = Some("wrapped up".to_string());
    db.update(id, &closed).expect("update succeeds");

    let loaded = db
        .get::<Session>(id)
        .expect("get succeeds")
        .expect("the updated row exists");
    assert_eq!(loaded.end, Some(dt("2026-09-01 10:30")));
    assert_eq!(loaded.message.as_deref(), Some("wrapped up"));
    assert!(
        db.open_session_for_task(task_id)
            .expect("lookup succeeds")
            .is_none()
    );
}

#[test]
fn a_projects_sessions_are_its_own_tasks_and_no_others() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let one = insert_task(&db, project_id, "one");
    let two = insert_task(&db, project_id, "two");

    // A second project's session must not leak into the union.
    let other_project = insert_project(&db, "beta");
    let other_task = insert_task(&db, other_project, "elsewhere");

    for task_id in [one, two, other_task] {
        let (start, end) = (dt("2026-09-01 09:00"), dt("2026-09-01 10:00"));
        fixtures::add_session(&db, task_id, start, Some(end));
    }

    let mut task_ids: Vec<i64> = db
        .tasks_for_project(project_id)
        .expect("lookup succeeds")
        .into_iter()
        .flat_map(|t| {
            db.sessions_for_task(t.id.expect("an inserted task has an id"))
                .expect("lookup succeeds")
        })
        .map(|s| s.task_id)
        .collect();
    task_ids.sort_unstable();
    assert_eq!(task_ids, [one, two]);

    assert_eq!(db.sessions_for_task(one).expect("lookup succeeds").len(), 1);
}

fn insert_organization(db: &Db, name: &str) -> i64 {
    let mut organization = Organization::template(&Settings::default());
    organization.name = name.to_string();
    organization.github = true;
    organization.tmux = false;
    organization.branch_template = "chore/{task}".to_string();
    organization.github_project = "Acme Roadmap".to_string();
    organization.default_branch = "dev".to_string();
    db.insert(&organization).expect("organization inserts")
}

#[test]
fn organization_round_trips_its_downstream_defaults() {
    let db = db();
    let id = insert_organization(&db, "acme");
    let loaded = db
        .get::<Organization>(id)
        .expect("get succeeds")
        .expect("the row just inserted exists");
    assert_eq!(loaded.name, "acme");
    assert!(loaded.github);
    assert!(!loaded.tmux);
    assert!(loaded.auto_branch);
    assert_eq!(loaded.branch_template, "chore/{task}");
    assert_eq!(loaded.github_project, "Acme Roadmap");
}

#[test]
fn setting_an_organizations_projects_moves_them_in_and_out() {
    let db = db();
    let acme = insert_organization(&db, "acme");
    let other = insert_organization(&db, "other");
    let kept = insert_project(&db, "kept");
    let dropped = insert_project(&db, "dropped");
    let stolen = insert_project(&db, "stolen");
    let bystander = insert_project(&db, "bystander");
    db.set_projects::<Organization>(acme, &[kept, dropped])
        .unwrap();
    db.set_projects::<Organization>(other, &[stolen, bystander])
        .unwrap();

    db.set_projects::<Organization>(acme, &[kept, stolen])
        .unwrap();

    let names = |org| -> Vec<String> {
        db.projects_in::<Organization>(org)
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect()
    };
    assert_eq!(names(acme), ["kept", "stolen"]);
    assert_eq!(names(other), ["bystander"]);
    assert_eq!(
        db.get::<Project>(dropped).unwrap().unwrap().organization_id,
        None
    );
}

#[test]
fn a_project_may_belong_to_an_organization_or_to_none() {
    let db = db();
    let organization = insert_organization(&db, "acme");

    let mut member = project("member");
    member.organization_id = Some(organization);
    let member_id = db.insert(&member).expect("project inserts");
    let loner_id = insert_project(&db, "loner");

    assert_eq!(
        db.get::<Project>(member_id)
            .expect("get succeeds")
            .expect("row exists")
            .organization_id,
        Some(organization)
    );
    assert_eq!(
        db.get::<Project>(loner_id)
            .expect("get succeeds")
            .expect("row exists")
            .organization_id,
        None,
        "a project without an organization must round-trip as NULL"
    );

    let roster: Vec<String> = db
        .projects_in::<Organization>(organization)
        .expect("roster loads")
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(roster, ["member"], "only members are in the roster");
}

#[test]
fn org_of_finds_the_organization_and_propagates_database_errors() {
    let db = db();
    let organization = insert_organization(&db, "acme");
    let mut member = project("member");
    member.organization_id = Some(organization);
    let loner = project("loner");

    let found = db.org_of(&member).expect("lookup succeeds");
    assert_eq!(found.map(|o| o.name), Some("acme".to_string()));
    assert!(db.org_of(&loner).expect("lookup succeeds").is_none());

    db.conn
        .execute_batch("DROP TABLE organizations")
        .expect("drop");
    assert!(
        db.org_of(&member).is_err(),
        "a database error is not 'no organization'"
    );
    assert!(db.org_of(&loner).expect("no query needed").is_none());
}

/// Deleting an organization leaves its projects (and their tasks and sessions) intact.
#[test]
fn deleting_an_organization_keeps_its_projects() {
    let db = db();
    let organization = insert_organization(&db, "acme");
    let mut member = project("member");
    member.organization_id = Some(organization);
    let project_id = db.insert(&member).expect("project inserts");
    let task_id = insert_task(&db, project_id, "build it");

    db.delete::<Organization>(organization)
        .expect("delete succeeds");

    let loaded = db
        .get::<Project>(project_id)
        .expect("get succeeds")
        .expect("the project outlives its organization");
    assert_eq!(loaded.organization_id, None);
    assert_eq!(
        db.tasks_for_project(project_id)
            .expect("tasks load")
            .first()
            .map(|t| t.id),
        Some(Some(task_id)),
        "the project's tasks must survive too"
    );
}

/// A pre-organizations `projects` table gains `organization_id` (`CREATE TABLE IF NOT EXISTS` won't).
#[test]
fn an_older_database_gains_the_organization_column() {
    let db = db();
    db.conn
        .execute_batch(
            "DROP TABLE projects;
             CREATE TABLE projects (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                name            TEXT NOT NULL UNIQUE,
                description     TEXT NOT NULL DEFAULT '',
                base_path       TEXT NOT NULL,
                github          INTEGER NOT NULL DEFAULT 0,
                tmux            INTEGER NOT NULL DEFAULT 1,
                auto_branch     INTEGER NOT NULL DEFAULT 1,
                branch_template TEXT NOT NULL DEFAULT 'feat/{task}'
             );",
        )
        .expect("pre-organization schema is created");
    assert!(!db.column_exists("projects", "organization_id").unwrap());

    remigrate(&db).expect("migration succeeds");

    assert!(db.column_exists("projects", "organization_id").unwrap());
    // ...and the column is usable, defaulting to "no organization".
    let id = insert_project(&db, "legacy");
    assert_eq!(
        db.get::<Project>(id)
            .expect("get succeeds")
            .expect("row exists")
            .organization_id,
        None
    );
}

#[test]
fn a_fresh_database_migrates_without_legacy_tables() {
    let db = db();
    assert!(db.table_exists("projects").expect("check succeeds"));
    assert!(db.table_exists("tasks").expect("check succeeds"));
    assert!(db.table_exists("session_configs").expect("check succeeds"));
    assert!(db.table_exists("sessions").expect("check succeeds"));
    assert!(!db.table_exists("records").expect("check succeeds"));
}

#[test]
fn legacy_tables_are_renamed_in_the_right_order() {
    // Pre-rename schema: `sessions` held session_configs, `records` held sessions.
    let db = db();
    db.conn
        .execute_batch(
            "DROP TABLE sessions;
             DROP TABLE session_configs;
             CREATE TABLE sessions (id INTEGER PRIMARY KEY, task_id INTEGER);
             CREATE TABLE records (id INTEGER PRIMARY KEY, task_id INTEGER);",
        )
        .expect("legacy schema is created");

    remigrate(&db).expect("migration succeeds");

    assert!(db.table_exists("session_configs").expect("check succeeds"));
    assert!(db.table_exists("sessions").expect("check succeeds"));
    assert!(!db.table_exists("records").expect("check succeeds"));
}

#[test]
fn resolve_names_the_kind_it_could_not_find() {
    let db = db();
    insert_project(&db, "alpha");
    assert_eq!(db.resolve::<Project>("alpha").expect("found").name, "alpha");
    let missing = db.resolve::<Board>("nope").expect_err("no such board");
    assert_eq!(missing.to_string(), "no such board 'nope'");
}

#[test]
fn ids_by_name_is_all_or_nothing() {
    let db = db();
    let a = insert_project(&db, "a");
    let b = insert_project(&db, "b");
    let names = |ns: &[&str]| ns.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert_eq!(
        db.ids_by_name::<Project>(&names(&["b", "a"])).expect("ids"),
        [b, a]
    );
    assert!(db.ids_by_name::<Project>(&names(&["a", "typo"])).is_err());
    // Repeats collapse, and nothing is nothing.
    assert_eq!(
        db.ids_by_name::<Project>(&names(&["b", "a", "b"]))
            .expect("ids"),
        [b, a]
    );
    assert!(db.ids_by_name::<Project>(&[]).expect("none").is_empty());
    assert_eq!(
        db.ids_by_name::<Tag>(&names(&["Urgent"]))
            .expect("seeded")
            .len(),
        1
    );
}

#[test]
fn set_projects_touches_only_its_own_group_column() {
    let db = db();
    let work = db.insert(&board("work")).expect("insert board");
    let acme = insert_organization(&db, "acme");
    let (a, b) = (insert_project(&db, "a"), insert_project(&db, "b"));
    db.set_projects::<Organization>(acme, &[a, b])
        .expect("org roster");
    db.set_projects::<Board>(work, &[a]).expect("board roster");
    db.set_projects::<Board>(work, &[b]).expect("board roster");

    let names = |ps: Vec<Project>| ps.into_iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(names(db.projects_in::<Board>(work).expect("board")), ["b"]);
    assert_eq!(
        names(db.projects_in::<Organization>(acme).expect("org")),
        ["a", "b"]
    );
}

#[test]
fn save_group_writes_the_row_and_its_projects_together() {
    let db = db();
    let work = db.insert(&board("work")).expect("insert board");
    let home = db.insert(&board("home")).expect("insert board");
    let (a, b) = (insert_project(&db, "a"), insert_project(&db, "b"));
    db.set_projects::<Board>(work, &[a]).expect("roster");
    let mut renamed = db.get::<Board>(work).expect("get").expect("board");
    renamed.name = "job".into();
    db.save_group(work, &renamed, &[b]).expect("saved");
    let names = |ps: Vec<Project>| ps.into_iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(names(db.projects_in::<Board>(work).expect("work")), ["b"]);
    renamed.name = "home".into();
    assert!(matches!(
        db.save_group(work, &renamed, &[a]),
        Err(IterError::NameTaken { kind: "board" })
    ));
    assert_eq!(names(db.projects_in::<Board>(work).expect("work")), ["b"]);
    assert!(db.projects_in::<Board>(home).expect("home").is_empty());

    let acme = insert_organization(&db, "acme");
    let beta = insert_organization(&db, "beta");
    let mut org = db.get::<Organization>(acme).expect("get").expect("org");
    db.save_group(acme, &org, &[a, b]).expect("org saved");
    assert_eq!(
        names(db.projects_in::<Organization>(acme).expect("acme")),
        ["a", "b"]
    );
    org.name = "beta".into();
    assert!(db.save_group(acme, &org, &[a]).is_err());
    assert_eq!(
        names(db.projects_in::<Organization>(acme).expect("acme")),
        ["a", "b"]
    );
    assert!(
        db.projects_in::<Organization>(beta)
            .expect("beta")
            .is_empty()
    );
}

#[test]
fn assign_projects_moves_only_what_changes() {
    let db = db();
    let (work, home) = (
        db.insert(&board("work")).expect("board"),
        db.insert(&board("home")).expect("board"),
    );
    let (a, b, c) = (
        insert_project(&db, "a"),
        insert_project(&db, "b"),
        insert_project(&db, "c"),
    );
    db.set_projects::<Board>(work, &[a, b]).expect("roster");
    db.set_projects::<Board>(home, &[c]).expect("roster");
    db.set_projects::<Board>(work, &[b, c, c, 9999])
        .expect("moved");
    let names = |id| {
        db.projects_in::<Board>(id)
            .expect("in")
            .into_iter()
            .map(|p| p.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(work), ["b", "c"]);
    assert!(names(home).is_empty());
    db.set_projects::<Board>(work, &[]).expect("emptied");
    assert!(names(work).is_empty());

    let all: Vec<i64> = (0..1200)
        .map(|i| insert_project(&db, &format!("p{i}")))
        .collect();
    db.set_projects::<Board>(home, &all).expect("long roster");
    assert_eq!(names(home).len(), 1200);
}

#[test]
fn project_owners_lists_id_name_and_group() {
    let db = db();
    let work = db.insert(&board("work")).expect("board");
    let (b, a) = (insert_project(&db, "b"), insert_project(&db, "a"));
    db.set_projects::<Board>(work, &[b]).expect("roster");
    assert_eq!(
        db.project_owners::<Board>().expect("owners"),
        [(a, "a".to_string(), None), (b, "b".to_string(), Some(work))]
    );
}

#[test]
fn atomically_rolls_back_on_error() {
    let db = db();
    let out: Result<()> = db.atomically(|| {
        db.insert(&board("gone"))?;
        Err(IterError::CommandFailed("stop".into()))
    });
    assert!(out.is_err());
    assert!(db.list::<Board>().expect("list").is_empty());
}

#[test]
fn tasks_in_a_group_pair_each_task_with_its_project() {
    let db = db();
    let work = db.insert(&board("work")).expect("insert board");
    let (b, a, off) = (
        insert_project(&db, "b"),
        insert_project(&db, "a"),
        insert_project(&db, "off"),
    );
    db.set_projects::<Board>(work, &[a, b]).expect("roster");
    for (project, name) in [(b, "y"), (a, "z"), (a, "x"), (off, "w")] {
        insert_task(&db, project, name);
    }
    let got: Vec<(String, String)> = db
        .tasks_in::<Board>(work)
        .expect("query")
        .into_iter()
        .map(|(project, task)| (project, task.name))
        .collect();
    let want = [("a", "x"), ("a", "z"), ("b", "y")].map(|(p, t)| (p.to_string(), t.to_string()));
    assert_eq!(got, want);
    assert!(db.tasks_in::<Organization>(1).expect("query").is_empty());
}

#[test]
fn ids_by_name_handles_more_names_than_one_query_binds() {
    let db = db();
    let all: Vec<String> = (0..1200).map(|i| format!("p{i}")).collect();
    let ids: Vec<i64> = all.iter().map(|n| insert_project(&db, n)).collect();
    assert_eq!(db.ids_by_name::<Project>(&all).expect("ids"), ids);
    let mut typo = all.clone();
    typo.push("nope".into());
    assert!(db.ids_by_name::<Project>(&typo).is_err());
}

#[test]
fn save_task_writes_the_row_and_its_tags_together() {
    let db = db();
    let project = insert_project(&db, "a");
    let urgent = db.ids_by_name::<Tag>(&["Urgent".to_string()]).expect("tag");
    let mut task = Task::template(project, String::new(), TaskStatus::Queue);
    task.name = "x".into();
    let id = db.save_task(None, &task, &urgent).expect("create");
    assert_eq!(db.tags_for_task(id).expect("tags").len(), 1);
    task.name = "y".into();
    db.save_task(Some(id), &task, &[]).expect("edit");
    assert!(db.tags_for_task(id).expect("tags").is_empty());
    assert_eq!(db.get::<Task>(id).expect("get").expect("row").name, "y");
    task.name = "z".into();
    let bare = db.save_task(None, &task, &[]).expect("bare");
    assert!(db.tags_for_task(bare).expect("tags").is_empty());
    // A tag that does not exist is refused and leaves no task behind (titles may repeat now).
    let before = db.tasks_for_project(project).expect("rows").len();
    assert!(db.save_task(None, &task, &[9999]).is_err());
    assert_eq!(db.tasks_for_project(project).expect("rows").len(), before);
}

/// Task 174 R2: the one tag check the CLI and the web share refuses a nameless task before it
/// looks up a tag, then resolves the tags all or nothing.
#[test]
fn the_shared_tag_check_wants_a_name_then_known_tags() {
    let db = db();
    let project = insert_project(&db, "a");
    let typo = vec!["typo".to_string()];
    let mut task = Task::template(project, String::new(), TaskStatus::Queue);
    task.name = "  ".into();
    assert!(matches!(
        db.checked_tag_ids(&task, &typo),
        Err(IterError::EmptyName("task"))
    ));
    task.name = "x".into();
    assert!(matches!(
        db.checked_tag_ids(&task, &typo),
        Err(IterError::NotFound { kind: "tag", ref name }) if name == "typo"
    ));
    let urgent = vec!["Urgent".to_string()];
    assert_eq!(
        db.checked_tag_ids(&task, &urgent).expect("ids"),
        db.ids_by_name::<Tag>(&urgent).expect("ids")
    );
}

/// Task 174 R4: when the tag step of a save fails, neither the insert nor the update of the task
/// row is left behind.
#[test]
fn a_save_that_fails_at_its_tags_writes_nothing() {
    let db = db();
    let project = insert_project(&db, "a");
    let id = insert_task(&db, project, "kept");
    let urgent = db.ids_by_name::<Tag>(&["Urgent".to_string()]).expect("tag");
    db.fail_task_tag_writes();

    let mut task = db.get::<Task>(id).expect("get").expect("row");
    task.name = "changed".into();
    assert!(db.save_task(Some(id), &task, &urgent).is_err());
    assert_eq!(db.get::<Task>(id).expect("get").expect("row").name, "kept");

    task.id = None;
    task.name = "new".into();
    assert!(db.save_task(None, &task, &urgent).is_err());
    let names: Vec<String> = db
        .tasks_for_project(project)
        .expect("rows")
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["kept"]);
}

#[test]
fn a_project_counts_its_tasks_without_reading_them() {
    let db = db();
    let (a, b) = (insert_project(&db, "a"), insert_project(&db, "b"));
    assert_eq!(db.count_tasks_for_project(a).expect("count"), 0);
    for (project, name) in [(a, "x"), (a, "y"), (b, "z")] {
        insert_task(&db, project, name);
    }
    assert_eq!(db.count_tasks_for_project(a).expect("count"), 2);
    assert_eq!(db.tasks_for_project(a).expect("rows").len(), 2);
}

#[test]
fn a_taken_name_is_a_typed_error() {
    let db = db();
    let (a, b) = (insert_project(&db, "a"), insert_project(&db, "b"));
    assert!(matches!(
        db.insert(&project("a")),
        Err(IterError::NameTaken { kind: "project" })
    ));
    assert!(matches!(
        db.update(b, &project("a")),
        Err(IterError::NameTaken { kind: "project" })
    ));
    insert_task(&db, a, "t");
    insert_task(&db, b, "t");
    let mut same = Task::template(a, String::new(), TaskStatus::Queue);
    same.name = "t".into();
    // titles repeat; a task is told apart by its id
    let again = db.insert(&same).expect("an equal title is accepted");
    assert_ne!(again, db.insert(&same).expect("and again"));
}

#[test]
fn projects_in_a_board_are_only_the_projects_bound_to_it() {
    let db = db();
    let work = db.insert(&board("work")).expect("insert board");
    let home = db.insert(&board("home")).expect("insert board");
    let (a, b, c) = (
        insert_project(&db, "a"),
        insert_project(&db, "b"),
        insert_project(&db, "c"),
    );
    for (id, board_id) in [(a, Some(work)), (b, Some(home)), (c, None)] {
        let mut p = db.get::<Project>(id).expect("get").expect("exists");
        p.board_id = board_id;
        db.update(id, &p).expect("update");
    }

    let names: Vec<String> = db
        .projects_in::<Board>(work)
        .expect("query")
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["a"]);
}

#[test]
fn urgent_and_important_tags_are_seeded_once() {
    let db = db();
    let mut urgent = db
        .find_by_name::<Tag>("Urgent")
        .expect("find")
        .expect("seeded");
    let important = db
        .find_by_name::<Tag>("Important")
        .expect("find")
        .expect("seeded");
    assert_eq!(
        (urgent.color.as_str(), important.color.as_str()),
        ("#facc15", "#3b82f6")
    );

    urgent.color = "#ff0000".into();
    db.update(urgent.id(), &urgent).expect("recolor");
    db.seed_tags().expect("reseed");
    assert_eq!(db.list::<Tag>().expect("list").len(), 2);
    let urgent = db
        .find_by_name::<Tag>("Urgent")
        .expect("find")
        .expect("seeded");
    assert_eq!(urgent.color, "#ff0000");
}

#[test]
fn task_tags_replace_and_cascade() {
    let db = db();
    let project = insert_project(&db, "a");
    let task = insert_task(&db, project, "t");
    let urgent = db
        .find_by_name::<Tag>("Urgent")
        .expect("find")
        .expect("seeded")
        .id();
    let important = db
        .find_by_name::<Tag>("Important")
        .expect("find")
        .expect("seeded")
        .id();

    db.set_task_tags(task, &[urgent, important]).expect("set");
    assert_eq!(db.tags_for_task(task).expect("tags").len(), 2);
    db.set_task_tags(task, &[important]).expect("replace");
    let tags = db.tags_for_task(task).expect("tags");
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].name, "Important");

    db.delete::<Tag>(important).expect("delete tag");
    assert!(db.tags_for_task(task).expect("tags").is_empty());
    assert!(db.find_by_name::<Tag>("Urgent").expect("find").is_some());
}

#[test]
fn deleting_a_board_keeps_its_projects_and_unbinds_them() {
    let db = db();
    let board_id = db.insert(&board("work")).expect("insert board");
    let id = insert_project(&db, "a");
    let mut p = db.get::<Project>(id).expect("get").expect("exists");
    p.board_id = Some(board_id);
    db.update(id, &p).expect("update");

    db.delete::<crate::models::Board>(board_id).expect("delete");

    let p = db.get::<Project>(id).expect("get").expect("project kept");
    assert_eq!(p.board_id, None);
}

#[test]
fn migration_adds_board_id_to_a_projects_table_that_lacks_it() {
    let dir = fixtures::scratch("board-mig");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("iter.db");
    let _ = std::fs::remove_file(&path);
    {
        let conn = Connection::open(&path).expect("open");
        conn.execute_batch(
            "CREATE TABLE projects (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE,
                base_path TEXT NOT NULL
             );
             INSERT INTO projects (name, base_path) VALUES ('old', '/tmp/old');",
        )
        .expect("legacy schema");
    }
    let db = Db::open(path.to_str().expect("utf8 path")).expect("migrates");
    assert!(db.column_exists("projects", "board_id").expect("check"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn task_schedule_round_trips_and_migrates_onto_an_old_tasks_table() {
    let db = db();
    let project_id = insert_project(&db, "alpha");
    let mut task = Task::template(project_id, String::new(), TaskStatus::Queue);
    task.name = "scheduled".to_string();
    task.start_time = Some(dt("2026-09-28 09:30"));
    task.duration = Some(Duration(90));
    db.insert(&task).expect("insert");
    let found = db
        .tasks_titled(project_id, "scheduled")
        .expect("lookup")
        .pop()
        .expect("exists");
    assert_eq!(found.start_time, Some(dt("2026-09-28 09:30")));
    assert_eq!(found.duration, Some(Duration(90)));

    let dir = fixtures::scratch("task-mig");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("iter.db");
    let _ = std::fs::remove_file(&path);
    {
        let conn = Connection::open(&path).expect("open");
        conn.execute_batch(
            "CREATE TABLE tasks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL,
                name TEXT NOT NULL
             );",
        )
        .expect("legacy schema");
    }
    let db = Db::open(path.to_str().expect("utf8 path")).expect("migrates");
    for column in ["start_time", "duration"] {
        assert!(
            db.column_exists("tasks", column).expect("check"),
            "{column}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// An unknown status word reads back as `Queue` instead of failing.
#[test]
fn duration_and_status_round_trip_and_an_unknown_status_is_queue() {
    let db = db();
    let project = insert_project(&db, "proj");
    let task = Task {
        duration: Some(Duration(90)),
        status: TaskStatus::Done,
        ..fixtures::task(project, "t")
    };
    let id = db.insert(&task).expect("inserts");
    let read: Task = db.get(id).expect("reads").expect("exists");
    assert_eq!(read.duration, Some(Duration(90)));
    assert_eq!(read.status, TaskStatus::Done);
    let (minutes, status): (i64, String) = db
        .conn
        .query_row(
            "SELECT duration, status FROM tasks WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("raw row");
    assert_eq!((minutes, status.as_str()), (90, "done"));

    // The table's CHECK refuses to store one, so read the word directly.
    let unknown: TaskStatus = db
        .conn
        .query_row("SELECT 'from-the-future'", [], |r| r.get(0))
        .expect("reads an unknown status");
    assert_eq!(unknown, TaskStatus::Queue);
}

#[test]
fn timestamps_are_stored_as_plain_seconds_text() {
    let db = db();
    let project = insert_project(&db, "proj");
    let task = insert_task(&db, project, "t");
    let start = dt("2025-03-04 12:30") + chrono::Duration::milliseconds(789);
    db.insert(&fixtures::session(task, start, None))
        .expect("inserts");
    let (start, end): (String, Option<String>) = db
        .conn
        .query_row("SELECT start, end FROM sessions", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .expect("raw row");
    assert_eq!(start, "2025-03-04 12:30:00");
    assert_eq!(end, None);
}

/// A board card is labelled as everywhere else, `<project>/<title> #<id>`, so two
/// cards of one title can be told apart.
#[test]
fn board_cards_of_one_title_carry_their_ids() {
    let db = db();
    let work = db.insert(&board("work")).expect("board");
    let web = insert_project(&db, "web");
    db.set_projects::<Board>(work, &[web]).expect("roster");
    let first = insert_task(&db, web, "login");
    let second = insert_task(&db, web, "login");
    let labels: Vec<String> = db
        .cards(work)
        .expect("cards")
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(
        labels,
        [
            format!("web/login #{first}"),
            format!("web/login #{second}")
        ]
    );
}

/// What `iter task list` prints and completion chooses from: one label per task, narrowed by
/// project and status, by project then title then id.
#[test]
fn task_labels_are_every_task_with_its_id_in_project_and_title_order() {
    let db = db();
    let beta = insert_project(&db, "beta");
    let alpha = insert_project(&db, "alpha");
    let ship = insert_task(&db, beta, "ship it");
    let first = insert_task(&db, alpha, "docs");
    let second = insert_task(&db, alpha, "docs");
    let shown = |labels: Vec<crate::models::TaskLabel>| -> Vec<String> {
        labels.iter().map(|l| l.to_string()).collect()
    };
    assert_eq!(
        shown(db.task_labels(None, &[]).expect("labels")),
        [
            format!("alpha/docs #{first}"),
            format!("alpha/docs #{second}"),
            format!("beta/ship it #{ship}"),
        ]
    );
    assert_eq!(
        shown(db.task_labels(Some("beta"), &[]).expect("labels")),
        [format!("beta/ship it #{ship}")]
    );
    assert_eq!(
        shown(db.task_labels(None, &[TaskStatus::Done]).expect("labels")),
        Vec::<String>::new()
    );
    let wip = db.task_labels(None, &[TaskStatus::Wip]).expect("labels");
    assert_eq!(wip.len(), 3, "the fixtures insert tasks as wip");
    assert_eq!(wip[0].project, "alpha");
    assert_eq!(wip[0].title, "docs");
    assert_eq!(wip[0].id, first);
}

/// Task 171: board `work` with projects `p`, `q` and, off the board, `off`; unfinished tasks
/// placed and not, scheduled today (2026-09-29), before, later and never, flagged and not; a
/// done task.
fn board_world(db: &Db) -> i64 {
    let work = db.insert(&board("work")).expect("board");
    let (p, q, off) = (
        insert_project(db, "p"),
        insert_project(db, "q"),
        insert_project(db, "off"),
    );
    db.set_projects::<Board>(work, &[p, q]).expect("roster");
    // project, name, status, placed, start, urgent, important
    type Row<'a> = (i64, &'a str, TaskStatus, bool, Option<&'a str>, bool, bool);
    let rows: [Row; 10] = [
        (p, "a", TaskStatus::Queue, false, None, true, false),
        (p, "b", TaskStatus::Wip, true, None, false, true),
        (
            p,
            "c",
            TaskStatus::Queue,
            false,
            Some("2026-09-29 09:30"),
            false,
            false,
        ),
        (
            p,
            "d",
            TaskStatus::Wip,
            false,
            Some("2026-09-20 09:00"),
            true,
            true,
        ),
        (
            p,
            "e",
            TaskStatus::Queue,
            true,
            Some("2026-10-05 08:00"),
            false,
            false,
        ),
        (p, "f", TaskStatus::Done, false, None, false, false),
        (q, "g", TaskStatus::Queue, false, None, false, true),
        (
            q,
            "i",
            TaskStatus::Queue,
            false,
            Some("2026-09-28 10:00"),
            false,
            false,
        ),
        (
            q,
            "j",
            TaskStatus::Wip,
            true,
            Some("2026-09-28 23:59"),
            true,
            false,
        ),
        (off, "h", TaskStatus::Queue, false, None, false, false),
    ];
    for (project, name, status, placed, start, urgent, important) in rows {
        let task = Task {
            status,
            matrix_placed: placed,
            start_time: start.map(dt),
            ..fixtures::task(project, name)
        };
        let id = db.insert(&task).expect("task");
        db.set_priority(id, Priority { urgent, important })
            .expect("flags");
    }
    work
}

/// Task 171 R7: the folded Backlog of the matrix counts its cards in SQL: as many as the split
/// of the loaded cards leaves waiting. Fails today: no `count_unplaced`.
#[test]
fn the_unplaced_count_is_the_matrix_backlog() {
    let db = db();
    let work = board_world(&db);
    let loaded = crate::front::matrix::split(db.cards_unfinished(work).expect("cards"));
    assert_eq!(
        db.count_unplaced(work).expect("count"),
        loaded.waiting.len()
    );
    assert_eq!(loaded.waiting.len(), 5);
    let empty = db.insert(&board("empty")).expect("board");
    assert_eq!(db.count_unplaced(empty).expect("count"), 0);
}

/// Task 171 R7: the folded side of the agenda counts in SQL what the day split shows on its rail:
/// the unscheduled cards (overdue included) and the overdue ones, for the day shown against today.
/// Fails today: no `count_unscheduled`.
#[test]
fn the_unscheduled_counts_are_the_agenda_rail() {
    let db = db();
    let work = board_world(&db);
    let today = day("2026-09-29");
    for shown in ["2026-09-29", "2026-09-28", "2026-09-10", "2026-10-05"] {
        let shown = day(shown);
        let split =
            crate::front::day::split(db.cards_unfinished(work).expect("cards"), shown, today);
        assert_eq!(
            db.count_unscheduled(work, shown, today).expect("count"),
            (split.unscheduled(), split.overdue.len()),
            "day {shown}"
        );
    }
}

/// The plan SQLite makes for `sql` (one `?1`), its detail lines joined.
fn query_plan(db: &Db, sql: &str) -> String {
    let mut stmt = db
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .expect("plans");
    let lines = stmt
        .query_map(params![1], |row| row.get::<_, String>(3))
        .expect("runs")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("rows");
    lines.join("\n")
}

/// Task 171 R8: a migration adds a partial index of the unfinished tasks by project, and the
/// unfinished-cards query (as `tasks_of` writes it, or as a join with the project) uses it.
/// Fails today: there is no such index.
#[test]
fn the_unfinished_cards_query_uses_the_partial_index() {
    let db = db();
    let index: Option<String> = db
        .conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'tasks'
             AND sql LIKE '%(project_id)%' AND sql LIKE '%WHERE%status <> ''done''%'",
            [],
            |row| row.get(0),
        )
        .optional()
        .expect("reads");
    let index = index.expect("a partial index ON tasks(project_id) WHERE status <> 'done'");
    for sql in [
        "SELECT id FROM tasks WHERE project_id = ?1 AND status <> 'done'",
        "SELECT id FROM tasks WHERE project_id IN (SELECT id FROM projects WHERE board_id = ?1)
         AND status <> 'done'",
        "SELECT t.id, p.name FROM tasks t JOIN projects p ON p.id = t.project_id
         WHERE p.board_id = ?1 AND t.status <> 'done'",
    ] {
        let plan = query_plan(&db, sql);
        assert!(plan.contains(&index), "{sql}\nplans:\n{plan}");
    }
}

/// Task 152: the `done_at` of task `id`, read straight from its column.
fn done_at(db: &Db, id: i64) -> Option<String> {
    db.conn
        .query_row(
            "SELECT done_at FROM tasks WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .expect("tasks has a done_at column")
}

/// Task 152 R1: `tasks.done_at` (`%Y-%m-%d %H:%M`, local) is set when a task becomes done by any
/// path (a saved task, a raw SQL update, an insert as done), kept when a done task is saved again
/// (it is not a `Task` column the generic update overwrites), cleared when it leaves done.
/// Fails today: there is no `done_at` column.
#[test]
fn a_task_records_when_it_became_done() {
    use crate::models::START_TIME_FMT;
    let db = db();
    let project = insert_project(&db, "p");
    let id = insert_task(&db, project, "t");
    assert_eq!(done_at(&db, id), None, "an open task has no done_at");

    let mut task = db.get::<Task>(id).expect("reads").expect("the task");
    task.status = TaskStatus::Done;
    db.save_task(Some(id), &task, &[]).expect("saves");
    let stamped = done_at(&db, id).expect("set when the task became done");
    let at = chrono::NaiveDateTime::parse_from_str(&stamped, START_TIME_FMT)
        .unwrap_or_else(|e| panic!("done_at {stamped:?} is not {START_TIME_FMT}: {e}"));
    let now = chrono::Local::now().naive_local();
    assert!(
        (now - at).num_minutes().abs() <= 1,
        "done_at {stamped} is local now ({now})"
    );

    // saved again as done (renamed): the first completion time stays
    db.conn
        .execute(
            "UPDATE tasks SET done_at = '2026-01-02 03:04' WHERE id = ?1",
            params![id],
        )
        .expect("pins done_at");
    task.name = "renamed".into();
    db.save_task(Some(id), &task, &[]).expect("saves");
    assert_eq!(done_at(&db, id).as_deref(), Some("2026-01-02 03:04"));

    // back to work: cleared
    task.status = TaskStatus::Wip;
    db.save_task(Some(id), &task, &[]).expect("saves");
    assert_eq!(done_at(&db, id), None, "a reopened task has no done_at");

    // any path: a plain SQL update (sync, an agent) sets it too
    db.conn
        .execute(
            "UPDATE tasks SET status = 'done' WHERE id = ?1",
            params![id],
        )
        .expect("updates");
    assert!(done_at(&db, id).is_some(), "set by a raw status update");

    // inserted as done: set
    let born_done = db
        .insert(&Task {
            status: TaskStatus::Done,
            ..fixtures::task(project, "born done")
        })
        .expect("inserts");
    assert!(
        done_at(&db, born_done).is_some(),
        "set on an insert as done"
    );
}

/// Task 152 R1: the migration dates the tasks already done by their last session's end (to the
/// minute); a done task with no session, and an open one, keep no `done_at`.
/// Fails today: there is no `done_at` column.
#[test]
fn migrating_dates_done_tasks_by_their_last_session() {
    use crate::fixtures::add_session;
    let db = db();
    let project = insert_project(&db, "p");
    let done = |name: &str| {
        db.insert(&Task {
            status: TaskStatus::Done,
            ..fixtures::task(project, name)
        })
        .expect("inserts")
    };
    let (worked, never) = (done("worked"), done("never worked"));
    let open = insert_task(&db, project, "open");
    add_session(
        &db,
        worked,
        dt("2026-09-29 09:00"),
        Some(dt("2026-09-29 10:00")),
    );
    add_session(
        &db,
        worked,
        dt("2026-09-29 11:00"),
        Some(dt("2026-09-29 11:45")),
    );
    add_session(
        &db,
        open,
        dt("2026-09-29 09:00"),
        Some(dt("2026-09-29 10:00")),
    );
    // as on a database from before the column: nothing recorded
    db.conn
        .execute("UPDATE tasks SET done_at = NULL", [])
        .expect("clears");
    remigrate(&db).expect("migrates");
    assert_eq!(done_at(&db, worked).as_deref(), Some("2026-09-29 11:45"));
    assert_eq!(done_at(&db, never), None);
    assert_eq!(done_at(&db, open), None);
}

/// Task 152 R2: the agenda's hours read the done tasks scheduled on the day (folded side), while
/// the side's counts, the matrix's placed cards and its Unplaced count still leave done tasks out.
/// Fails today: `cards_on_day` filters done tasks.
#[test]
fn the_day_keeps_its_done_cards_and_the_lists_leave_them_out() {
    let db = db();
    let work = board_world(&db);
    let today = day("2026-09-29");
    let counts = (
        db.count_unscheduled(work, today, today).expect("count"),
        db.count_unplaced(work).expect("count"),
        db.cards_placed(work).expect("cards").len(),
    );
    let p = db
        .projects_in::<Board>(work)
        .expect("roster")
        .into_iter()
        .find(|p| p.name == "p")
        .expect("project p")
        .id();
    for (name, start) in [
        ("done today", Some("2026-09-29 10:00")),
        ("done before", Some("2026-09-20 09:00")),
        ("done unscheduled", None),
    ] {
        let id = db
            .insert(&Task {
                status: TaskStatus::Done,
                matrix_placed: true,
                start_time: start.map(dt),
                ..fixtures::task(p, name)
            })
            .expect("task");
        db.set_priority(
            id,
            Priority {
                urgent: true,
                important: true,
            },
        )
        .expect("flags");
    }
    let mut names: Vec<String> = db
        .cards_on_day(work, today)
        .expect("cards")
        .into_iter()
        .map(|c| c.task.name)
        .collect();
    names.sort();
    assert_eq!(names, ["c", "done today"]);
    assert_eq!(
        (
            db.count_unscheduled(work, today, today).expect("count"),
            db.count_unplaced(work).expect("count"),
            db.cards_placed(work).expect("cards").len(),
        ),
        counts,
        "done tasks stay out of the side lists and the matrix"
    );
}
