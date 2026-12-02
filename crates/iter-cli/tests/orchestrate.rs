//! The orchestrator of task 361 (sketch `plan`, R1-R5): `iter project orchestrate`, `iter project
//! ask`, `--wait`, `iter session new --send` and the `{{orchestrator}}` placeholder of `complete`.
//!
//! The `iter` binary runs against a scratch home (`$HOME` and `$XDG_CONFIG_HOME` inside it: the
//! user's config, database and tmux are never touched). Two fakes stand in for the programs iter
//! starts, both scripts in the scratch home:
//!
//! - `claude`, named by `$ITER_CLAUDE`: records its argv (`argv.<n>`, one argument per NUL) and
//!   prints the file `reply` when there is one. No real claude is ever started.
//! - `tmux`, first on `$PATH`: appends each call to `tmux.log` and answers `claude` to everything.
//!
//! The tests are written before the code: each fails today because the command or flag is not
//! there, and says so (see the sketch `test`).

use iter_core::db::{Db, Table};
use iter_core::fixtures;
use iter_core::models::{Project, SessionConfig, Task, TaskStatus};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// A scratch home with the project `app` (notes in `<home>/notes`, no tmux, no branches) and its
/// queued task `Fix it` ("Retries hammer the api.").
struct Home {
    root: PathBuf,
    notes: PathBuf,
    db: PathBuf,
}

impl Home {
    fn new(tag: &str) -> Home {
        let root = fixtures::scratch(&format!("orch361-{tag}"));
        let config = root.join("config").join("iter");
        std::fs::create_dir_all(&config).expect("a scratch config folder");
        let notes = root.join("notes");
        std::fs::create_dir_all(&notes).expect("a notes folder");
        std::fs::create_dir_all(root.join("code")).expect("the project's base path");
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
        let home = Home {
            root,
            notes,
            db: db_path,
        };
        home.script("claude", "#!/bin/sh\nd=\"$(dirname \"$0\")\"\nn=$(ls \"$d\"/argv.* 2>/dev/null | wc -l | tr -d ' ')\nprintf '%s\\0' \"$@\" > \"$d/argv.$((n+1))\"\npwd -P > \"$d/pwd.$((n+1))\"\necho $$ > \"$d/pid.$((n+1))\"\n[ -f \"$d/sessionpath\" ] && [ -f \"$(cat \"$d/sessionpath\")\" ] && cp \"$(cat \"$d/sessionpath\")\" \"$d/session.$((n+1))\"\n[ -f \"$d/reply\" ] && cat \"$d/reply\"\nexit 0\n");
        std::fs::write(
            home.root.join("bin").join("sessionpath"),
            home.notes
                .join("orchestrator")
                .join("session")
                .display()
                .to_string(),
        )
        .unwrap();
        home
    }

    /// An executable `<home>/bin/<name>`.
    fn script(&self, name: &str, text: &str) {
        let dir = self.root.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = Command::new(env!("CARGO_BIN_EXE_iter"));
        command
            .args(args)
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("ITER_CLAUDE", self.root.join("bin").join("claude"))
            .env("ITER_POLL_MS", "50")
            .env("PATH", path)
            .env_remove("ITER_TASK")
            .env_remove("ITER_PROJECT")
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .env("TMUX_TMPDIR", &self.root)
            .current_dir(&self.root)
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("the iter binary runs")
    }

    fn db(&self) -> Db {
        Db::open(&self.db).expect("the scratch database opens")
    }

    fn task_id(&self, name: &str) -> i64 {
        self.db()
            .list::<Task>()
            .unwrap()
            .into_iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("no task {name}"))
            .id()
    }

    /// A new queued task, made through the CLI.
    fn add_task(&self, name: &str, description: &str) -> i64 {
        ok(
            &self.run(&[
                "task",
                "new",
                "app",
                "--name",
                name,
                "--description",
                description,
            ]),
            "iter task new",
        );
        self.task_id(name)
    }

    /// The shipped `orchestrate` instruction, in the project's notes (the scratch config holds no
    /// instructions): the file does not exist before the work.
    fn install_orchestrate(&self) {
        self.put_instruction("orchestrate", &fixtures::shipped("orchestrate"));
    }

    fn put_instruction(&self, name: &str, text: &str) {
        let dir = self.notes.join("instructions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.md")), text).unwrap();
    }

    fn orchestrator(&self) -> PathBuf {
        self.notes.join("orchestrator")
    }

    /// What the fake claude was started with, per call (`argv.1`, `argv.2`...).
    fn argv(&self, n: usize) -> Option<Vec<String>> {
        let raw = std::fs::read(self.root.join("bin").join(format!("argv.{n}"))).ok()?;
        Some(
            raw.split(|b| *b == 0)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect(),
        )
    }

    /// The directory the fake claude's call `n` ran in.
    fn pwd(&self, n: usize) -> Option<PathBuf> {
        let text = std::fs::read_to_string(self.root.join("bin").join(format!("pwd.{n}"))).ok()?;
        Some(PathBuf::from(text.trim()))
    }

    fn reply(&self, text: &str) {
        std::fs::write(self.root.join("bin").join("reply"), text).unwrap();
    }

    /// The uuid in the live `orchestrator/session` (its first line; the second is the pid).
    fn session_id(&self) -> String {
        let text = std::fs::read_to_string(self.orchestrator().join("session"))
            .expect("orchestrator/session is there");
        text.lines().next().unwrap_or("").trim().to_string()
    }

    /// The `orchestrator/session` the fake claude saw while it ran, for its call `n`: the file is
    /// removed once claude exits (R8), so only the fake can say what it held.
    fn recorded_session(&self, n: usize) -> String {
        std::fs::read_to_string(self.root.join("bin").join(format!("session.{n}")))
            .expect("the session file existed while claude ran")
    }

    /// The pid the fake claude's call `n` ran with.
    fn recorded_pid(&self, n: usize) -> u32 {
        std::fs::read_to_string(self.root.join("bin").join(format!("pid.{n}")))
            .expect("the fake recorded its pid")
            .trim()
            .parse()
            .unwrap()
    }

    /// `orchestrator/session` as `project orchestrate` writes it: uuid, then the pid of claude.
    fn write_session(&self, uuid: &str, pid: u32) {
        std::fs::create_dir_all(self.orchestrator()).unwrap();
        std::fs::write(
            self.orchestrator().join("session"),
            format!("{uuid}\n{pid}\n"),
        )
        .unwrap();
    }

    /// A running orchestrator: `project orchestrate app` has run once (the fake's first argv
    /// exists), and its session file is put back with the uuid it had and a live pid (this test
    /// process), since the fake claude exited and the file went with it.
    fn orchestrated(tag: &str) -> Home {
        let home = Home::new(tag);
        home.install_orchestrate();
        ok(&home.run(&["project", "orchestrate", "app"]), "orchestrate");
        let uuid = home.recorded_session(1).lines().next().unwrap().to_string();
        home.write_session(&uuid, std::process::id());
        home
    }

    /// The pid of a process that has ended.
    fn dead_pid() -> u32 {
        let mut child = Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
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

fn ok(out: &Output, what: &str) -> String {
    assert!(
        out.status.success(),
        "{what} failed:\n--- stdout\n{}\n--- stderr\n{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout)
}

/// 8-4-4-4-12 hex digits.
fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).collect::<Vec<_>>() == [8, 4, 4, 4, 12]
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

// ---- R1: `iter project orchestrate` ----

/// R1: starts claude as `claude --session-id <uuid> <prompt>`, writes the uuid to
/// `orchestrator/session`, and the prompt lists the open tasks (id, status, first line of the
/// description) and no done one. Fails today: `project` has no `orchestrate` subcommand.
#[test]
fn orchestrate_starts_claude_with_a_known_session_id_and_the_open_tasks() {
    let home = Home::new("r1-start");
    home.install_orchestrate();
    let second = home.add_task("Add logs", "Log every retry.\nSecond line stays out.");
    let old = home.add_task("Old news", "Finished long ago.");
    let mut task: Task = home.db().get(old).unwrap().unwrap();
    task.status = TaskStatus::Done;
    home.db().update(old, &task).unwrap();

    ok(
        &home.run(&["project", "orchestrate", "app"]),
        "iter project orchestrate app",
    );

    let uuid = home.recorded_session(1).lines().next().unwrap().to_string();
    assert!(is_uuid(&uuid), "a uuid: {uuid:?}");
    let argv = home.argv(1).expect("claude was started");
    let at = argv
        .iter()
        .position(|a| a == "--session-id")
        .unwrap_or_else(|| panic!("--session-id in {argv:?}"));
    assert_eq!(argv[at + 1], uuid, "the uuid claude got is the one kept");
    let prompt = argv.last().unwrap();
    assert!(prompt.contains("app"), "{prompt}");
    for wanted in [
        "Fix it",
        "Retries hammer the api.",
        "Add logs",
        "Log every retry.",
    ] {
        assert!(prompt.contains(wanted), "{wanted} in {prompt}");
    }
    assert!(
        !prompt.contains("Second line stays out."),
        "only the first line of a description: {prompt}"
    );
    assert!(
        !prompt.contains("Old news"),
        "done tasks are not open: {prompt}"
    );
    let line = prompt
        .lines()
        .find(|l| l.contains("Add logs"))
        .expect("a line for the task");
    assert!(
        line.contains(&second.to_string()) && line.contains("queue"),
        "id and status on the task's line: {line}"
    );
    assert!(!prompt.contains("{{"), "no placeholder left: {prompt}");
}

/// R1: every `orchestrate` runs with a new session id. Fails today: no command.
#[test]
fn each_orchestrate_gets_a_new_uuid() {
    let home = Home::orchestrated("r1-uuid");
    let first = home.recorded_session(1).lines().next().unwrap().to_string();
    ok(
        &home.run(&["project", "orchestrate", "app"]),
        "second orchestrate",
    );
    let second = home.recorded_session(2).lines().next().unwrap().to_string();
    assert!(is_uuid(&first) && is_uuid(&second));
    assert_ne!(first, second);
}

/// R1: `task.*` has no meaning at project level: an `orchestrate` instruction that uses one is an
/// error naming it, and nothing starts or is written. Fails today: no command, so the error does
/// not name the placeholder.
#[test]
fn a_task_placeholder_in_orchestrate_is_an_error() {
    let home = Home::new("r1-task-placeholder");
    home.put_instruction(
        "orchestrate",
        "---\ninteractive: true\n---\nLead {{task.name}} of {{project.name}}.\n",
    );
    let out = home.run(&["project", "orchestrate", "app"]);
    assert!(!out.status.success(), "{}", text(&out.stdout));
    let err = text(&out.stderr);
    assert!(err.contains("task.name"), "the error names it: {err}");
    assert!(home.argv(1).is_none(), "claude was started");
    assert!(
        !home.orchestrator().join("session").exists(),
        "no session recorded"
    );
}

// ---- R2: `iter project ask` ----

/// R2: the question goes to a forked resume of the orchestrator's session and the answer is
/// printed; nothing is queued. Fails today: no `project ask`.
#[test]
fn ask_forks_the_orchestrators_session_and_prints_the_answer() {
    let home = Home::orchestrated("r2-answer");
    let uuid = home.session_id();
    home.reply("use sqlite, not postgres\n");

    let out = home
        .command(&["project", "ask", "-m", "which database?"])
        .env("ITER_TASK", home.task_id("Fix it").to_string())
        .output()
        .unwrap();
    let said = ok(&out, "iter project ask");

    assert!(said.contains("use sqlite, not postgres"), "{said}");
    let argv = home
        .argv(2)
        .expect("the fork ran after the orchestrator started");
    assert!(argv.contains(&"-p".to_string()), "headless: {argv:?}");
    let at = argv
        .iter()
        .position(|a| a == "--resume")
        .unwrap_or_else(|| panic!("--resume in {argv:?}"));
    assert_eq!(argv[at + 1], uuid, "resumes the orchestrator's session");
    assert!(argv.contains(&"--fork-session".to_string()), "{argv:?}");
    assert!(
        argv.iter().any(|a| a.contains("which database?")),
        "the question is sent: {argv:?}"
    );
    assert!(
        !home.orchestrator().join("questions").exists()
            || std::fs::read_dir(home.orchestrator().join("questions"))
                .unwrap()
                .next()
                .is_none(),
        "an answered question is not queued"
    );
}

/// R2: the project can be named (`--project`) instead of found from the task's session.
/// Fails today: no `project ask`.
#[test]
fn ask_takes_the_project_by_name() {
    let home = Home::orchestrated("r2-project");
    home.reply("yes\n");
    let said = ok(
        &home
            .command(&["project", "ask", "--project", "app", "-m", "ship it?"])
            .env("ITER_TASK", home.task_id("Fix it").to_string())
            .output()
            .unwrap(),
        "iter project ask --project app",
    );
    assert!(said.contains("yes"), "{said}");
}

/// R2 (round 3): Claude Code keeps sessions per directory, so the fork must run in the project's
/// base path to find the orchestrator's session, wherever the asking task's session is. Fails
/// today: the fork inherits the asker's working directory.
#[test]
fn the_fork_runs_in_the_projects_base_path() {
    let home = Home::orchestrated("r3-cwd");
    home.reply("fine\n");
    let elsewhere = home.root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    ok(
        &home
            .command(&["project", "ask", "-m", "which database?"])
            .env("ITER_TASK", home.task_id("Fix it").to_string())
            .current_dir(&elsewhere)
            .output()
            .unwrap(),
        "iter project ask",
    );
    assert!(home.argv(2).is_some(), "the fork ran");
    let ran_in = home.pwd(2).expect("the fake recorded its directory");
    let base = home.root.join("code").canonicalize().unwrap();
    assert_eq!(ran_in, base, "the fork's working directory");
}

/// R2 (round 3): an ask needs an asking task (`ITER_TASK` or a task session): without one nothing
/// is forked and nothing is queued, and the error says why. Fails today: it forks or queues
/// under no task.
#[test]
fn ask_with_no_asking_task_is_refused_and_queues_nothing() {
    let home = Home::orchestrated("r3-no-task");
    home.reply("yes\n");
    let out = home.run(&["project", "ask", "--project", "app", "-m", "ship it?"]);
    assert!(!out.status.success(), "{}", text(&out.stdout));
    assert!(
        !text(&out.stderr).trim().is_empty(),
        "an error says why: {}",
        text(&out.stderr)
    );
    assert!(home.argv(2).is_none(), "nothing was forked");
    let questions = home.orchestrator().join("questions");
    assert!(
        !questions.exists() || std::fs::read_dir(&questions).unwrap().next().is_none(),
        "nothing was queued"
    );
}

/// R2: an answer of `ASK_USER` queues the question as `questions/<task-id>-<n>.md` (n counts up)
/// and tells the asker to end its turn. Fails today: no `project ask`.
#[test]
fn ask_user_queues_the_question_and_tells_the_asker_to_wait() {
    let home = Home::orchestrated("r2-queue");
    let id = home.task_id("Fix it");
    home.reply("ASK_USER\n");
    let ask = |q: &str| {
        home.command(&["project", "ask", "-m", q])
            .env("ITER_TASK", id.to_string())
            .output()
            .unwrap()
    };

    let said = ok(&ask("which database?"), "first ask");
    assert!(
        said.contains("the orchestrator will answer here: end your turn"),
        "{said}"
    );
    assert!(
        !said.contains("ASK_USER"),
        "the marker is not shown: {said}"
    );
    let first = home
        .orchestrator()
        .join("questions")
        .join(format!("{id}-1.md"));
    let body =
        std::fs::read_to_string(&first).unwrap_or_else(|e| panic!("{}: {e}", first.display()));
    assert!(body.contains("which database?"), "{body}");

    ok(&ask("and the port?"), "second ask");
    let second = home
        .orchestrator()
        .join("questions")
        .join(format!("{id}-2.md"));
    assert!(
        std::fs::read_to_string(&second)
            .unwrap_or_default()
            .contains("and the port?"),
        "the second question is its own file"
    );
}

/// R2: with no orchestrator (no session file) nothing is forked: the question is queued at once.
/// Fails today: no `project ask`.
#[test]
fn ask_without_an_orchestrator_queues_without_starting_claude() {
    let home = Home::new("r2-none");
    let id = home.task_id("Fix it");
    let out = home
        .command(&["project", "ask", "-m", "which database?"])
        .env("ITER_TASK", id.to_string())
        .output()
        .unwrap();
    let said = ok(&out, "iter project ask");
    assert!(
        said.contains("the orchestrator will answer here: end your turn"),
        "{said}"
    );
    assert!(home.argv(1).is_none(), "claude was started");
    assert!(
        home.orchestrator()
            .join("questions")
            .join(format!("{id}-1.md"))
            .is_file()
    );
}

// ---- R3: `iter project orchestrate --wait` ----

/// The first line `child` prints, or `None` after `within`.
fn first_line(child: &mut Child, within: Duration) -> Option<String> {
    use std::io::BufRead;
    let stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = std::io::BufReader::new(stdout).lines();
        if let Some(Ok(line)) = lines.next() {
            let _ = tx.send(line);
        }
    });
    rx.recv_timeout(within).ok()
}

fn wait_child(home: &Home) -> Child {
    home.command(&["project", "orchestrate", "app", "--wait"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("iter runs")
}

/// R3: a queued question is the next event: `question <task> <file>`. Fails today: no `--wait`.
#[test]
fn wait_reports_a_queued_question() {
    let home = Home::orchestrated("r3-question");
    let id = home.task_id("Fix it");
    let dir = home.orchestrator().join("questions");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{id}-1.md"));
    std::fs::write(&file, "which database?\n").unwrap();

    let mut child = wait_child(&home);
    let line = first_line(&mut child, Duration::from_secs(10));
    let _ = child.kill();
    let line = line.expect("--wait printed an event");
    assert_eq!(line, format!("question {id} {}", file.display()));
}

/// R3: `--wait` blocks while nothing happens, and ends with the event once it does (here a
/// question written after it started). Fails today: no `--wait`.
#[test]
fn wait_blocks_until_an_event_happens() {
    let home = Home::orchestrated("r3-blocks");
    let id = home.task_id("Fix it");
    let mut child = wait_child(&home);
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        if let Some(Ok(line)) = std::io::BufReader::new(stdout).lines().next() {
            let _ = tx.send(line);
        }
    });

    assert!(
        rx.recv_timeout(Duration::from_millis(1000)).is_err(),
        "nothing happened, nothing printed"
    );
    assert!(
        child.try_wait().unwrap().is_none(),
        "--wait ended with no event"
    );

    let dir = home.orchestrator().join("questions");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{id}-1.md"));
    std::fs::write(&file, "late question\n").unwrap();
    let line = rx.recv_timeout(Duration::from_secs(10));
    let _ = child.kill();
    assert_eq!(
        line.expect("the event ends the wait"),
        format!("question {id} {}", file.display())
    );
}

/// R3: a `result` sketch written while waiting is the event `result <task>`. Fails today: no
/// `--wait`.
#[test]
fn wait_reports_a_result_sketch() {
    let home = Home::orchestrated("r3-result");
    let id = home.task_id("Fix it");
    let mut child = wait_child(&home);
    std::thread::sleep(Duration::from_millis(500));
    ok(
        &home.run(&[
            "note",
            "sketch",
            "new",
            "result",
            "-m",
            "All met.",
            "-t",
            &id.to_string(),
        ]),
        "iter note sketch new result",
    );
    let line = first_line(&mut child, Duration::from_secs(10));
    let _ = child.kill();
    assert_eq!(line.expect("an event"), format!("result {id}"));
}

// ---- R4: `iter session new --send` ----

/// A `tmux` that logs its calls and answers `claude` to every question, and a session row for the
/// task named `s1`; `internal paste` is what `session new` starts for the `claude` window.
/// `capture-pane` shows a pane like claude's: an empty input box, the paste once `paste-buffer`
/// ran, claude working once `send-keys` ran, so a worker that checks the pane sees its paste land;
/// `send-keys` also rewrites the task's transcript record as claude's UserPromptSubmit hook does,
/// which is how the worker knows its Enter was taken (task 429).
fn pasted(send: bool, tag: &str) -> Vec<String> {
    let home = Home::new(tag);
    let pane = home.root.join("pane");
    let id = home.task_id("Fix it");
    let taskdir = home.notes.join("tasks").join(id.to_string());
    home.script(
        "tmux",
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{log}'\ncase \"$1\" in\n\
             paste-buffer) echo '> [Pasted text #1 +40 lines]' > '{pane}' ;;\n\
             send-keys) echo '* Working...' > '{pane}'; mkdir -p '{taskdir}'; \
             echo session.jsonl > '{taskdir}/transcript' ;;\n\
             capture-pane) cat '{pane}' 2>/dev/null || echo '> '; exit 0 ;;\n\
             esac\necho claude\n",
            log = home.root.join("tmux.log").display(),
            pane = pane.display(),
            taskdir = taskdir.display(),
        ),
    );
    install_shipped_complete(&home);
    home.db()
        .insert(&SessionConfig {
            id: None,
            task_id: id,
            tmux_session_name: Some("s1".into()),
            github_branch: None,
            worktree_path: None,
        })
        .unwrap();
    let mut words = vec!["internal", "paste"];
    if send {
        words.push("--send");
    }
    words.extend(["--", "s1", "claude", "complete"]);
    ok(&home.run(&words), "iter internal paste");
    std::fs::read_to_string(home.root.join("tmux.log"))
        .expect("tmux was called")
        .lines()
        .map(String::from)
        .collect()
}

/// R4: the paste worker with `--send` presses Enter after the paste, once the pane shows it, and only
/// once when claude starts on it; without it nothing does (the prompt stays unsent, as today).
#[test]
fn the_paste_worker_presses_enter_only_with_send() {
    let sent = pasted(true, "r4-send");
    let at = |prefix: &str| sent.iter().position(|c| c.starts_with(prefix));
    let paste = at("paste-buffer").unwrap_or_else(|| panic!("paste-buffer: {sent:?}"));
    let enter = at("send-keys").unwrap_or_else(|| panic!("send-keys: {sent:?}"));
    assert!(enter > paste, "Enter comes after the paste: {sent:?}");
    assert!(
        sent[paste..enter]
            .iter()
            .any(|c| c.starts_with("capture-pane")),
        "the pane is read between the paste and Enter: {sent:?}"
    );
    assert_eq!(
        sent.iter().filter(|c| c.starts_with("send-keys")).count(),
        1,
        "one Enter: the pane changed after it, so no retry: {sent:?}"
    );
    assert!(sent[enter].contains("Enter"), "{}", sent[enter]);
    assert!(
        sent[enter].contains("s1"),
        "into the session: {}",
        sent[enter]
    );

    let kept = pasted(false, "r4-keep");
    assert!(
        kept.iter().any(|c| c.starts_with("paste-buffer")),
        "{kept:?}"
    );
    assert!(
        !kept.iter().any(|c| c.starts_with("send-keys")),
        "no Enter without --send: {kept:?}"
    );
}

/// R4: `session new` offers `--send`. Fails today: the help does not list it.
#[test]
fn session_new_offers_send() {
    let home = Home::new("r4-help");
    let help = ok(
        &home.run(&["session", "new", "--help"]),
        "session new --help",
    );
    assert!(help.contains("--send"), "{help}");
}

// ---- R5: `{{orchestrator}}` in `complete` ----

/// The shipped `complete` as the config folder holds it.
fn install_shipped_complete(home: &Home) {
    let dir = home.root.join("config").join("iter").join("instructions");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("complete.md"), fixtures::shipped("complete")).unwrap();
}

/// The prompt with the scratch home's root replaced by a fixed word, so two homes compare.
fn complete_prompt(home: &Home) -> String {
    ok(
        &home.run(&["task", "prompt", "app/Fix it", "-i", "complete"]),
        "iter task prompt -i complete",
    )
    .replace(&home.root.display().to_string(), "<root>")
}

/// R5: the shipped `complete` uses the placeholder. Fails today: it does not.
#[test]
fn shipped_complete_uses_the_orchestrator_placeholder() {
    assert!(
        fixtures::shipped("complete").contains("{{orchestrator}}"),
        "instructions/complete.md has no {{{{orchestrator}}}}"
    );
}

/// R5: without an orchestrator (no `orchestrator/session`) the prompt is byte-identical to the one
/// the `complete` before this task gave (a copy kept in `tests/fixtures`), so the placeholder
/// leaves no stray line or space. Fails today: the shipped file does not use the placeholder.
#[test]
fn complete_without_an_orchestrator_is_byte_identical_to_before() {
    let before = Home::new("r5-before");
    before.put_instruction(
        "complete",
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/complete.before-orchestrator.md"),
        )
        .unwrap(),
    );
    let expected = complete_prompt(&before);

    let now = Home::new("r5-now");
    install_shipped_complete(&now);
    let got = complete_prompt(&now);

    assert!(
        fixtures::shipped("complete").contains("{{orchestrator}}"),
        "the shipped complete does not use {{{{orchestrator}}}} yet"
    );
    assert_eq!(got, expected);
}

/// R5: with an orchestrator the prompt tells the session to ask `iter project ask` before the
/// user and to stop after (a) commit, (b) merge main in and the `result`: no merge into main, no
/// ingest, no done. Fails today: the placeholder does not exist.
#[test]
fn complete_with_an_orchestrator_asks_it_and_leaves_the_merge_to_it() {
    let home = Home::new("r5-with");
    install_shipped_complete(&home);
    home.write_session("11111111-2222-3333-4444-555555555555", std::process::id());
    let prompt = complete_prompt(&home);
    assert!(prompt.contains("iter project ask"), "{prompt}");
    assert!(prompt.contains("git merge main"), "(b) stays: {prompt}");
    for gone in [
        "Ask whether to mark the task done",
        "iter wiki pending --accept",
        "merge <the task's branch>",
    ] {
        assert!(
            !prompt.contains(gone),
            "{gone} is the orchestrator's: {prompt}"
        );
    }
}

// ---- Round 4: R8 (an orchestrator lives while its claude lives) and R9 (`--wait --timeout`) ----

/// R8: `project orchestrate` writes the uuid and the pid of the claude it started (two lines) while
/// that claude runs, and removes the file when claude exits. Fails today: no pid is written and the
/// file stays.
#[test]
fn orchestrate_records_claudes_pid_and_removes_the_file_when_it_exits() {
    let home = Home::new("r8-pid");
    home.install_orchestrate();
    ok(&home.run(&["project", "orchestrate", "app"]), "orchestrate");

    let seen = home.recorded_session(1);
    let lines: Vec<&str> = seen.lines().collect();
    assert_eq!(lines.len(), 2, "uuid and pid while claude ran: {seen:?}");
    assert!(is_uuid(lines[0]), "{seen:?}");
    assert_eq!(
        lines[1].trim().parse::<u32>().ok(),
        Some(home.recorded_pid(1)),
        "the pid is the claude that was started: {seen:?}"
    );
    assert!(
        !home.orchestrator().join("session").exists(),
        "the file goes when claude exits"
    );
}

/// R8: a session file whose pid is dead is no orchestrator: `complete` renders as before.
/// Fails today: the file alone makes an orchestrator.
#[test]
fn complete_ignores_an_orchestrator_whose_claude_is_dead() {
    let before = Home::new("r8-before");
    before.put_instruction(
        "complete",
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/complete.before-orchestrator.md"),
        )
        .unwrap(),
    );
    let expected = complete_prompt(&before);

    let home = Home::new("r8-dead");
    install_shipped_complete(&home);
    home.write_session("11111111-2222-3333-4444-555555555555", Home::dead_pid());
    let got = complete_prompt(&home);
    assert!(!got.contains("iter project ask"), "{got}");
    assert_eq!(got, expected);
}

/// R8: asking a dead orchestrator forks nothing, queues nothing, and says so. Fails today: it
/// forks the dead session.
#[test]
fn ask_with_a_dead_orchestrator_says_so_and_does_nothing() {
    let home = Home::orchestrated("r8-ask-dead");
    let uuid = home.session_id();
    home.write_session(&uuid, Home::dead_pid());
    home.reply("use sqlite\n");
    let out = home
        .command(&["project", "ask", "-m", "which database?"])
        .env("ITER_TASK", home.task_id("Fix it").to_string())
        .output()
        .unwrap();
    let both = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(
        both.contains("no orchestrator is running: ask the user yourself"),
        "{both}"
    );
    assert!(!both.contains("use sqlite"), "{both}");
    assert!(home.argv(2).is_none(), "nothing was forked");
    let questions = home.orchestrator().join("questions");
    assert!(
        !questions.exists() || std::fs::read_dir(&questions).unwrap().next().is_none(),
        "nothing was queued"
    );
}

/// R9: `--wait --timeout 1` with nothing happening prints `timeout` and exits 0 within a few
/// seconds. Fails today: `--timeout` is not an argument.
#[test]
fn wait_gives_up_after_the_timeout() {
    let home = Home::orchestrated("r9-timeout");
    let started = std::time::Instant::now();
    let out = home.run(&["project", "orchestrate", "app", "--wait", "--timeout", "1"]);
    let said = ok(&out, "--wait --timeout 1");
    assert_eq!(said.trim(), "timeout");
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
}
