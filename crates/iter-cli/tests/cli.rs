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
            // task 184: the editor is chosen from these before (ITER_EDITOR) or after (VISUAL,
            // EDITOR) the config's `editor`; the caller's must not pick one here
            .env_remove("ITER_EDITOR")
            .env_remove("VISUAL")
            .env_remove("EDITOR")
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

    /// Runs `iter <args>` with `editor` as `ITER_EDITOR`.
    fn run_with_editor(&self, args: &[&str], editor: impl AsRef<std::ffi::OsStr>) -> Output {
        self.command(args)
            .env("ITER_EDITOR", editor)
            .output()
            .expect("the iter binary runs")
    }

    /// Runs `iter task edit app/Fix it <flags>`.
    fn edit_fix_it(&self, flags: &[&str]) -> Output {
        self.run(&[&["task", "edit", "app/Fix it"], flags].concat())
    }

    /// [`Home::edit_fix_it`] with `input` on standard input.
    fn edit_fix_it_with_input(&self, flags: &[&str], input: &str) -> Output {
        self.run_with_input(&[&["task", "edit", "app/Fix it"], flags].concat(), input)
    }

    /// `task info app/Fix it` as `-f json` and as `-f yaml`, both parsed.
    fn info_json_and_yaml(&self) -> (serde_json::Value, serde_json::Value) {
        let report = |format| {
            ok(
                &self.run(&["task", "info", "app/Fix it", "-f", format]),
                format,
            )
        };
        let yaml = serde_yaml::from_str(&report("yaml")).expect("the yaml report parses");
        (json_of(&report("json")), yaml)
    }

    /// Makes `script` the config's `editor:`.
    fn use_editor(&self, script: &Path) {
        std::fs::write(
            self.config.join("iter.yaml"),
            format!("editor: {}\n", script.display()),
        )
        .expect("a scratch iter.yaml");
    }

    /// Runs `iter <args>` with `input` on standard input.
    fn run_with_input(&self, args: &[&str], input: &str) -> Output {
        self.output_with_input(self.command(args), input)
    }

    /// Runs `command` with `input` on standard input, handed over as a file written before the
    /// child starts (task 500): a pipe written after spawn fails with BrokenPipe when the child
    /// has already exited without reading it, which a loaded machine makes happen.
    fn output_with_input(&self, mut command: Command, input: &str) -> Output {
        let path = self.root.join(".stdin");
        std::fs::write(&path, input).expect("the input is written");
        let file = std::fs::File::open(&path).expect("the input opens");
        command
            .stdin(Stdio::from(file))
            .output()
            .expect("the iter binary runs")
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

/// Asserts `out` exited with `code`; its standard error.
fn exits(out: &Output, code: i32) -> String {
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(code), "{stderr}");
    stderr
}

/// Asserts `out` printed the "no changes" line.
fn says_no_changes(out: &Output) {
    let stdout = text(&out.stdout);
    assert!(stdout.contains("no changes"), "{stdout}");
}

/// An executable shell script at `<home>/<file>`, `body` under the `#!/bin/sh` line.
fn script(home: &Home, file: &str, body: &str) -> PathBuf {
    let path = home.root.join(file);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("the script");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("executable");
    path
}

/// A home whose `editor:` is a script that writes down its arguments (`<home>/editor.ran`) and
/// changes nothing.
fn home_with_editor(tag: &str) -> Home {
    let home = Home::new(tag, None);
    home.use_editor(&recorder(&home, "editor"));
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
/// nothing, so no task is made). Task 184 R5: saving nothing is exit 2, the line still printed.
#[test]
fn task_new_without_a_name_still_opens_the_editor() {
    let home = home_with_editor("task-new-editor");
    let before = home.db().list::<Task>().expect("tasks").len();
    let out = home.run(&["task", "new", "app"]);
    assert_eq!(out.status.code(), Some(2), "no change is exit 2");
    let stdout = text(&out.stdout);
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
            permissions: None,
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
        let mut command = home.command(&["internal", "agent", word]);
        command
            .env("ITER_TASK", "app/Fix it")
            .env("CLAUDE_CODE_ENTRYPOINT", entrypoint);
        let out = home.output_with_input(command, &stop);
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

// ---- task 184: agent-friendly create/edit (R1-R9 of the sketch `plan`) ----

/// A script `<home>/<name>.sh` that writes its arguments to `<home>/<name>.ran` and changes
/// nothing: an editor that saves nothing, telling whether it was the one run.
fn recorder(home: &Home, name: &str) -> PathBuf {
    let ran = home.root.join(format!("{name}.ran"));
    let body = format!("printf '%s\\n' \"$@\" >> '{}'", ran.display());
    script(home, &format!("{name}.sh"), &body)
}

fn ran(home: &Home, name: &str) -> bool {
    home.root.join(format!("{name}.ran")).exists()
}

/// A home whose `editor:` copies the buffer it is given to `<home>/buffer.md` and saves nothing:
/// how a test gets the exact buffer `task edit` / `project edit` open.
fn home_with_capturing_editor(tag: &str) -> Home {
    let home = Home::new(tag, None);
    let body = format!("cp \"$1\" '{}'", home.root.join("buffer.md").display());
    home.use_editor(&script(&home, "capture.sh", &body));
    home
}

/// The buffer the capturing editor was last given.
fn captured(home: &Home) -> String {
    std::fs::read_to_string(home.root.join("buffer.md")).expect("the editor got a buffer")
}

fn json_of(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: not JSON: {stdout:?}"))
}

/// What a field flag may change of `Fix it`: compared before and after a refused or dry call.
fn fields(task: &Task) -> String {
    format!(
        "{} | {} | {:?} | {:?} | {:?} | {} | {:?}",
        task.name,
        task.description,
        task.status,
        task.start_time,
        task.duration,
        task.branch_prefix,
        task.github_issue
    )
}

/// R1: `--status` alone changes the status and nothing else (name, description, tags), with no
/// editor. Fails today: `task edit` has no `--status` (clap refuses it).
#[test]
fn task_edit_status_changes_only_the_status() {
    let home = home_with_editor("t184-edit-status");
    ok(
        &home.edit_fix_it(&["--tag", "bug"]),
        "iter task edit --tag bug",
    );
    ok(
        &home.edit_fix_it(&["--status", "wip"]),
        "iter task edit --status wip",
    );
    let after = home.task("Fix it");
    assert_eq!(after.status, TaskStatus::Wip);
    assert_eq!(after.description, "Retries hammer the api.");
    assert_eq!(home.tags_of(&after), ["bug"], "the tags are kept");
    assert!(!ran(&home, "editor"), "--status opened the editor");
}

/// R1: `--description-file -` reads the description from standard input, `--description-file
/// <path>` from a file. Fails today: no such flag.
#[test]
fn task_edit_description_from_stdin_and_from_a_file() {
    let home = home_with_editor("t184-edit-desc");
    let out =
        home.edit_fix_it_with_input(&["--description-file", "-"], "Retries need a backoff.\n");
    ok(&out, "iter task edit --description-file -");
    assert_eq!(
        home.task("Fix it").description.trim(),
        "Retries need a backoff."
    );
    let file = home.root.join("desc.md");
    std::fs::write(&file, "From a file.\n").expect("a description file");
    let out = home.edit_fix_it(&["--description-file", &file.display().to_string()]);
    ok(&out, "iter task edit --description-file <path>");
    let after = home.task("Fix it");
    assert_eq!(after.description.trim(), "From a file.");
    assert_eq!(after.status, TaskStatus::Queue, "only the description");
    assert!(!ran(&home, "editor"));
}

/// R1: the schedule, the branch prefix and the issue are set by flags, and `none` clears the
/// three optional ones. Fails today: none of the flags exists.
#[test]
fn task_edit_sets_and_clears_the_schedule_branch_and_issue() {
    let home = home_with_editor("t184-edit-schedule");
    let out = home.edit_fix_it(&[
        "--start-time",
        "2026-12-03 09:00",
        "--duration",
        "1:30",
        "--branch-prefix",
        "fix/",
        "--issue",
        "42",
    ]);
    ok(
        &out,
        "iter task edit --start-time --duration --branch-prefix --issue",
    );
    let after = home.task("Fix it");
    assert_eq!(
        after.start_time,
        iter_core::models::parse_start_time("2026-12-03 09:00")
    );
    assert_eq!(after.duration.map(|d| d.minutes()), Some(90));
    assert_eq!(after.branch_prefix, "fix/");
    assert_eq!(after.github_issue, Some(42));
    assert_eq!(after.name, "Fix it");

    let out = home.edit_fix_it(&[
        "--start-time",
        "none",
        "--duration",
        "none",
        "--issue",
        "none",
    ]);
    ok(&out, "iter task edit ... none");
    let cleared = home.task("Fix it");
    assert_eq!(
        (cleared.start_time, cleared.duration, cleared.github_issue),
        (None, None, None)
    );
    assert_eq!(cleared.branch_prefix, "fix/", "left as it was");
    assert!(!ran(&home, "editor"));
}

/// R1: `--name` and `--untag` in one call. Fails today: `--name` is not a flag of `task edit`.
#[test]
fn task_edit_renames_and_untags_in_one_call() {
    let home = home_with_editor("t184-edit-name");
    ok(
        &home.edit_fix_it(&["--tag", "idea"]),
        "iter task edit --tag idea",
    );
    let out = home.edit_fix_it(&["--name", "Fix it well", "--untag", "idea"]);
    ok(&out, "iter task edit --name --untag");
    let after = home.task("Fix it well");
    assert!(
        home.tags_of(&after).is_empty(),
        "{:?}",
        home.tags_of(&after)
    );
    assert_eq!(after.description, "Retries hammer the api.");
}

/// R2: `task new --name` takes the schedule, the branch prefix, a description file and `--status
/// done`. Fails today: those flags do not exist and `--status` takes only queue or wip.
#[test]
fn task_new_takes_the_schedule_and_a_description_file() {
    let home = home_with_editor("t184-new-fields");
    let file = home.root.join("desc.md");
    std::fs::write(&file, "Written down.\n").expect("a description file");
    let file = file.display().to_string();
    let out = home.run(&[
        "task",
        "new",
        "app",
        "--name",
        "Planned",
        "--description-file",
        &file,
        "--start-time",
        "2026-12-03 09:00",
        "--duration",
        "0:45",
        "--branch-prefix",
        "fix/",
        "--status",
        "done",
    ]);
    ok(&out, "iter task new with every field");
    let task = home.task("Planned");
    assert_eq!(task.description.trim(), "Written down.");
    assert_eq!(
        task.start_time,
        iter_core::models::parse_start_time("2026-12-03 09:00")
    );
    assert_eq!(task.duration.map(|d| d.minutes()), Some(45));
    assert_eq!(task.branch_prefix, "fix/");
    assert_eq!(task.status, TaskStatus::Done);
    assert!(!ran(&home, "editor"));
}

/// R3 and R5: the buffer the editor is given, changed and handed back with `--from-file -`, is
/// saved as an editor save is; handed back unchanged it is no change (exit 2); `--from-file
/// <path>` makes a new task from a buffer; `--from-file` with a field flag is refused. Fails
/// today: `--from-file` is not a flag.
#[test]
fn task_from_file_round_trips_the_editor_buffer() {
    let home = home_with_capturing_editor("t184-from-file");
    // the buffer, as the editor gets it (saved unchanged, so nothing is written)
    home.run(&["task", "edit", "app/Fix it"]);
    let buffer = captured(&home);
    assert!(buffer.contains("status: queue"), "{buffer}");

    let out = home.edit_fix_it_with_input(&["--from-file", "-"], &buffer);
    exits(&out, 2); // the buffer as it is changes nothing
    says_no_changes(&out);

    let changed = format!(
        "{}Also cap them.\n",
        buffer.replace("status: queue", "status: wip")
    );
    let out = home.edit_fix_it_with_input(&["--from-file", "-"], &changed);
    ok(&out, "iter task edit --from-file -");
    let after = home.task("Fix it");
    assert_eq!(after.status, TaskStatus::Wip);
    assert!(
        after.description.contains("Also cap them."),
        "{}",
        after.description
    );

    let new_buffer = home.root.join("new.md");
    std::fs::write(
        &new_buffer,
        buffer.replace("name: Fix it", "name: From a buffer"),
    )
    .expect("a buffer file");
    let out = home.run(&[
        "task",
        "new",
        "app",
        "--from-file",
        &new_buffer.display().to_string(),
    ]);
    ok(&out, "iter task new --from-file <path>");
    assert_eq!(
        home.task("From a buffer").description,
        "Retries hammer the api."
    );

    let out = home.edit_fix_it_with_input(&["--from-file", "-", "--name", "Other"], &changed);
    assert!(!out.status.success(), "--from-file with --name was taken");
    assert_eq!(home.tasks_named("Other").len(), 0);
}

/// R3: `project edit --from-file -` saves a changed project buffer. Fails today: no such flag.
#[test]
fn project_edit_from_file_saves_the_buffer() {
    let home = home_with_capturing_editor("t184-project-from-file");
    std::fs::create_dir_all(home.root.join("code")).expect("the project's folder");
    home.run(&["project", "edit", "app"]);
    let buffer = captured(&home);
    let changed = format!("{}Kept for the api.\n", buffer);
    let out = home.run_with_input(&["project", "edit", "app", "--from-file", "-"], &changed);
    ok(&out, "iter project edit --from-file -");
    let project = home
        .db()
        .list::<Project>()
        .expect("projects")
        .into_iter()
        .find(|p| p.name == "app")
        .expect("the project");
    assert_eq!(project.description.trim(), "Kept for the api.");
}

/// R4: `ITER_EDITOR` wins over the config's `editor`. Fails today: the config's editor runs.
#[test]
fn iter_editor_wins_over_the_configured_editor() {
    let home = home_with_editor("t184-iter-editor");
    let mine = recorder(&home, "mine");
    let out = home.run_with_editor(&["task", "edit", "app/Fix it"], &mine);
    assert!(out.status.code().is_some(), "{}", text(&out.stderr));
    assert!(ran(&home, "mine"), "ITER_EDITOR was not run");
    assert!(!ran(&home, "editor"), "the configured editor ran");
}

/// R4: with no `editor` in iter.yaml, `$VISUAL` is run, else `$EDITOR`, else `nvim` (here a fake
/// one first on `PATH`). Fails today: `nvim` always runs.
#[test]
fn visual_then_editor_then_nvim_when_the_config_names_none() {
    let home = Home::new("t184-visual", None);
    let bin = home.root.join("bin");
    std::fs::create_dir_all(&bin).expect("a bin folder");
    let fake_nvim = recorder(&home, "nvim");
    std::fs::rename(&fake_nvim, bin.join("nvim")).expect("a fake nvim");
    let visual = recorder(&home, "visual");
    let editor = recorder(&home, "editor");
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let edit = |envs: &[(&str, &Path)]| {
        let mut command = home.command(&["task", "edit", "app/Fix it"]);
        command.env("PATH", &path);
        for (key, value) in envs {
            command.env(key, value);
        }
        command.output().expect("the iter binary runs")
    };

    edit(&[("VISUAL", &visual), ("EDITOR", &editor)]);
    assert!(ran(&home, "visual"), "$VISUAL was not run");
    assert!(!ran(&home, "editor") && !ran(&home, "nvim"));

    edit(&[("EDITOR", &editor)]);
    assert!(ran(&home, "editor"), "$EDITOR was not run");
    assert!(!ran(&home, "nvim"));

    edit(&[]);
    assert!(ran(&home, "nvim"), "nvim is the last default");
}

/// R5: field flags that change nothing, and an editor that saves nothing (`ITER_EDITOR=true`),
/// are exit 2 with the "no changes" line. Fails today: `--status` does not parse, and an
/// unchanged editor is exit 0.
#[test]
fn no_change_is_exit_two() {
    let home = home_with_editor("t184-no-change");
    let out = home.edit_fix_it(&["--status", "queue"]);
    exits(&out, 2);
    says_no_changes(&out);

    let out = home.run_with_editor(&["task", "edit", "app/Fix it"], "true");
    exits(&out, 2);
    says_no_changes(&out);
}

/// R6: `-f json` on `task new` and `task edit` prints `{id, task, name, project, status, tags,
/// changed}`; on `task info` it is the YAML report as JSON. Fails today: no `-f` on new/edit,
/// no `json` for info.
#[test]
fn json_output_of_new_edit_and_info() {
    let home = home_with_editor("t184-json");
    let out = home.run(&[
        "task", "new", "app", "--name", "Json", "--tag", "x", "-f", "json",
    ]);
    let made = json_of(&ok(&out, "iter task new -f json"));
    let id = home.task("Json").id.expect("stored");
    assert_eq!(made["id"], id);
    assert_eq!(made["task"], format!("app/Json #{id}"));
    assert_eq!(made["name"], "Json");
    assert_eq!(made["project"], "app");
    assert_eq!(made["status"], "queue");
    assert_eq!(made["tags"], serde_json::json!(["x"]));
    assert!(made.get("changed").is_some(), "{made}");

    let out = home.run(&["task", "edit", "app/Json", "--status", "wip", "-f", "json"]);
    let edited = json_of(&ok(&out, "iter task edit -f json"));
    assert_eq!(edited["id"], id);
    assert_eq!(edited["status"], "wip");
    assert!(edited.get("changed").is_some(), "{edited}");

    let (json, yaml) = home.info_json_and_yaml();
    assert_eq!(json, yaml, "info's json is its yaml report");
}

/// R7: a bad status, start time or duration is exit 1 (refused by iter, not clap), stderr names
/// the flag, and nothing is written, on `edit` and on `new`; a bad tag beside `--name` leaves the
/// name too. With `-f json` the error is `{error, field}` on stderr. Fails today: the flags do not
/// parse (clap, exit 2).
#[test]
fn bad_values_name_their_field_and_write_nothing() {
    let home = home_with_editor("t184-bad");
    let before = fields(&home.task("Fix it"));
    let tasks = home.db().list::<Task>().expect("tasks").len();
    for (flag, value) in [
        ("--status", "bogus"),
        ("--start-time", "tomorrow"),
        ("--duration", "abc"),
    ] {
        for args in [
            vec!["task", "edit", "app/Fix it", flag, value],
            vec!["task", "new", "app", "--name", "Bad", flag, value],
        ] {
            let stderr = exits(&home.run(&args), 1);
            assert!(
                stderr.contains(flag),
                "{args:?}: the error names {flag}: {stderr}"
            );
            assert!(
                !stderr.contains("Usage:"),
                "{args:?}: refused by clap: {stderr}"
            );
        }
    }
    exits(&home.edit_fix_it(&["--name", "Renamed", "--tag", "a,b"]), 1);
    assert_eq!(fields(&home.task("Fix it")), before, "nothing was written");
    assert_eq!(home.db().list::<Task>().expect("tasks").len(), tasks);

    let error = json_of(&exits(
        &home.edit_fix_it(&["--duration", "abc", "-f", "json"]),
        1,
    ));
    assert!(
        error["error"].as_str().is_some_and(|e| !e.is_empty()),
        "{error}"
    );
    assert!(
        error["field"]
            .as_str()
            .is_some_and(|f| f.contains("duration")),
        "{error}"
    );
}

/// R8: `--dry-run` validates and prints what would be saved, writes nothing; exit 0 if it would
/// change, 2 if not. Fails today: no `--dry-run`.
#[test]
fn dry_run_prints_and_writes_nothing() {
    let home = home_with_editor("t184-dry-run");
    let before = fields(&home.task("Fix it"));
    let stdout = ok(
        &home.edit_fix_it(&["--status", "wip", "--dry-run"]),
        "iter task edit --dry-run",
    );
    assert!(stdout.contains("wip"), "the would-be status: {stdout}");
    assert_eq!(fields(&home.task("Fix it")), before);

    let out = home.edit_fix_it(&["--status", "wip", "--dry-run", "-f", "json"]);
    let would = json_of(&ok(&out, "iter task edit --dry-run -f json"));
    assert_eq!(would["dry_run"], true, "{would}");
    assert_eq!(would["status"], "wip", "{would}");
    assert_eq!(fields(&home.task("Fix it")), before);

    exits(&home.edit_fix_it(&["--status", "queue", "--dry-run"]), 2);

    let out = home.run(&["task", "new", "app", "--name", "Maybe", "--dry-run"]);
    ok(&out, "iter task new --dry-run");
    assert!(
        home.tasks_named("Maybe").is_empty(),
        "a dry run made the task"
    );
}

/// R9: `task new --name` with a title the project already has is refused, naming the existing
/// task's id; `--duplicate` makes it anyway. Fails today: a second `Fix it` is made.
#[test]
fn a_second_task_with_the_same_title_is_refused() {
    let home = home_with_editor("t184-duplicate");
    let id = home.task("Fix it").id.expect("stored");
    let stderr = exits(&home.run(&["task", "new", "app", "--name", "Fix it"]), 1);
    assert!(stderr.contains("already exists"), "{stderr}");
    assert!(
        stderr.contains(&format!("#{id}")),
        "the existing id: {stderr}"
    );
    assert_eq!(home.tasks_named("Fix it").len(), 1);

    let out = home.run(&["task", "new", "app", "--name", "Fix it", "--duplicate"]);
    ok(&out, "iter task new --duplicate");
    assert_eq!(home.tasks_named("Fix it").len(), 2);
}

// ---- task 431: the small opens of task 184 (R2, R3 of the sketch `plan`) ----

/// R2 of task 431: the duplicate refusal names the way past it as the CLI spells it,
/// `--duplicate`, and still names the existing task. Fails today: the core words it "with
/// duplicate", the MCP argument's name.
#[test]
fn the_duplicate_refusal_names_the_duplicate_flag() {
    let home = home_with_editor("t431-duplicate");
    let id = home.task("Fix it").id.expect("stored");
    let stderr = exits(&home.run(&["task", "new", "app", "--name", "Fix it"]), 1);
    assert!(
        stderr.contains(&format!("#{id}")),
        "the existing id: {stderr}"
    );
    assert!(
        stderr.contains("--duplicate"),
        "the refusal names --duplicate: {stderr}"
    );
}

/// R3 of task 431: `task info -f json` (and `-f yaml`, the same report) carries the task's `id`
/// and its `tags` by name; the text output is unchanged. Fails today: neither key is there.
#[test]
fn task_info_as_json_carries_the_id_and_the_tags() {
    let home = home_with_editor("t431-info-json");
    ok(
        &home.edit_fix_it(&["--tag", "infra", "--tag", "api"]),
        "iter task edit --tag",
    );
    let id = home.task("Fix it").id.expect("stored");
    let (info, yaml) = home.info_json_and_yaml();
    assert_eq!(info["id"], id, "{info:#}");
    let mut tags: Vec<&str> = info["tags"]
        .as_array()
        .unwrap_or_else(|| panic!("tags, a list: {info:#}"))
        .iter()
        .map(|t| t.as_str().unwrap_or_else(|| panic!("a tag name: {t}")))
        .collect();
    tags.sort();
    assert_eq!(tags, ["api", "infra"], "{info:#}");
    assert_eq!(info, yaml, "info's json is its yaml report");
}

// ---- task 184, round 2: R13-R16 of the sketch `plan` ----

/// R13: a command-line usage error (an unknown flag, a missing value, `--from-file` with a field
/// flag) exits 1, so 2 means only "no change"; `--help` still exits 0. Fails today: clap exits 2.
#[test]
fn a_usage_error_exits_one_not_two() {
    let home = home_with_editor("t184-usage");
    for args in [
        vec!["task", "edit", "app/Fix it", "--no-such-flag"],
        vec!["task", "edit", "app/Fix it", "--status"],
        vec![
            "task",
            "edit",
            "app/Fix it",
            "--from-file",
            "-",
            "--name",
            "Other",
        ],
    ] {
        exits(&home.run_with_input(&args, ""), 1);
    }
    assert_eq!(home.tasks_named("Other").len(), 0);
    assert!(!ran(&home, "editor"), "a usage error opened the editor");
    let out = home.run(&["task", "edit", "--help"]);
    ok(&out, "iter task edit --help");
}

/// R14: `task edit --print` prints the buffer the editor would be given, opens no editor and
/// writes nothing; piped back unchanged into `--from-file -` it is no change (exit 2), changed it
/// saves the field; `--print` with a field flag is refused. Fails today: no `--print`.
#[test]
fn task_edit_print_gives_the_buffer_for_the_round_trip() {
    let home = home_with_capturing_editor("t184-print");
    let before = fields(&home.task("Fix it"));
    let printed = ok(&home.edit_fix_it(&["--print"]), "iter task edit --print");
    assert!(
        !home.root.join("buffer.md").exists(),
        "--print opened the editor"
    );
    assert_eq!(fields(&home.task("Fix it")), before, "--print wrote");
    home.run(&["task", "edit", "app/Fix it"]);
    assert_eq!(printed, captured(&home), "--print is the editor's buffer");

    exits(
        &home.edit_fix_it_with_input(&["--from-file", "-"], &printed),
        2,
    );
    let changed = printed.replace("status: queue", "status: wip");
    let out = home.edit_fix_it_with_input(&["--from-file", "-"], &changed);
    ok(&out, "iter task edit --from-file - (from --print)");
    assert_eq!(home.task("Fix it").status, TaskStatus::Wip);

    exits(&home.edit_fix_it(&["--print", "--status", "done"]), 1);
    assert_eq!(home.task("Fix it").status, TaskStatus::Wip);
}

/// R14: `project edit --print` prints the project's editor buffer and opens no editor. Fails
/// today: no `--print`.
#[test]
fn project_edit_print_gives_the_buffer() {
    let home = home_with_capturing_editor("t184-project-print");
    std::fs::create_dir_all(home.root.join("code")).expect("the project's folder");
    let out = home.run(&["project", "edit", "app", "--print"]);
    let printed = ok(&out, "iter project edit --print");
    assert!(
        !home.root.join("buffer.md").exists(),
        "--print opened the editor"
    );
    home.run(&["project", "edit", "app"]);
    assert_eq!(printed, captured(&home), "--print is the editor's buffer");
}

/// R15: under `-f json` the no-change outcome of the editor and of `--from-file` prints the same
/// object as the flag path, with `changed: []`, on stdout, exit 2. Fails today: a plain "no
/// changes" line.
#[test]
fn no_change_under_json_is_json() {
    let home = home_with_capturing_editor("t184-json-no-change");
    let id = home.task("Fix it").id.expect("stored");
    home.run(&["task", "edit", "app/Fix it"]);
    let buffer = captured(&home);

    let editor = home.run_with_editor(&["task", "edit", "app/Fix it", "-f", "json"], "true");
    let from_file = home.edit_fix_it_with_input(&["--from-file", "-", "-f", "json"], &buffer);
    let flags = home.edit_fix_it(&["--status", "queue", "-f", "json"]);
    for (what, out) in [
        ("editor", &editor),
        ("--from-file", &from_file),
        ("flags", &flags),
    ] {
        assert_eq!(out.status.code(), Some(2), "{what}: {}", text(&out.stderr));
        let json = json_of(&text(&out.stdout));
        assert_eq!(json["id"], id, "{what}: {json}");
        assert_eq!(json["changed"], serde_json::json!([]), "{what}: {json}");
    }
    assert_eq!(
        json_of(&text(&editor.stdout)),
        json_of(&text(&flags.stdout)),
        "the editor's no change is the flag path's object"
    );
}

/// R16: `status: done` saved through `--from-file` or the editor puts the task's notes into
/// today's note, as `--status done` does. Fails today: only the flag path bridges.
#[test]
fn done_through_a_buffer_bridges_the_notes() {
    let home = home_with_capturing_editor("t184-done-bridge");
    let fix = home.task("Fix it").id.expect("stored");
    let ship = add_task_as(&home, "Ship", TaskStatus::Queue);
    for id in [fix, ship] {
        let notes = task_folder(&home, id).join("notes");
        std::fs::create_dir_all(&notes).expect("the task's notes folder");
        std::fs::write(notes.join("thought.md"), format!("Thought {id}.\n")).expect("a note");
    }

    home.run(&["task", "edit", "app/Fix it"]);
    let done = captured(&home).replace("status: queue", "status: done");
    let out = home.edit_fix_it_with_input(&["--from-file", "-"], &done);
    ok(&out, "iter task edit --from-file - (done)");

    let sed = "sed 's/status: queue/status: done/' \"$1\" > \"$1.tmp\" && cat \"$1.tmp\" > \"$1\"";
    let out = home.run_with_editor(&["task", "edit", "app/Ship"], script(&home, "done.sh", sed));
    ok(&out, "iter task edit (an editor saving done)");

    assert_eq!(home.task("Fix it").status, TaskStatus::Done);
    assert_eq!(home.task("Ship").status, TaskStatus::Done);
    let today = std::fs::read_to_string(home.today_note()).unwrap_or_default();
    for (name, id) in [("Fix it", fix), ("Ship", ship)] {
        assert!(
            today.contains(&format!("## Task: {name} #{id}")),
            "{name}'s notes are not in today's note:\n{today}"
        );
    }
}

// ---- task 456: a run keeps the permissions it began with ----

/// R1 of task 456: `iter task solve --wait` stores on the run the lists its harness starts with
/// (the config's `agent.allowed_tools`, the project's commands as `Bash(<cmd> *)`, then what the
/// instruction denies), and the harness (a fake `claude` first on `PATH`, writing down its
/// arguments) is given those same lists. Fails today: the record has no `permissions`.
#[test]
fn a_run_stores_the_permissions_its_harness_began_with() {
    let home = Home::new(
        "t456-begin",
        Some("agent:\n  allowed_tools:\n    - \"Bash(iter note *)\"\n"),
    );
    let db = home.db();
    let mut project = db
        .list::<Project>()
        .expect("projects")
        .into_iter()
        .find(|p| p.name == "app")
        .expect("the project");
    project.agent_commands = vec!["cargo test".into()];
    db.update(project.id.expect("stored"), &project)
        .expect("the project updates");
    instruction(
        &home.notes,
        "t-perm",
        "---\ndescription: Reviews\npermission:\n  webfetch: deny\n---\n\nReview {{task.name}}.\n",
    );
    std::fs::create_dir_all(home.root.join("code")).expect("the project's code folder");
    let bin = home.root.join("bin");
    std::fs::create_dir_all(&bin).expect("a bin folder");
    let fake = recorder(&home, "claude");
    std::fs::rename(&fake, bin.join("claude")).expect("a fake claude");

    let out = home
        .command(&[
            "task",
            "solve",
            "app/Fix it",
            "-i",
            "t-perm",
            "-y",
            "--wait",
        ])
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .expect("the iter binary runs");
    ok(&out, "iter task solve --wait");
    let given = std::fs::read_to_string(home.root.join("claude.ran")).expect("claude ran");
    let given: Vec<&str> = given.lines().collect();
    let after = |flag: &str| -> Vec<String> {
        given
            .iter()
            .skip_while(|a| **a != flag)
            .skip(1)
            .take_while(|a| !a.starts_with("--"))
            .map(|a| a.to_string())
            .collect()
    };
    let allowed = vec!["Bash(iter note *)".to_string(), "Bash(cargo test *)".into()];
    let disallowed = vec!["WebFetch".to_string()];
    assert_eq!(
        (after("--allowedTools"), after("--disallowedTools")),
        (allowed.clone(), disallowed.clone()),
        "the harness's lists: {given:?}"
    );

    let dir = iter_core::agent::taskdir::TaskDir::new(task_folder(&home, 1));
    assert_eq!(
        fixtures::stored_permissions(&dir, 1),
        Some((allowed, disallowed)),
        "the run's record: {}",
        std::fs::read_to_string(dir.run_path(1)).unwrap_or_default()
    );
}
