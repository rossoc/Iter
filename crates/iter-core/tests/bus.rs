//! The bus (task 346, R10): every core write that can change a task's state publishes the task's
//! id on unix sockets beside `iter.db` (`<db folder>/bus/<pid>-<n>.sock`), so a server can watch
//! without polling.
//!
//! Each test makes a scratch folder of its own, a database in it and a listener on the bus folder
//! that belongs to that database: nothing here touches the real config folder, the real
//! `iter.db` or the real bus. A `TaskDir` made by `taskdir::of(db, ..)` publishes to the bus of
//! that database; one made by `TaskDir::new(root)` knows no database and publishes nothing.
//!
//! API these tests expect of `iter_core::bus`:
//!
//! - `dir_of(db_file: &Path) -> PathBuf`: the bus folder of the database file (`<its folder>/bus`);
//! - `publish(bus_dir: &Path, task_id: i64)`: sends the id to every socket in the folder; never
//!   fails and never panics; a socket that refuses the connection is removed; makes no folder;
//! - `Listener::bind(bus_dir: &Path) -> io::Result<Listener>`: makes the folder and a socket
//!   `<pid>-<n>.sock` in it, removed again when the listener is dropped;
//! - `Listener::recv_timeout(&self, Duration) -> Option<i64>`: the next id, or none when none
//!   comes in that time.

use iter_core::agent::run::{Harness, RunRecord, Status};
use iter_core::agent::solve::{self, Spec};
use iter_core::agent::taskdir::{self, Asked, AskedKind, TaskDir};
use iter_core::app::App;
use iter_core::bus::{self, Listener};
use iter_core::db::Db;
use iter_core::fixtures;
use iter_core::models::{Project, Session, SessionConfig, Table, Task, TaskStatus};
use std::path::PathBuf;
use std::time::Duration;

struct Site {
    root: PathBuf,
    db_file: PathBuf,
    db: Db,
    project: Project,
    task: Task,
    listener: Listener,
}

/// A scratch folder with a database file, the project `app` keeping its notes in it, the task
/// `Fix it`, and a listener on the database's bus folder (bound after the setup, so nothing is
/// waiting in it).
fn site(tag: &str) -> Site {
    iter_core::config::load_defaults();
    let root = fixtures::scratch(&format!("bus-{tag}"));
    std::fs::create_dir_all(&root).expect("a scratch folder");
    let notes = root.join("notes");
    fixtures::install_instructions(&notes);
    let db_file = root.join("iter.db");
    let db = Db::open(&db_file).expect("the scratch database opens");
    let project_id = db
        .insert(&Project {
            tmux: false,
            auto_branch: false,
            notes_path: notes.display().to_string(),
            ..fixtures::project("app")
        })
        .expect("project inserts");
    let task_id = db
        .insert(&fixtures::task(project_id, "Fix it"))
        .expect("task inserts");
    let listener = Listener::bind(&bus::dir_of(&db_file)).expect("a listener binds");
    Site {
        project: db.get(project_id).unwrap().unwrap(),
        task: db.get(task_id).unwrap().unwrap(),
        root,
        db_file,
        db,
        listener,
    }
}

/// Every id that arrives until the bus is quiet for a moment.
fn drain(listener: &Listener) -> Vec<i64> {
    let mut ids = Vec::new();
    while let Some(id) = listener.recv_timeout(Duration::from_millis(150)) {
        ids.push(id);
    }
    ids
}

/// What a waiting claude left in the marker (task 344: the marker holds what was asked).
fn asked() -> Asked {
    Asked {
        kind: AskedKind::Question,
        text: "Which?".into(),
    }
}

fn record(n: u32, status: Status) -> RunRecord {
    RunRecord {
        n,
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
        instruction: "plan".into(),
        wants_worktree: false,
        status,
        started: "2026-11-29 10:00:00".into(),
        ended: None,
        exit_code: None,
        branch: None,
        worktree: None,
        pid: None,
        subagent: false,
        permissions: None,
    }
}

/// What a scratch listener is for: an id sent on the bus is received.
#[test]
fn a_listener_receives_the_id_published_to_its_folder() {
    let site = site("direct");
    bus::publish(&bus::dir_of(&site.db_file), 4242);
    assert_eq!(
        site.listener.recv_timeout(Duration::from_secs(2)),
        Some(4242)
    );
    assert_eq!(
        site.listener.recv_timeout(Duration::from_millis(100)),
        None,
        "one id sent, one received"
    );
}

#[test]
fn every_listener_of_the_folder_gets_the_id() {
    let site = site("two");
    let second = Listener::bind(&bus::dir_of(&site.db_file)).expect("a second listener binds");
    bus::publish(&bus::dir_of(&site.db_file), 7);
    assert_eq!(site.listener.recv_timeout(Duration::from_secs(2)), Some(7));
    assert_eq!(second.recv_timeout(Duration::from_secs(2)), Some(7));
}

/// `<pid>-<n>.sock` in the `bus` folder beside the database, gone with the listener.
#[test]
fn a_socket_is_named_for_its_process_and_goes_with_its_listener() {
    let site = site("name");
    let dir = bus::dir_of(&site.db_file);
    assert_eq!(dir, site.root.join("bus"));
    let socket = |dir: &std::path::Path| -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    let names = socket(&dir);
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(
        names[0].starts_with(&format!("{}-", std::process::id())) && names[0].ends_with(".sock"),
        "{names:?}"
    );
    drop(site.listener);
    assert!(socket(&dir).is_empty(), "left behind: {:?}", socket(&dir));
}

/// A task row written: made, changed, removed.
#[test]
fn a_task_row_write_publishes_the_task_id() {
    let site = site("task-row");
    let id = site.task.id();
    let mut task = site.task.clone();
    task.status = TaskStatus::Wip;
    site.db.update(id, &task).expect("the task updates");
    assert_eq!(drain(&site.listener), [id], "an update");

    let made = site
        .db
        .insert(&fixtures::task(site.project.id(), "Another"))
        .expect("the task inserts");
    assert_eq!(drain(&site.listener), [made], "an insert");

    site.db.delete::<Task>(made).expect("the task is deleted");
    assert_eq!(drain(&site.listener), [made], "a delete");
}

/// A write that cannot change a task's state says nothing.
#[test]
fn a_project_write_publishes_nothing() {
    let site = site("project-row");
    let mut project = site.project.clone();
    project.description = "changed".into();
    site.db
        .update(project.id(), &project)
        .expect("the project updates");
    assert_eq!(drain(&site.listener), Vec::<i64>::new());
}

/// The time sessions: an open one makes the task `live`, closing it ends that.
#[test]
fn a_session_write_publishes_the_task_id() {
    let site = site("session-row");
    let id = site.task.id();
    let session_id = fixtures::add_session(&site.db, id, fixtures::dt("2026-11-29 09:00"), None);
    assert_eq!(drain(&site.listener), [id], "an open session");
    let closed = Session {
        end: Some(fixtures::dt("2026-11-29 10:00")),
        ..fixtures::session(id, fixtures::dt("2026-11-29 09:00"), None)
    };
    site.db.update(session_id, &closed).expect("it closes");
    assert_eq!(drain(&site.listener), [id], "a closed session");
}

/// The tmux session a task has decides whether its awaiting marker counts.
#[test]
fn a_session_config_write_publishes_the_task_id() {
    let site = site("session-config-row");
    let id = site.task.id();
    site.db
        .insert(&SessionConfig {
            id: None,
            task_id: id,
            tmux_session_name: Some("iter-fix-it".into()),
            github_branch: None,
            worktree_path: None,
        })
        .expect("the session config inserts");
    assert_eq!(drain(&site.listener), [id]);
}

/// A run record written by hand, and one a core call writes (`create` queues a run).
#[test]
fn a_run_record_write_publishes_the_task_id() {
    let site = site("run-record");
    let id = site.task.id();
    let dir = taskdir::of(&site.db, &site.project, &site.task).expect("the task's folder");
    dir.write_run(&record(1, Status::Queued))
        .expect("the record is written");
    assert_eq!(drain(&site.listener), [id], "write_run");

    let app = App::with_db(Db::open(&site.db_file).expect("a second connection"));
    let spec = Spec {
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
    };
    let n = solve::create(&app, "app/Fix it", "plan", &spec, "", None).expect("a run is queued");
    assert_eq!(n, 2);
    let heard = drain(&site.listener);
    assert!(
        !heard.is_empty() && heard.iter().all(|i| *i == id),
        "create: {heard:?}"
    );

    solve::cancel(&app, "app/Fix it", n).expect("the run is cancelled");
    let heard = drain(&site.listener);
    assert!(
        !heard.is_empty() && heard.iter().all(|i| *i == id),
        "cancel: {heard:?}"
    );
}

/// The marker the claude hooks leave: made and removed are changes, writing the same again is none.
#[test]
fn the_awaiting_marker_publishes_the_task_id() {
    let site = site("awaiting");
    let id = site.task.id();
    let dir = taskdir::of(&site.db, &site.project, &site.task).expect("the task's folder");
    dir.set_awaiting(Some(&asked()))
        .expect("the marker is made");
    assert_eq!(drain(&site.listener), [id], "made");
    dir.set_awaiting(Some(&asked())).expect("again");
    assert_eq!(drain(&site.listener), Vec::<i64>::new(), "no change");
    dir.set_awaiting(None).expect("the marker goes");
    assert_eq!(drain(&site.listener), [id], "removed");
}

/// Task 430 R3: a state read that finds an Esc after the last hook settles it into the marker,
/// and so tells the bus (the MCP observer refreshes on it); the next read finds nothing new and
/// publishes nothing. Fails before 430: `waiting` wrote nothing, so nothing was published.
#[test]
fn settling_an_interrupt_publishes_the_task_id() {
    let site = site("interrupt");
    let id = site.task.id();
    let dir = taskdir::of(&site.db, &site.project, &site.task).expect("the task's folder");
    let path = site.root.join("claude").join("session.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).expect("the folder");
    let prompt = r#"{"type":"user","message":{"role":"user","content":"Write an essay."}}"#;
    std::fs::write(&path, format!("{prompt}\n")).expect("the transcript");
    dir.record_transcript(&path).expect("UserPromptSubmit");
    assert_eq!(
        drain(&site.listener),
        Vec::<i64>::new(),
        "a hook's record is quiet"
    );
    let esc = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
    std::fs::write(
        &path,
        format!("{prompt}\n{esc}\n{{\"type\":\"last-prompt\"}}\n"),
    )
    .expect("the Esc");
    assert!(dir.waiting().is_some(), "claude waits");
    assert_eq!(drain(&site.listener), [id], "settled: told");
    assert!(dir.waiting().is_some(), "still waits");
    assert_eq!(drain(&site.listener), Vec::<i64>::new(), "nothing new");
}

#[test]
fn saving_and_marking_a_plan_publish_the_task_id() {
    let site = site("plan");
    let id = site.task.id();
    let dir = taskdir::of(&site.db, &site.project, &site.task).expect("the task's folder");
    taskdir::save_plan(&dir, "## Goal\ng\n\n## Checklist\n- [ ] a\n- [ ] b\n").expect("saved");
    let heard = drain(&site.listener);
    assert!(
        !heard.is_empty() && heard.iter().all(|i| *i == id),
        "save_plan: {heard:?}"
    );
    taskdir::mark_step(&dir, "s1", iter_core::agent::plan::State::Done).expect("marked");
    let heard = drain(&site.listener);
    assert!(
        !heard.is_empty() && heard.iter().all(|i| *i == id),
        "mark_step: {heard:?}"
    );
}

/// A folder made with `TaskDir::new` has no database: its writes publish nothing, and fail
/// nowhere.
#[test]
fn a_task_dir_that_knows_no_database_publishes_nothing() {
    let site = site("no-db");
    let dir = TaskDir::new(site.root.join("loose/tasks/9"));
    dir.write_plan("## Goal\nx\n").expect("the plan is written");
    dir.write_run(&record(1, Status::Queued))
        .expect("the record is written");
    dir.set_awaiting(Some(&asked()))
        .expect("the marker is made");
    assert_eq!(drain(&site.listener), Vec::<i64>::new());
}

/// Nobody listens: the database has no bus folder, and a write neither fails nor makes one.
#[test]
fn a_write_with_no_listener_succeeds_and_makes_no_folder() {
    iter_core::config::load_defaults();
    let root = fixtures::scratch("bus-nobody");
    let db = Db::open(root.join("iter.db")).expect("the scratch database opens");
    let project_id = db
        .insert(&fixtures::project("app"))
        .expect("project inserts");
    db.insert(&fixtures::task(project_id, "Fix it"))
        .expect("a task write succeeds with nobody listening");
    assert!(!root.join("bus").exists(), "a bus folder was made");
    bus::publish(&root.join("bus"), 1);
    assert!(!root.join("bus").exists(), "publish made a folder");
}

/// A socket whose process died stays behind as a file: connecting to it is refused. The write
/// still succeeds, the live listener still hears it, and the dead socket is removed.
#[cfg(unix)]
#[test]
fn a_dead_socket_never_fails_the_write_and_is_removed() {
    use std::os::unix::net::{UnixDatagram, UnixListener};
    let site = site("dead");
    let dir = bus::dir_of(&site.db_file);
    // one dead socket of each kind, as a crashed process would leave it
    let stream = dir.join("999999-1.sock");
    let datagram = dir.join("999999-2.sock");
    drop(UnixListener::bind(&stream).expect("a stream socket"));
    drop(UnixDatagram::bind(&datagram).expect("a datagram socket"));
    assert!(stream.exists() && datagram.exists());

    let made = site
        .db
        .insert(&fixtures::task(site.project.id(), "Another"))
        .expect("the write succeeds beside a dead socket");
    assert_eq!(drain(&site.listener), [made], "the live listener hears it");
    assert!(
        !stream.exists() || !datagram.exists(),
        "the socket that refused the connection is removed"
    );
    // and a second write is as fine
    site.db
        .insert(&fixtures::task(site.project.id(), "Third"))
        .expect("the second write succeeds");
}
