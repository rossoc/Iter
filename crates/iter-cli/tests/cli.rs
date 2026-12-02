//! The `iter` binary run as a person or an agent runs it, for the commands of task 303: `iter
//! note` (R1), `iter task new --name` (R2), `iter task edit --tag/--untag` (R3) and `iter
//! instruction list/show` (R8).
//!
//! Each test makes a scratch home of its own: `$HOME` and `$XDG_CONFIG_HOME` point into it, so
//! the binary reads a scratch `iter.yaml` and database, never the user's. `ITER_TASK`,
//! `ITER_PROJECT` and `TMUX` are taken out of the binary's environment and every command names
//! its project or task, so nothing asks tmux which session it runs in. Standard input is empty
//! and output is a pipe: the binary never sees a terminal here.

use iter_core::db::Db;
use iter_core::fixtures;
use iter_core::models::{IMPORTANT_TAG, Project, Tag, Task, TaskStatus, URGENT_TAG};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A scratch home: the config folder, the database in it, and a project `app` keeping its notes
/// in `<home>/notes`, with one queued task `Fix it` ("Retries hammer the api.").
struct Home {
    root: PathBuf,
    config: PathBuf,
    notes: PathBuf,
    db: PathBuf,
}

impl Home {
    fn new(tag: &str, yaml: Option<&str>) -> Home {
        let root = fixtures::scratch(&format!("cli303-{tag}"));
        let config = root.join("config").join("iter");
        std::fs::create_dir_all(&config).expect("a scratch config folder");
        if let Some(yaml) = yaml {
            std::fs::write(config.join("iter.yaml"), yaml).expect("a scratch iter.yaml");
        }
        let notes = root.join("notes");
        std::fs::create_dir_all(&notes).expect("a notes folder");
        let db_path = config.join("iter.db");
        iter_core::config::load_defaults();
        let db = Db::open(&db_path).expect("the scratch database opens");
        let project_id = db
            .insert(&Project {
                tmux: false,
                auto_branch: false,
                notes_path: notes.display().to_string(),
                base_path: root.join("code").display().to_string(),
                ..fixtures::project("app")
            })
            .expect("project inserts");
        db.insert(&Task {
            description: "Retries hammer the api.".into(),
            ..fixtures::task(project_id, "Fix it")
        })
        .expect("task inserts");
        Home {
            root,
            config,
            notes,
            db: db_path,
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_iter"));
        command
            .args(args)
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env_remove("ITER_TASK")
            .env_remove("ITER_PROJECT")
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            // task 342: under a headless claude (`sdk-...`) `internal agent` does nothing; these
            // tests may themselves run under one
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            // a tmux the binary asks (`list-sessions` for the tasks' states) finds no server
            // here: its socket would be in this scratch home, never the user's
            .env("TMUX_TMPDIR", &self.root)
            .current_dir(&self.root)
            .stdin(Stdio::null());
        command
    }

    /// Runs `iter <args>`.
    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("the iter binary runs")
    }

    /// Runs `iter <args>` with `input` on standard input.
    fn run_with_input(&self, args: &[&str], input: &str) -> Output {
        use std::io::Write;
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the iter binary runs");
        child
            .stdin
            .take()
            .expect("a pipe")
            .write_all(input.as_bytes())
            .expect("the input is written");
        child.wait_with_output().expect("the iter binary ends")
    }

    fn db(&self) -> Db {
        Db::open(&self.db).expect("the scratch database opens")
    }

    fn tasks_named(&self, name: &str) -> Vec<Task> {
        self.db()
            .list::<Task>()
            .expect("tasks")
            .into_iter()
            .filter(|t| t.name == name)
            .collect()
    }

    fn task(&self, name: &str) -> Task {
        let mut found = self.tasks_named(name);
        assert_eq!(found.len(), 1, "one task `{name}`");
        found.remove(0)
    }

    fn tags_of(&self, task: &Task) -> Vec<String> {
        let mut names: Vec<String> = self
            .db()
            .tags_for_task(task.id.expect("a stored task"))
            .expect("tags")
            .into_iter()
            .map(|t| t.name)
            .collect();
        names.sort();
        names
    }

    /// The tags there are, the two seeded ones (`Urgent`, `Important`) left out.
    fn tag_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .db()
            .list::<Tag>()
            .expect("tags")
            .into_iter()
            .map(|t| t.name)
            .filter(|n| n != URGENT_TAG && n != IMPORTANT_TAG)
            .collect();
        names.sort();
        names
    }

    fn today_note(&self) -> PathBuf {
        let today = chrono::Local::now().date_naive();
        self.notes.join(format!("{}.md", today.format("%Y-%m-%d")))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Asserts `out` succeeded and returns its standard output.
fn ok(out: &Output, what: &str) -> String {
    assert!(
        out.status.success(),
        "{what} failed:\n--- stdout\n{}\n--- stderr\n{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout)
}

/// A home whose `editor:` is a script that writes down its arguments (`<home>/editor.ran`) and
/// changes nothing.
fn home_with_editor(tag: &str) -> Home {
    let home = Home::new(tag, None);
    let script = home.root.join("editor.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\n",
            home.root.join("editor.ran").display()
        ),
    )
    .expect("the editor script");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("executable");
    std::fs::write(
        home.config.join("iter.yaml"),
        format!("editor: {}\n", script.display()),
    )
    .expect("a scratch iter.yaml");
    home
}

// ---- R1: `iter note` ----

/// R1: `--print` always prints the path of today's note (made if missing) and never opens the
/// editor. Fails today: `--print` is not an argument of `iter note today`.
#[test]
fn note_today_print_prints_the_path_and_opens_no_editor() {
    let home = home_with_editor("note-print");
    let out = home.run(&["note", "today", "--print", "--project", "app"]);
    let stdout = ok(&out, "iter note today --print");
    assert_eq!(stdout.trim(), home.today_note().display().to_string());
    assert!(home.today_note().is_file(), "today's note is made");
    assert!(
        !home.root.join("editor.ran").exists(),
        "--print opened the editor"
    );
}

/// R1: with no terminal (a pipe, as an agent or a script runs it) `iter note today` prints the
/// path as before and opens no editor, so `Bash(iter note *)` stays safe for agents. Passes
/// today; it guards the change.
#[test]
fn note_today_through_a_pipe_prints_the_path() {
    let home = home_with_editor("note-pipe");
    let out = home.run(&["note", "today", "--project", "app"]);
    let stdout = ok(&out, "iter note today");
    assert_eq!(stdout.trim(), home.today_note().display().to_string());
    assert!(home.today_note().is_file());
    assert!(
        !home.root.join("editor.ran").exists(),
        "a pipe got the editor"
    );
}

/// R1: inside a task's session (`ITER_TASK` set, as for an agent) the path is printed too.
/// Passes today; it guards the change.
#[test]
fn note_today_inside_a_task_prints_the_path() {
    let home = home_with_editor("note-task");
    let out = home
        .command(&["note", "today", "--project", "app"])
        .env("ITER_TASK", "app/Fix it")
        .output()
        .expect("the iter binary runs");
    let stdout = ok(&out, "iter note today with ITER_TASK");
    assert_eq!(stdout.trim(), home.today_note().display().to_string());
    assert!(
        !home.root.join("editor.ran").exists(),
        "an agent got the editor"
    );
}

// ---- R2: `iter task new --name` ----

/// R2: `--name`, `--description` and `--tag` make the task with no editor, print its label
/// (`app/<name> #<id>`), and make the tags that do not exist. Fails today: the flags do not parse.
#[test]
fn task_new_with_a_name_makes_the_task_and_its_tags_without_an_editor() {
    let home = home_with_editor("task-new");
    home.db()
        .insert(&Tag {
            name: "bug".into(),
            ..Tag::template()
        })
        .expect("an existing tag");
    let out = home.run(&[
        "task",
        "new",
        "app",
        "--name",
        "Retry per route",
        "--description",
        "Backoff should be per route.",
        "--tag",
        "bug",
        "--tag",
        "network",
    ]);
    let stdout = ok(&out, "iter task new --name");
    let task = home.task("Retry per route");
    let id = task.id.expect("stored");
    assert!(
        stdout.contains(&format!("app/Retry per route #{id}")),
        "the label is printed: {stdout}"
    );
    assert_eq!(task.description, "Backoff should be per route.");
    assert_eq!(task.status, TaskStatus::Queue, "the configured default");
    assert_eq!(home.tags_of(&task), ["bug", "network"]);
    assert_eq!(
        home.tag_names(),
        ["bug", "network"],
        "the missing tag is made once, the existing one reused"
    );
    assert!(
        !home.root.join("editor.ran").exists(),
        "--name opened the editor"
    );
}

/// R2: with `--name` and no `--description`, a piped standard input is the description.
#[test]
fn task_new_reads_a_piped_description() {
    let home = home_with_editor("task-new-stdin");
    let out = home.run_with_input(
        &["task", "new", "app", "--name", "Cache the token"],
        "The token is fetched on every call.\n",
    );
    ok(&out, "iter task new --name with stdin");
    let task = home.task("Cache the token");
    assert_eq!(
        task.description.trim(),
        "The token is fetched on every call."
    );
    assert!(!home.root.join("editor.ran").exists());
}

/// R2: `--status wip` starts the task in progress.
#[test]
fn task_new_takes_a_status() {
    let home = home_with_editor("task-new-status");
    let out = home.run(&["task", "new", "app", "--name", "Now", "--status", "wip"]);
    ok(&out, "iter task new --status wip");
    assert_eq!(home.task("Now").status, TaskStatus::Wip);
}

/// R2: an empty or blank name is an error, and nothing is written: no task, no tag.
#[test]
fn task_new_with_an_empty_name_writes_nothing() {
    let home = home_with_editor("task-new-empty");
    let before = home.db().list::<Task>().expect("tasks").len();
    for name in ["", "   "] {
        let out = home.run(&["task", "new", "app", "--name", name, "--tag", "stray"]);
        assert!(
            !out.status.success(),
            "an empty name {name:?} was accepted: {}",
            text(&out.stdout)
        );
        let stderr = text(&out.stderr);
        // refused by iter (exit 1), not by the argument parser (exit 2, a usage line)
        assert_eq!(
            out.status.code(),
            Some(1),
            "refused as an empty name, not as an unknown flag: {stderr}"
        );
        assert!(
            !stderr.contains("unexpected argument") && !stderr.contains("Usage:"),
            "{stderr}"
        );
        assert!(
            stderr.contains("name"),
            "the error says the name is missing: {stderr}"
        );
    }
    assert_eq!(home.db().list::<Task>().expect("tasks").len(), before);
    assert!(home.tag_names().is_empty(), "a tag was made for nothing");
    assert!(!home.root.join("editor.ran").exists());
}

/// R2 (from the review): a tag is checked as `iter tag new` checks one, so a comma (which the web
/// forms read as a separator) is refused, and the refusal writes nothing: neither the task nor
/// the good tag given before it.
#[test]
fn task_new_with_a_bad_tag_writes_nothing() {
    let home = home_with_editor("task-new-bad-tag");
    let before = home.db().list::<Task>().expect("tasks").len();
    let out = home.run(&[
        "task", "new", "app", "--name", "Comma", "--tag", "fine", "--tag", "a,b",
    ]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert_eq!(home.db().list::<Task>().expect("tasks").len(), before);
    assert!(home.tag_names().is_empty(), "{:?}", home.tag_names());
    let out = home.run(&[
        "task",
        "edit",
        "app/Fix it",
        "--tag",
        "fine",
        "--tag",
        "a,b",
    ]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(home.tag_names().is_empty(), "{:?}", home.tag_names());
}

/// R2: without `--name`, `iter task new` opens the editor as before (here one that saves
/// nothing, so no task is made). Passes today; it guards the change.
#[test]
fn task_new_without_a_name_still_opens_the_editor() {
    let home = home_with_editor("task-new-editor");
    let before = home.db().list::<Task>().expect("tasks").len();
    let out = home.run(&["task", "new", "app"]);
    let stdout = ok(&out, "iter task new");
    assert!(stdout.contains("no changes"), "{stdout}");
    assert!(home.root.join("editor.ran").exists(), "the editor ran");
    assert_eq!(home.db().list::<Task>().expect("tasks").len(), before);
}

// ---- R3: `iter task edit --tag/--untag` ----

/// R3: `--tag` adds tags (making a missing one) and `--untag` takes one off, with no editor; the
/// rest of the task is left as it was. Fails today: the flags do not parse.
#[test]
fn task_edit_tags_and_untags_without_an_editor() {
    let home = home_with_editor("task-edit");
    let before = home.task("Fix it");
    let out = home.run(&[
        "task",
        "edit",
        "app/Fix it",
        "--tag",
        "bug",
        "--tag",
        "later",
    ]);
    ok(&out, "iter task edit --tag");
    assert_eq!(home.tags_of(&home.task("Fix it")), ["bug", "later"]);

    let out = home.run(&["task", "edit", "app/Fix it", "--untag", "later"]);
    ok(&out, "iter task edit --untag");
    let after = home.task("Fix it");
    assert_eq!(home.tags_of(&after), ["bug"]);
    assert_eq!(
        home.tag_names(),
        ["bug", "later"],
        "untagging leaves the tag itself"
    );
    assert_eq!(
        (
            &after.name,
            &after.description,
            after.status,
            after.project_id
        ),
        (
            &before.name,
            &before.description,
            before.status,
            before.project_id
        ),
        "only the tags changed"
    );
    assert!(
        !home.root.join("editor.ran").exists(),
        "--tag/--untag opened the editor"
    );
}

/// R3: both at once; a tag the task already has is not added twice.
#[test]
fn task_edit_tag_and_untag_together() {
    let home = home_with_editor("task-edit-both");
    ok(
        &home.run(&["task", "edit", "app/Fix it", "--tag", "idea"]),
        "iter task edit --tag idea",
    );
    let out = home.run(&[
        "task",
        "edit",
        "app/Fix it",
        "--tag",
        "bug",
        "--tag",
        "bug",
        "--untag",
        "idea",
    ]);
    ok(&out, "iter task edit --tag --untag");
    assert_eq!(home.tags_of(&home.task("Fix it")), ["bug"]);
}

// ---- R8: `iter instruction list/show` ----

fn instruction(dir: &Path, name: &str, text: &str) {
    let folder = dir.join("instructions");
    std::fs::create_dir_all(&folder).expect("an instructions folder");
    std::fs::write(folder.join(format!("{name}.md")), text).expect("an instruction");
}

/// R8 (#239): `iter instruction list` names each instruction with where it comes from and its
/// description; the nearest layer wins. Fails today: there is no `instruction` command.
#[test]
fn instruction_list_names_each_with_its_origin_and_description() {
    let home = Home::new("instr-list", None);
    instruction(
        &home.notes,
        "review",
        "---\ndescription: Reviews the diff\n---\nReview it carefully.\n",
    );
    instruction(
        &home.config,
        "review",
        "---\ndescription: The config's review\n---\nConfig review.\n",
    );
    instruction(
        &home.config,
        "plan",
        "---\ndescription: Plans the task\n---\nPlan it.\n",
    );
    let out = home
        .command(&["instruction", "list"])
        .env("ITER_TASK", "app/Fix it")
        .output()
        .expect("the iter binary runs");
    let stdout = ok(&out, "iter instruction list");
    let line = |name: &str| {
        stdout
            .lines()
            .find(|l| l.split_whitespace().next() == Some(name))
            .unwrap_or_else(|| panic!("no line for {name}: {stdout}"))
            .to_string()
    };
    let review = line("review");
    assert!(
        review.contains("project") && review.contains("Reviews the diff"),
        "{review}"
    );
    assert!(!stdout.contains("The config's review"), "{stdout}");
    let plan = line("plan");
    assert!(
        plan.contains("config") && plan.contains("Plans the task"),
        "{plan}"
    );
    assert_eq!(
        stdout.lines().filter(|l| l.contains("review")).count(),
        1,
        "one line per name: {stdout}"
    );
}

/// R8: `iter instruction show <name>` prints the nearest file's instruction; an unknown name is
/// an error.
#[test]
fn instruction_show_prints_the_nearest_one() {
    let home = Home::new("instr-show", None);
    instruction(
        &home.notes,
        "review",
        "---\ndescription: Reviews the diff\n---\nReview it carefully.\n",
    );
    instruction(&home.config, "review", "Config review.\n");
    let show = |name: &str| {
        home.command(&["instruction", "show", name])
            .env("ITER_TASK", "app/Fix it")
            .output()
            .expect("the iter binary runs")
    };
    let stdout = ok(&show("review"), "iter instruction show review");
    assert!(stdout.contains("Review it carefully."), "{stdout}");
    assert!(!stdout.contains("Config review."), "{stdout}");
    assert!(
        !show("nope").status.success(),
        "an unknown name is an error"
    );
}

// ---- task 340: the states of a task ----

/// Task `name` of project `app` (id 1), stored as `status`: its id.
fn add_task_as(home: &Home, name: &str, status: TaskStatus) -> i64 {
    home.db()
        .insert(&Task {
            status,
            ..fixtures::task(1, name)
        })
        .expect("task inserts")
}

/// The folder of task `id`: the project keeps its notes in `<home>/notes`.
fn task_folder(home: &Home, id: i64) -> PathBuf {
    home.notes.join("tasks").join(id.to_string())
}

/// An open subagent run on task `id`: running until it is closed, no process to watch.
fn start_subagent_run(home: &Home, id: i64) {
    use iter_core::agent::run::{Harness, RunRecord, Status};
    use iter_core::agent::taskdir::TaskDir;
    TaskDir::new(task_folder(home, id))
        .write_run(&RunRecord {
            n: 1,
            agent: Harness::Claude,
            model: "haiku".into(),
            effort: "low".into(),
            instruction: "develop".into(),
            wants_worktree: false,
            status: Status::Running,
            started: "2026-11-29 10:00:00".into(),
            ended: None,
            exit_code: None,
            branch: None,
            worktree: None,
            pid: None,
            subagent: true,
        })
        .expect("the run is written");
}

/// `Fix it` (1, queue), `Ship` (wip), `Agent` (queue, with an open subagent run) and `Old`
/// (done): the home and the ids of the last three.
fn home_with_states(tag: &str) -> (Home, [i64; 3]) {
    let home = Home::new(tag, None);
    let ship = add_task_as(&home, "Ship", TaskStatus::Wip);
    let agent = add_task_as(&home, "Agent", TaskStatus::Queue);
    let old = add_task_as(&home, "Old", TaskStatus::Done);
    start_subagent_run(&home, agent);
    (home, [ship, agent, old])
}

/// The line of `stdout` naming `label`.
fn line_of<'a>(stdout: &'a str, label: &str) -> &'a str {
    let found: Vec<&str> = stdout.lines().filter(|l| l.contains(label)).collect();
    assert_eq!(found.len(), 1, "one line names {label}:\n{stdout}");
    found[0]
}

fn words(line: &str) -> Vec<&str> {
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// R4: `iter internal agent <id> awaiting` leaves the marker `awaiting` in the task's folder,
/// `working` takes it away; both may run again and again; the stored status is not touched.
/// Fails today: there is no `iter internal agent`.
#[test]
fn internal_agent_writes_and_removes_the_awaiting_marker() {
    let home = Home::new("agent-marker", None);
    let marker = task_folder(&home, 1).join("awaiting");
    for _ in 0..2 {
        ok(
            &home.run(&["internal", "agent", "1", "awaiting"]),
            "iter internal agent 1 awaiting",
        );
        assert!(marker.is_file(), "the marker {}", marker.display());
    }
    assert_eq!(
        home.task("Fix it").status,
        TaskStatus::Queue,
        "storage unchanged"
    );
    for _ in 0..2 {
        ok(
            &home.run(&["internal", "agent", "1", "working"]),
            "iter internal agent 1 working",
        );
        assert!(!marker.exists(), "the marker is gone");
    }
    assert_eq!(
        home.task("Fix it").status,
        TaskStatus::Queue,
        "storage unchanged"
    );
}

/// R4: a hook must never break claude: an unknown task fails quietly, exit 0, nothing written.
/// Fails today: there is no `iter internal agent` (clap exits 2).
#[test]
fn internal_agent_on_an_unknown_task_exits_zero() {
    let home = Home::new("agent-unknown", None);
    for word in ["awaiting", "working"] {
        let out = home.run(&["internal", "agent", "999", word]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{word}:\n--- stdout\n{}\n--- stderr\n{}",
            text(&out.stdout),
            text(&out.stderr)
        );
        assert!(
            text(&out.stdout).trim().is_empty(),
            "quiet: {}",
            text(&out.stdout)
        );
    }
    assert!(
        !task_folder(&home, 999).exists(),
        "nothing made for a task that is not there"
    );
}

/// Task 344, round 5, decision 2: the hook command does not change; the binary itself reads the
/// hook's JSON from standard input (not a terminal here) and the marker holds the question, kind
/// first. Exit 0 and nothing on stdout. Fails today: standard input is never read, the marker is
/// empty.
#[test]
fn internal_agent_reads_the_hooks_payload_from_standard_input() {
    let home = Home::new("agent-payload", None);
    let marker = task_folder(&home, 1).join("awaiting");
    let out = home.run_with_input(
        &["internal", "agent", "1", "awaiting"],
        r#"{"session_id":"abc","hook_event_name":"Stop","stop_hook_active":false,"last_assistant_message":"Shall I use Postgres or SQLite?"}"#,
    );
    let stdout = ok(&out, "iter internal agent 1 awaiting < Stop payload");
    assert!(stdout.trim().is_empty(), "quiet: {stdout}");
    let raw = std::fs::read_to_string(&marker).expect("the marker");
    assert!(raw.starts_with("question\n"), "kind first: {raw:?}");
    assert!(
        raw.contains("Shall I use Postgres or SQLite?"),
        "the question: {raw:?}"
    );
}

/// A payload that is not JSON still marks the task, exit 0: a hook never breaks claude.
#[test]
fn internal_agent_with_garbage_on_standard_input_still_marks_the_task() {
    let home = Home::new("agent-garbage", None);
    let marker = task_folder(&home, 1).join("awaiting");
    let out = home.run_with_input(&["internal", "agent", "1", "awaiting"], "{{{ not json");
    ok(&out, "iter internal agent 1 awaiting < garbage");
    assert!(marker.is_file(), "the marker {}", marker.display());
}

// ---- task 343: the claude hooks name no task ----

/// R1 of task 343: `iter internal agent awaiting|working` with no task finds it like every
/// command does; here through `ITER_TASK`, which an agent's run sets (`session new` does not:
/// its claude is found through the worktree or the tmux session).
/// Fails today: the task is a required positional (clap exits 2, no marker).
#[test]
fn internal_agent_without_a_task_marks_the_task_of_iter_task() {
    let home = Home::new("agent-no-task-env", None);
    let marker = task_folder(&home, 1).join("awaiting");
    let out = home
        .command(&["internal", "agent", "awaiting"])
        .env("ITER_TASK", "app/Fix it")
        .output()
        .expect("the iter binary runs");
    ok(&out, "ITER_TASK=app/Fix it iter internal agent awaiting");
    assert!(marker.is_file(), "the marker {}", marker.display());
    let out = home
        .command(&["internal", "agent", "working"])
        .env("ITER_TASK", "app/Fix it")
        .output()
        .expect("the iter binary runs");
    ok(&out, "ITER_TASK=app/Fix it iter internal agent working");
    assert!(!marker.exists(), "the marker is gone");
}

/// Task 342 R3: a headless claude (`claude -p`, `CLAUDE_CODE_ENTRYPOINT=sdk-cli`, also `sdk-ts`,
/// `sdk-py`) in the same folder reads the same settings and fires the same hooks: `internal
/// agent` leaves the marker alone (none made by `awaiting`, an existing one kept by `working`),
/// exit 0, quiet. An interactive claude (`cli`) marks as before. Fails today: the env is not
/// read, so the headless Stop marks the task and its PreToolUse clears the marker.
#[test]
fn internal_agent_under_a_headless_claude_leaves_the_marker_alone() {
    let home = Home::new("agent-headless", None);
    let marker = task_folder(&home, 1).join("awaiting");
    // task 425 R1: a payload naming its transcript, which a headless claude must not record
    let transcript = home.root.join("claude").join("session.jsonl");
    std::fs::create_dir_all(transcript.parent().expect("a folder")).expect("the folder");
    std::fs::write(
        &transcript,
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Go.\"}}\n",
    )
    .expect("the transcript");
    let stop = serde_json::json!({
        "hook_event_name": "Stop",
        "last_assistant_message": "Done.",
        "transcript_path": transcript,
    })
    .to_string();
    let files = || -> Vec<String> {
        std::fs::read_dir(task_folder(&home, 1))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let run = |word: &str, entrypoint: &str| {
        use std::io::Write;
        let mut child = home
            .command(&["internal", "agent", word])
            .env("ITER_TASK", "app/Fix it")
            .env("CLAUDE_CODE_ENTRYPOINT", entrypoint)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the iter binary runs");
        child
            .stdin
            .take()
            .expect("a pipe")
            .write_all(stop.as_bytes())
            .expect("the input is written");
        let out = child.wait_with_output().expect("the iter binary ends");
        let stdout = ok(
            &out,
            &format!("CLAUDE_CODE_ENTRYPOINT={entrypoint} iter internal agent {word}"),
        );
        assert!(stdout.trim().is_empty(), "quiet: {stdout}");
    };
    for headless in ["sdk-cli", "sdk-ts", "sdk-py"] {
        run("awaiting", headless);
        assert!(!marker.exists(), "{headless}: no marker made");
        assert!(
            files().is_empty(),
            "{headless}: nothing recorded: {:?}",
            files()
        );
    }
    run("awaiting", "cli");
    assert!(marker.is_file(), "cli marks the task");
    // the record's name is the implementation's: anything beside the marker
    assert!(
        files().iter().any(|name| name != "awaiting"),
        "cli records the transcript: {:?}",
        files()
    );
    let contents = || -> Vec<(String, Vec<u8>)> {
        let mut all: Vec<(String, Vec<u8>)> = files()
            .into_iter()
            .map(|name| {
                let bytes = std::fs::read(task_folder(&home, 1).join(&name)).unwrap_or_default();
                (name, bytes)
            })
            .collect();
        all.sort();
        all
    };
    let before = std::fs::read_to_string(&marker).expect("the marker");
    let folder = contents();
    std::fs::write(
        &transcript,
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Go.\"}}\n{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Again.\"}}\n",
    )
    .expect("the transcript grows");
    for headless in ["sdk-cli", "sdk-ts", "sdk-py"] {
        run("working", headless);
        assert_eq!(
            std::fs::read_to_string(&marker).ok().as_deref(),
            Some(before.as_str()),
            "{headless}: the marker is kept as it was"
        );
        assert!(
            contents() == folder,
            "{headless}: the record is kept as it was"
        );
    }
    run("working", "cli");
    assert!(!marker.exists(), "cli clears the marker");
}

/// R1 of task 343: with no `ITER_TASK`, a hook run in a task's worktree marks that task.
/// Fails today: the task is a required positional.
#[test]
fn internal_agent_without_a_task_marks_the_task_whose_worktree_it_runs_in() {
    use iter_core::models::SessionConfig;
    let home = Home::new("agent-no-task-worktree", None);
    let worktree = home
        .root
        .join("code")
        .join(".iter-worktrees")
        .join("1-fix-it");
    std::fs::create_dir_all(&worktree).expect("the worktree folder");
    home.db()
        .insert(&SessionConfig {
            id: None,
            task_id: 1,
            tmux_session_name: None,
            github_branch: None,
            worktree_path: Some(worktree.display().to_string()),
        })
        .expect("the session-config inserts");
    let marker = task_folder(&home, 1).join("awaiting");
    let out = home
        .command(&["internal", "agent", "awaiting"])
        .current_dir(&worktree)
        .output()
        .expect("the iter binary runs");
    ok(&out, "iter internal agent awaiting, in the worktree");
    assert!(marker.is_file(), "the marker {}", marker.display());
}

/// R1 of task 343: a hook must never break claude: with no task to find (no `ITER_TASK`, not in
/// a worktree, no tmux) it says so on stderr, exits 0 and marks nothing. Fails today: clap
/// exits 2 on the missing task.
#[test]
fn internal_agent_without_a_task_and_nothing_to_find_exits_zero() {
    let home = Home::new("agent-no-task-none", None);
    for word in ["awaiting", "working"] {
        let out = home.run(&["internal", "agent", word]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{word}:\n--- stdout\n{}\n--- stderr\n{}",
            text(&out.stdout),
            text(&out.stderr)
        );
        assert!(
            text(&out.stdout).trim().is_empty(),
            "quiet: {}",
            text(&out.stdout)
        );
        assert!(
            !text(&out.stderr).trim().is_empty(),
            "{word}: a line on stderr says no task was found"
        );
    }
    assert!(
        !task_folder(&home, 1).join("awaiting").exists(),
        "no task was marked"
    );
}

/// Decision 3: `iter session last <task>` exists and, for a task with a marker but no tmux
/// session (so not waiting: the state needs the session), says `<label> is not waiting.`, exit
/// 0. Fails today: there is no `session last` (clap exits 2).
#[test]
fn session_last_on_a_task_with_no_session_says_it_is_not_waiting() {
    let home = Home::new("session-last", None);
    let folder = task_folder(&home, 1);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("awaiting"), "question\nWhich one?").unwrap();
    let stdout = ok(
        &home.run(&["session", "last", "app/Fix it"]),
        "iter session last app/Fix it",
    );
    assert_eq!(stdout.trim(), "app/Fix it #1 is not waiting.");
}

/// R10: `iter task list` prints each task with its state, the word `--status` takes (no tmux
/// here, so nothing is live): done tasks too. Fails today: it prints the labels only.
#[test]
fn task_list_prints_each_task_with_its_state() {
    let (home, [ship, agent, old]) = home_with_states("list-text");
    for args in [&["task", "list"][..], &["task", "list", "--format", "text"]] {
        let stdout = ok(&home.run(args), &format!("iter {args:?}"));
        for (label, state) in [
            ("app/Fix it #1".to_string(), "queue"),
            (format!("app/Ship #{ship}"), "wip"),
            (format!("app/Agent #{agent}"), "running"),
            (format!("app/Old #{old}"), "done"),
        ] {
            let line = line_of(&stdout, &label);
            assert!(words(line).contains(&state), "{label} is {state}: {line:?}");
        }
    }
}

/// R10: `--format json` and `--format yaml` give the same list as data: each task with its
/// `status`.
#[test]
fn task_list_as_json_and_yaml_carries_the_state() {
    let (home, [ship, agent, old]) = home_with_states("list-data");
    let json = ok(
        &home.run(&["task", "list", "--format", "json"]),
        "iter task list --format json",
    );
    let json: serde_json::Value =
        serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}: {json}"));
    let yaml = ok(
        &home.run(&["task", "list", "--format", "yaml"]),
        "iter task list --format yaml",
    );
    let yaml: serde_json::Value =
        serde_yaml::from_str(&yaml).unwrap_or_else(|e| panic!("{e}: {yaml}"));
    assert_eq!(json, yaml, "the same answer");
    let items = json
        .as_array()
        .unwrap_or_else(|| panic!("a list: {json:#}"));
    assert_eq!(items.len(), 4, "{json:#}");
    let status_of = |name: &str, id: i64| {
        let item = items
            .iter()
            .find(|i| i.to_string().contains(name) && i.to_string().contains(&id.to_string()))
            .unwrap_or_else(|| panic!("{name} in {json:#}"));
        item["status"].as_str().map(String::from)
    };
    assert_eq!(status_of("Fix it", 1).as_deref(), Some("queue"));
    assert_eq!(status_of("Ship", ship).as_deref(), Some("wip"));
    assert_eq!(status_of("Agent", agent).as_deref(), Some("running"));
    assert_eq!(status_of("Old", old).as_deref(), Some("done"));
}

/// R10: `--status` takes the new states and filters by the state a task is in now: `running`
/// finds the task an agent works on, which `queue` then leaves out. Fails today: `running` is
/// not a status.
#[test]
fn task_list_filters_by_the_state_now() {
    let (home, [ship, agent, old]) = home_with_states("list-filter");
    let listed = |status: &str| {
        ok(
            &home.run(&["task", "list", "--status", status]),
            &format!("iter task list --status {status}"),
        )
    };
    let running = listed("running");
    assert!(
        running.contains(&format!("app/Agent #{agent}")),
        "{running}"
    );
    for other in ["Fix it", "Ship", "Old"] {
        assert!(
            !running.contains(other),
            "{other} is not running: {running}"
        );
    }
    let queue = listed("queue");
    assert!(queue.contains("app/Fix it #1"), "{queue}");
    assert!(
        !queue.contains("Agent"),
        "a running task is not queued: {queue}"
    );
    let wip = listed("wip");
    assert!(wip.contains(&format!("app/Ship #{ship}")), "{wip}");
    let done = listed("done");
    assert!(
        done.contains(&format!("app/Old #{old}")) && !done.contains("Ship"),
        "{done}"
    );
    for state in ["live", "awaiting"] {
        let none = listed(state);
        assert!(
            !none.contains("app/"),
            "nothing is {state} without tmux: {none}"
        );
    }
    assert!(
        !home
            .run(&["task", "list", "--status", "sleeping"])
            .status
            .success(),
        "an unknown state is an error"
    );
}

/// R9: the graph an agent asks through `iter wiki sparql` holds the state iter computes, not
/// only the stored one: the task with a working run is `running`. Fails today: there are no
/// task nodes in a project's wiki.
#[test]
fn the_wiki_graph_of_a_project_holds_its_tasks_states() {
    let (home, [_, agent, _]) = home_with_states("wiki-states");
    let stdout = ok(
        &home.run(&[
            "wiki",
            "sparql",
            "--project",
            "app",
            "--format",
            "json",
            "SELECT ?label ?status WHERE { ?t a iter:Task ; rdfs:label ?label ; iter:status ?status }",
        ]),
        "iter wiki sparql",
    );
    let answer: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    let flat = answer.to_string();
    for (label, state) in [
        ("Fix it", "queue"),
        ("Ship", "wip"),
        ("Agent", "running"),
        ("Old", "done"),
    ] {
        assert!(
            flat.contains(&format!("[\"{label}\",\"{state}\"]")),
            "{label} is {state} (task {agent} runs): {answer:#}"
        );
    }
}

/// Task 346 (R6, R8): `iter mcp` as an MCP client runs it, in a scratch home. Standard output is
/// the protocol: every line of it is JSON-RPC, whatever the tools did (a tool that printed would
/// break the client). A task made through the tool is in the database the CLI reads. Fails today:
/// there is no `mcp` command.
#[test]
#[cfg(feature = "mcp")]
fn iter_mcp_speaks_json_rpc_on_stdout_and_only_that() {
    let home = Home::new("mcp", None);
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"task_list","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"task_create","arguments":{"project":"app","name":"From MCP","tags":["mcp"]}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"task_info","arguments":{"task":"app/From MCP"}}}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"task_done","arguments":{"task":"app/From MCP"}}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"task_info","arguments":{}}}"#,
    ];
    let output = home.run_with_input(&["mcp"], &(requests.join("\n") + "\n"));
    assert!(
        output.status.success(),
        "iter mcp ends with its input: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let answers: Vec<serde_json::Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: not JSON-RPC: {l:?}")))
        .collect();
    assert!(answers.iter().all(|a| a["jsonrpc"] == "2.0"), "{stdout}");
    assert_eq!(
        answers.len(),
        7,
        "one answer per request, none for the notification: {stdout}"
    );
    let by_id = |id: i64| {
        answers
            .iter()
            .find(|a| a["id"] == id)
            .unwrap_or_else(|| panic!("no answer {id}: {stdout}"))
    };
    assert!(by_id(1)["result"]["capabilities"]["tools"].is_object());
    assert!(
        by_id(2)["result"]["tools"]
            .as_array()
            .is_some_and(|t| !t.is_empty())
    );
    let listed = by_id(3)["result"]["content"][0]["text"].as_str().unwrap();
    assert!(listed.contains("Fix it"), "{listed}");
    assert_ne!(
        by_id(4)["result"]["isError"],
        serde_json::json!(true),
        "{}",
        by_id(4)
    );
    assert!(
        by_id(5)["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("From MCP")
    );
    assert_ne!(
        by_id(6)["result"]["isError"],
        serde_json::json!(true),
        "{}",
        by_id(6)
    );
    assert_eq!(
        by_id(7)["result"]["isError"],
        serde_json::json!(true),
        "no current task to fall back to"
    );
    // what the tool wrote is what the CLI reads
    let made = home.task("From MCP");
    assert_eq!(made.status, TaskStatus::Done);
    let listed = ok(&home.run(&["task", "list"]), "iter task list");
    assert!(
        listed.contains("app/From MCP") && listed.contains("done"),
        "{listed}"
    );
}

// ---- task 345: `--subagent` prints a fetch line ----

/// R1 of task 345: `iter task solve <task> -i <instr> --subagent` prints one line on standard
/// output, the command that fetches the run's prompt, naming the task by its id; standard error
/// keeps the run number and how to close it. Fails today: standard output is the whole prompt.
#[test]
fn solve_subagent_prints_one_line_that_fetches_the_prompt() {
    let home = Home::new("subagent-line", None);
    instruction(
        &home.notes,
        "t-fetch",
        "Work on {{task.name}}.\n\nA second paragraph, so the prompt is several lines.\n",
    );
    let out = home.run(&["task", "solve", "app/Fix it", "-i", "t-fetch", "--subagent"]);
    let stdout = ok(&out, "iter task solve --subagent");
    assert_eq!(
        stdout.trim_end(),
        "Run `iter task prompt '#1' --run 1` and follow the prompt it prints.",
        "one line, the fetch command"
    );
    let stderr = text(&out.stderr);
    assert!(stderr.contains("run 1"), "{stderr}");
    assert!(stderr.contains("line below"), "{stderr}");
    assert!(
        stderr.contains("iter task runs --close 1 --status done"),
        "{stderr}"
    );
    // the prompt itself is stored, as before
    let stored = task_folder(&home, 1).join("runs/1.prompt.md");
    let prompt = std::fs::read_to_string(&stored).expect("the run's prompt is stored");
    assert!(prompt.contains("Work on Fix it."), "{prompt}");
}

/// R2 of task 345: `iter task prompt <task> --run <n>` prints run n's stored prompt, as `solve
/// --subagent` used to print it; an unknown run is an error naming it; `--run` takes no `-i`.
/// Fails today: there is no `--run` flag (clap exits 2).
#[test]
fn task_prompt_run_prints_the_stored_prompt() {
    let home = Home::new("prompt-run", None);
    instruction(
        &home.notes,
        "t-fetch",
        "Work on {{task.name}}.\n\nA second paragraph.\n",
    );
    ok(
        &home.run(&["task", "solve", "app/Fix it", "-i", "t-fetch", "--subagent"]),
        "iter task solve --subagent",
    );
    let stored = std::fs::read_to_string(task_folder(&home, 1).join("runs/1.prompt.md"))
        .expect("the run's prompt is stored");
    // the line `--subagent` printed, as the subagent runs it
    let stdout = ok(
        &home.run(&["task", "prompt", "#1", "--run", "1"]),
        "iter task prompt '#1' --run 1",
    );
    assert_eq!(stdout.trim_end(), stored.trim_end());
    let unknown = home.run(&["task", "prompt", "#1", "--run", "99"]);
    assert!(!unknown.status.success(), "run 99 does not exist");
    let stderr = text(&unknown.stderr);
    assert!(stderr.contains("99"), "the error names the run: {stderr}");
    for words in [
        &["task", "prompt", "#1"][..],
        &["task", "prompt", "#1", "--run", "1", "-i", "t-fetch"],
        &["task", "prompt", "#1", "--run", "1", "--no-onboarding"],
    ] {
        let out = home.run(words);
        assert!(
            !out.status.success(),
            "`iter {}` should be refused",
            words.join(" ")
        );
    }
}

/// R3 of task 373: the listen writes a closing ingest's pid in `<transcripts>/ingest.pid` when it
/// spawns it, so an `iter wiki ingest --transcript` that leaves before its run (here: the notes
/// are not in git) must take that line away, or the chat says Ingesting for as long as that pid
/// is reused. A shell writes its own pid in the marker and `exec`s the binary (same pid), as the
/// parent's hand-off would. Fails today: the hold is taken only after the git and busy checks, so
/// an early exit never adopts, nor drops, the line.
#[test]
fn a_transcript_ingest_that_leaves_early_leaves_no_line_in_the_marker() {
    let home = Home::new("ingest-early", None);
    let transcripts = home.config.join("transcripts");
    std::fs::create_dir_all(&transcripts).unwrap();
    let marker = transcripts.join("ingest.pid");
    let talk = home.root.join("talk.md");
    std::fs::write(&talk, "# A talk\n\n**me:** hi\n").unwrap();
    let iter = home.command(&[]);
    let mut shell = Command::new("sh");
    shell
        .args([
            "-c",
            r#"echo $$ >> "$1"; shift; exec "$@""#,
            "sh",
            &marker.display().to_string(),
            env!("CARGO_BIN_EXE_iter"),
            "wiki",
            "ingest",
            "--project=app",
            &format!("--transcript={}", talk.display()),
        ])
        .current_dir(&home.root)
        .stdin(Stdio::null());
    for (key, value) in iter.get_envs() {
        match value {
            Some(value) => shell.env(key, value),
            None => shell.env_remove(key),
        };
    }
    let out = shell.output().expect("the shell runs");
    assert!(
        !out.status.success(),
        "notes without git are refused:\n{}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    let left = std::fs::read_to_string(&marker).unwrap_or_default();
    assert!(
        left.trim().is_empty(),
        "the ingest left its line: {left:?} ({})",
        text(&out.stderr)
    );
}
