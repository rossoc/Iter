//! What the tests start from: an empty database, and the rows most of them
//! need, with the defaults a test does not care about.

use std::path::PathBuf;

use chrono::{NaiveDate, NaiveDateTime};

use crate::agent::run::{Harness, RunRecord, Status};
use crate::db::Db;
use crate::models::{Board, Project, Session, Settings, Task, TaskStatus};

pub fn db() -> Db {
    crate::config::load_defaults();
    Db::open(":memory:").expect("in-memory database opens")
}

/// A project with default settings in `/tmp/{name}`; not inserted.
pub fn project(name: &str) -> Project {
    let mut p = Project::template(&Settings::default());
    p.name = name.into();
    p.base_path = format!("/tmp/{name}");
    p
}

/// [`project`] inserted into `db`: its id. (Only the web's tests use it.)
pub fn add_project(db: &Db, name: &str) -> i64 {
    db.insert(&project(name)).expect("project inserts")
}

pub fn board(name: &str) -> Board {
    Board {
        name: name.into(),
        ..Board::template()
    }
}

/// A queued task with nothing else set; not inserted. Override with struct update.
pub fn task(project_id: i64, name: &str) -> Task {
    Task {
        name: name.into(),
        ..Task::template(project_id, String::new(), TaskStatus::Queue)
    }
}

pub fn add_task(db: &Db, project_id: i64, name: &str) -> i64 {
    db.insert(&task(project_id, name)).expect("task inserts")
}

/// Run `n` of `instruction`, finished: Claude on haiku at low effort, done with exit 0 on
/// 2026-12-01, no worktree, started by iter (not a subagent). Override with struct update.
pub fn run(n: u32, instruction: &str) -> RunRecord {
    RunRecord {
        n,
        agent: Harness::Claude,
        model: "haiku".into(),
        effort: "low".into(),
        instruction: instruction.into(),
        wants_worktree: false,
        status: Status::Done,
        started: "2026-12-01 10:00:00".into(),
        ended: Some("2026-12-01 10:05:00".into()),
        exit_code: Some(0),
        branch: None,
        worktree: None,
        pid: None,
        subagent: false,
        permissions: None,
    }
}

/// The lists stored as `permissions: {allowed, disallowed}` in run `n`'s yaml, read raw; none
/// when the record has no such key (task 456).
pub fn stored_permissions(
    dir: &crate::agent::taskdir::TaskDir,
    n: u32,
) -> Option<(Vec<String>, Vec<String>)> {
    let text = std::fs::read_to_string(dir.run_path(n)).expect("the run's yaml");
    let yaml: serde_yaml::Value = serde_yaml::from_str(&text).expect("the yaml parses");
    let p = yaml.get("permissions")?;
    let list = |key: &str| -> Vec<String> {
        p.get(key)
            .and_then(|l| l.as_sequence())
            .map(|l| {
                l.iter()
                    .filter_map(|e| e.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    Some((list("allowed"), list("disallowed")))
}

/// Writes `permissions` with `allowed` and `disallowed` into run `n`'s yaml, as a run that began
/// stores them (`permissions: {allowed: [...], disallowed: [...]}`, task 456).
pub fn store_permissions(
    dir: &crate::agent::taskdir::TaskDir,
    n: u32,
    allowed: &[&str],
    disallowed: &[&str],
) {
    let path = dir.run_path(n);
    let text = std::fs::read_to_string(&path).expect("the run's yaml");
    let mut yaml: serde_yaml::Value = serde_yaml::from_str(&text).expect("the yaml parses");
    let list = |l: &[&str]| serde_yaml::Value::Sequence(l.iter().map(|&e| e.into()).collect());
    let mut p = serde_yaml::Mapping::new();
    p.insert("allowed".into(), list(allowed));
    p.insert("disallowed".into(), list(disallowed));
    yaml.as_mapping_mut()
        .expect("a run record is a mapping")
        .insert("permissions".into(), p.into());
    std::fs::write(&path, serde_yaml::to_string(&yaml).expect("yaml")).expect("written back");
}

pub fn session(task_id: i64, start: NaiveDateTime, end: Option<NaiveDateTime>) -> Session {
    Session {
        id: None,
        task_id,
        start,
        end,
        message: None,
    }
}

pub fn add_session(db: &Db, task_id: i64, start: NaiveDateTime, end: Option<NaiveDateTime>) -> i64 {
    db.insert(&session(task_id, start, end))
        .expect("session inserts")
}

pub fn dt(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .unwrap_or_else(|e| panic!("bad fixture datetime {s:?}: {e}"))
}

pub fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .unwrap_or_else(|e| panic!("bad fixture date {s:?}: {e}"))
}

/// A fresh scratch directory path, unique to this process and to `tag`
/// (keep each test's tag distinct so parallel tests never share one):
/// removed if it was there, not created.
pub fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// What the agent tests start from: the project `app` keeping its notes in a
/// scratch folder, with one queued task `Fix it` whose description is
/// "Retries hammer the api.".
pub struct World {
    pub db: Db,
    pub project_id: i64,
    pub task_id: i64,
    pub notes: PathBuf,
}

pub fn world(tag: &str) -> World {
    let notes = scratch(tag);
    let db = db();
    let project_id = db
        .insert(&Project {
            notes_path: notes.display().to_string(),
            ..project("app")
        })
        .expect("project inserts");
    let task = Task {
        description: "Retries hammer the api.".into(),
        ..task(project_id, "Fix it")
    };
    let task_id = db.insert(&task).expect("task inserts");
    World {
        db,
        project_id,
        task_id,
        notes,
    }
}

/// The repo's `instructions/` folder: the instructions iter ships, read at run time (never
/// compiled in), as a config folder holds them once installed.
pub fn shipped_instructions() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../instructions"))
}

/// The text of the shipped instruction `name`.
pub fn shipped(name: &str) -> String {
    let path = shipped_instructions().join(format!("{name}.md"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The names of the shipped instructions.
pub const SHIPPED: [&str; 7] = [
    "plan", "develop", "test", "check", "fix", "complete", "ingest",
];

/// Copies the shipped instructions into `<dir>/instructions/`, as if `dir` were a layer that
/// holds them (the project's notes, say).
pub fn install_instructions(dir: &std::path::Path) {
    let to = dir.join("instructions");
    std::fs::create_dir_all(&to).expect("instructions folder");
    for name in SHIPPED {
        std::fs::write(to.join(format!("{name}.md")), shipped(name)).expect("instruction copied");
    }
}

/// Set in the child of [`in_scratch_config`].
const CHILD: &str = "ITER_SCRATCH_CONFIG_CHILD";

/// For a test that reads or opens the process-wide config. In the parent: runs test `name` of
/// the module `module` (`module_path!()`) again in a child of the test binary whose
/// `$XDG_CONFIG_HOME` and `$HOME` are a scratch folder holding `yaml` as `iter.yaml` (none if
/// `None`), asserts it passed and returns `true`: the caller returns. In the child: `false`, the
/// caller runs its body. The user's own config and database are never read.
pub fn in_scratch_config(module: &str, name: &str, yaml: Option<&str>) -> bool {
    scratch_config_stderr(module, name, yaml).is_some()
}

/// [`in_scratch_config`] for a test that reads what its body wrote on stderr (a note, say). In
/// the parent: runs the child, asserts it passed and gives back its stderr; the caller asserts
/// on it and returns. In the child: `None`, the caller runs its body.
pub fn scratch_config_stderr(module: &str, name: &str, yaml: Option<&str>) -> Option<String> {
    if std::env::var_os(CHILD).is_some() {
        return None;
    }
    let home = scratch(&format!("cfg-{}", name.replace("::", "-")));
    let config_home = home.join("config");
    let dir = config_home.join("iter");
    std::fs::create_dir_all(&dir).expect("scratch config folder");
    if let Some(yaml) = yaml {
        std::fs::write(dir.join("iter.yaml"), yaml).expect("scratch config");
    }
    let module = module.split_once("::").map_or("", |(_, m)| m);
    let test = format!("{module}::{name}");
    let out = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env("XDG_CONFIG_HOME", &config_home)
        .env("HOME", &home)
        // a tmux the code asks (the tasks' states list the sessions) finds no server: its
        // socket would be in the scratch home, never the user's
        .env("TMUX_TMPDIR", &home)
        .env_remove("TMUX")
        .output()
        .expect("the test binary runs");
    let _ = std::fs::remove_dir_all(&home);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{test} in a scratch config folder failed:\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
    );
    Some(stderr.into_owned())
}

/// A scratch git repository on `main` with one empty commit. Panics where `git` is missing: a test
/// that needs a repository fails there, it does not pass by returning early.
pub fn git_repo(tag: &str) -> PathBuf {
    let dir = scratch(tag);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["commit", "-q", "--allow-empty", "-m", "a"]);
    dir
}

/// Runs git in `dir` as a committer: its trimmed standard output. Panics on a failure (git
/// missing included).
pub fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?} in {dir:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Writes `file` with `text` in `dir` and commits it as `subject`: the commit's sha.
pub fn commit(dir: &std::path::Path, file: &str, text: &str, subject: &str) -> String {
    std::fs::write(dir.join(file), text).expect("the file is written");
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", subject]);
    git(dir, &["rev-parse", "HEAD"])
}

/// What a task's finish works on: the repository `root/repo` on `main` holding `f.txt`, with a
/// committer configured (what iter's own merges and cherry-picks commit as), and the worktree
/// `root/wt` on a new branch `feat/x`, no commit of its own yet. `(repo, worktree)`.
pub fn repo_with_worktree(root: &std::path::Path) -> (PathBuf, PathBuf) {
    let (base, worktree) = (root.join("repo"), root.join("wt"));
    std::fs::create_dir_all(&base).expect("the repo folder");
    git(&base, &["init", "-q", "-b", "main"]);
    git(&base, &["config", "user.name", "t"]);
    git(&base, &["config", "user.email", "t@t"]);
    git(&base, &["config", "commit.gpgsign", "false"]);
    commit(&base, "f.txt", "base\n", "base");
    let wt = worktree.to_str().expect("a UTF-8 path");
    git(&base, &["worktree", "add", "-q", "-b", "feat/x", wt]);
    (base, worktree)
}

pub fn git_in(dir: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(status.status.success(), "git {args:?}: {status:?}");
}

/// An organization repository `root` whose project `app` keeps notes in `root/app`, with one
/// committed page.
pub fn wiki_repo(name: &str) -> (Db, Project, PathBuf) {
    let root = scratch(&format!("pending-{name}"));
    let notes = root.join("app");
    std::fs::create_dir_all(notes.join("wiki/ideas")).unwrap();
    std::fs::write(
        notes.join("wiki/ideas/b.md"),
        "---\ndescription: b\ntags: [x]\n---\nold\n",
    )
    .unwrap();
    git_in(&root, &["init", "-q", "-b", "main"]);
    git_in(&root, &["config", "user.email", "t@t"]);
    git_in(&root, &["config", "user.name", "t"]);
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "init"]);
    let db = db();
    let mut p = project("app");
    p.notes_path = notes.display().to_string();
    let id = db.insert(&p).unwrap();
    let project = db.get::<Project>(id).unwrap().unwrap();
    (db, project, notes)
}

/// The subject line of the last commit of the repository at `notes`.
pub fn last_subject(notes: &std::path::Path) -> String {
    crate::process::output(
        "git",
        Some(&notes.display().to_string()),
        &["log", "-1", "--format=%s"],
    )
    .unwrap()
    .trim()
    .to_string()
}
