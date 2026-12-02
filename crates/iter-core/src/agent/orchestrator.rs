//! The orchestrator of a project (task 361): one claude that holds the vision of the whole project,
//! orders its open tasks, starts a session per task and answers their questions.
//!
//! Its state is one folder, `orchestrator/` in the project's notes (else `orchestrators/<project>/`
//! in iter's config folder): `session` holds the uuid its claude runs under, `questions/<task>-<n>.md`
//! the questions it could not answer from its own context, `seen/` what `--wait` already reported.
//! A side question is a forked resume of that session (`claude -p --resume <uuid> --fork-session`):
//! it answers with the orchestrator's whole context and leaves its transcript alone.

use crate::agent::taskdir;
use crate::db::{Db, Table};
use crate::error::Result;
use crate::models::{Project, Task, TaskState, TaskStatus};
use crate::tmux::Multiplexer;
use crate::{notes, text};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What the forked orchestrator answers when only the user can.
pub const ASK_USER: &str = "ASK_USER";
/// What `iter project ask` tells a session whose question was queued.
/// What `iter project ask` says when the orchestrator's claude is gone.
pub const NOT_RUNNING: &str = "no orchestrator is running: ask the user yourself";
pub const WAIT_FOR_ANSWER: &str = "the orchestrator will answer here: end your turn";
/// The program that is claude: `$ITER_CLAUDE` (the tests' recording script) or `claude`.
pub const ENV_CLAUDE: &str = "ITER_CLAUDE";
/// How often `--wait` looks, in milliseconds (`$ITER_POLL_MS`).
pub const ENV_POLL_MS: &str = "ITER_POLL_MS";

pub fn claude_program() -> OsString {
    std::env::var_os(ENV_CLAUDE)
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "claude".into())
}

pub fn poll_interval() -> std::time::Duration {
    let ms = std::env::var(ENV_POLL_MS)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|ms| *ms > 0)
        .unwrap_or(1000);
    std::time::Duration::from_millis(ms)
}

/// Whether a process with this pid exists.
fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    pid > 0
        && (unsafe { libc::kill(pid, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

/// A random (version 4) uuid, the session id claude is started with.
pub fn new_uuid() -> Result<String> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// The arguments of the forked resume that answers `question` of the session of `asker`.
pub fn fork_args(uuid: &str, asker: &str, question: &str) -> Vec<String> {
    let prompt = format!(
        "A session working on {asker} asks you a side question. Answer it in a few lines from \
         what you know of the project: the vision, the schedule, what you decided. Change \
         nothing. If only the user can decide, or you do not know, reply with exactly {ASK_USER} \
         and nothing else.\n\nQuestion: {question}"
    );
    vec![
        "-p".into(),
        "--resume".into(),
        uuid.into(),
        "--fork-session".into(),
        prompt,
    ]
}

/// The folder and state of one project's orchestrator.
pub struct Orchestrator {
    dir: PathBuf,
}

impl Orchestrator {
    pub fn of(db: &Db, project: &Project) -> Result<Orchestrator> {
        let dir = match notes::project_dir(project, &db.org_of(project)?) {
            Some(dir) => dir.join("orchestrator"),
            None => crate::config::config_dir()?
                .join("orchestrators")
                .join(text::slug(&project.name)),
        };
        Ok(Orchestrator { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn session_file(&self) -> PathBuf {
        self.dir.join("session")
    }

    fn questions_dir(&self) -> PathBuf {
        self.dir.join("questions")
    }

    /// The uuid the orchestrator's claude runs under, while that claude lives: the file holds the
    /// uuid (line 1) and the pid of the claude (line 2). None before `iter project orchestrate`,
    /// after its claude ended, or when the file names no live pid.
    pub fn session(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.session_file()).ok()?;
        let mut lines = text.lines();
        let id = lines.next()?.trim().to_string();
        let pid: i32 = lines.next()?.trim().parse().ok()?;
        (!id.is_empty() && pid_alive(pid)).then_some(id)
    }

    /// Writes down a new session id: every orchestrate is a new conversation. The pid follows
    /// with [`Orchestrator::running`] once claude is started.
    pub fn begin(&self) -> Result<String> {
        let id = new_uuid()?;
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(self.session_file(), format!("{id}\n"))?;
        Ok(id)
    }

    /// Records the pid of the claude started under `uuid`.
    pub fn running(&self, uuid: &str, pid: u32) -> Result<()> {
        std::fs::write(self.session_file(), format!("{uuid}\n{pid}\n"))?;
        Ok(())
    }

    /// The claude has ended: there is no orchestrator any more.
    pub fn end(&self) {
        let _ = std::fs::remove_file(self.session_file());
    }

    /// The path of the session file, which a claude waits on to know its pid is recorded.
    pub fn session_path(&self) -> PathBuf {
        self.session_file()
    }

    /// Queues `question` of `task` as `questions/<task>-<n>.md`, `n` counting up.
    pub fn queue(&self, task: i64, question: &str) -> Result<PathBuf> {
        let dir = self.questions_dir();
        std::fs::create_dir_all(&dir)?;
        let n = self
            .questions()
            .iter()
            .filter(|(t, _)| *t == task)
            .filter_map(|(_, f)| count_of(f))
            .max()
            .unwrap_or(0)
            + 1;
        let file = dir.join(format!("{task}-{n}.md"));
        std::fs::write(&file, format!("{}\n", question.trim_end()))?;
        Ok(file)
    }

    /// The queued questions as `(task id, file)`, oldest task first.
    pub fn questions(&self) -> Vec<(i64, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(self.questions_dir()) else {
            return Vec::new();
        };
        let mut found: Vec<(i64, u32, PathBuf)> = entries
            .flatten()
            .map(|e| e.path())
            .filter_map(|path| {
                let stem = path.file_stem()?.to_str()?;
                let (task, n) = stem.split_once('-')?;
                (path.extension()? == "md").then_some(())?;
                Some((task.parse().ok()?, n.parse().ok()?, path))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(t, _, f)| (t, f)).collect()
    }

    fn seen_file(&self, key: &str) -> PathBuf {
        self.dir.join("seen").join(key)
    }

    fn seen(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.seen_file(key)).ok()
    }

    fn see(&self, key: &str, value: &str) {
        let path = self.seen_file(key);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, value);
    }

    fn forget(&self, key: &str) {
        let _ = std::fs::remove_file(self.seen_file(key));
    }
}

/// `n` of a question file `<task>-<n>.md`.
fn count_of(file: &Path) -> Option<u32> {
    file.file_stem()?.to_str()?.split_once('-')?.1.parse().ok()
}

/// The first line of a description, the one-line form of a task in a prompt.
fn first_line(description: &str) -> &str {
    description
        .lines()
        .find(|l| !l.trim().is_empty())
        .map_or("", str::trim)
}

/// The open tasks of `project`, one line each (`- #id [state] name: first line`): what
/// `{{tasks}}` holds. A task a session or an agent works on is flagged as taken.
pub fn open_tasks(db: &Db, tmux: &dyn Multiplexer, project: &Project) -> Result<String> {
    let open: Vec<Task> = db
        .tasks_for_project(project.id())?
        .into_iter()
        .filter(|t| t.status != TaskStatus::Done)
        .collect();
    let states = crate::agent::state::task_states(db, tmux, &open)?;
    let lines: Vec<String> = open
        .iter()
        .map(|t| {
            let state = states.get(&t.id()).copied().unwrap_or(TaskState::Queue);
            let taken = matches!(
                state,
                TaskState::Live | TaskState::Running | TaskState::Awaiting
            );
            let flag = if taken {
                " (taken: someone works on it)"
            } else {
                ""
            };
            let first = first_line(&t.description);
            let tail = if first.is_empty() {
                String::new()
            } else {
                format!(": {first}")
            };
            format!("- #{} [{}] {}{tail}{flag}", t.id(), state.as_str(), t.name)
        })
        .collect();
    Ok(lines.join("\n"))
}

/// When `path` was last written, as a string that changes with every write.
fn stamp(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_nanos().to_string())
}

/// The next event of the project that `--wait` has not reported, one line, or none now:
/// `question <task> <file>` (a queued question, until it is deleted), `result <task>` (its sketch
/// `result` written or changed), `awaiting <task>` (its claude waits, once per wait),
/// `ended <task>` (its tmux session, seen alive, is gone).
pub fn next_event(
    db: &Db,
    tmux: &dyn Multiplexer,
    project: &Project,
    orchestrator: &Orchestrator,
) -> Result<Option<String>> {
    let questions = orchestrator.questions();
    if let Some((task, file)) = questions.first() {
        return Ok(Some(format!("question {task} {}", file.display())));
    }
    let tasks: Vec<Task> = db
        .tasks_for_project(project.id())?
        .into_iter()
        .filter(|t| t.status != TaskStatus::Done)
        .collect();
    let ids: Vec<i64> = tasks.iter().map(Task::id).collect();
    let sessions: std::collections::HashMap<i64, String> = db
        .session_configs_for_tasks(&ids)?
        .into_iter()
        .filter_map(|c| Some((c.task_id, c.tmux_session_name?)))
        .collect();
    let open: std::collections::HashSet<String> = if sessions.is_empty() {
        Default::default()
    } else {
        tmux.list_sessions().into_iter().collect()
    };
    let mut events = (Vec::new(), Vec::new(), Vec::new());
    for task in &tasks {
        let id = task.id();
        let dir = taskdir::of(db, project, task)?;
        if let Some(now) = stamp(&dir.sketches_dir().join("result.md")) {
            let key = format!("result-{id}");
            if orchestrator.seen(&key).as_deref() != Some(&now) {
                events.0.push((format!("result {id}"), key, now));
            }
        }
        let alive = sessions.get(&id).is_some_and(|s| open.contains(s));
        if alive {
            orchestrator.see(&format!("alive-{id}"), "1");
            orchestrator.forget(&format!("ended-{id}"));
            // an Esc fires no hook: reading the state settles it into the marker
            dir.waiting();
            if let Some(now) = stamp(&dir.awaiting_path()) {
                let key = format!("awaiting-{id}");
                if orchestrator.seen(&key).as_deref() != Some(&now) {
                    events.1.push((format!("awaiting {id}"), key, now));
                }
            }
        } else if orchestrator.seen(&format!("alive-{id}")).is_some()
            && orchestrator.seen(&format!("ended-{id}")).is_none()
        {
            events.2.push((
                format!("ended {id}"),
                format!("ended-{id}"),
                "1".to_string(),
            ));
        }
    }
    let first = events.0.into_iter().chain(events.1).chain(events.2).next();
    Ok(first.map(|(line, key, value)| {
        orchestrator.see(&key, &value);
        line
    }))
}

/// What `iter project ask` does: the forked resume answers, or the question is queued.
pub enum Asked {
    Answer(String),
    Queued(PathBuf),
    /// A session file names a claude that is gone: nothing was forked or queued.
    NotRunning,
}

/// Asks the orchestrator of `project` `question` on behalf of task `task` (`asker` names it in the
/// fork's prompt); the fork runs in `dir`, the project's base path. Without an orchestrator, or when it answers [`ASK_USER`] (or nothing), the
/// question is queued for its main context.
pub fn ask(
    orchestrator: &Orchestrator,
    dir: &str,
    task: i64,
    asker: &str,
    question: &str,
) -> Result<Asked> {
    if orchestrator.session().is_none() && orchestrator.session_file().exists() {
        return Ok(Asked::NotRunning);
    }
    if let Some(uuid) = orchestrator.session() {
        // Claude Code keeps sessions per directory: the fork must run where the orchestrator did.
        let mut command = std::process::Command::new(claude_program());
        command.args(fork_args(&uuid, asker, question));
        if std::path::Path::new(dir).is_dir() {
            command.current_dir(dir);
        }
        let out = command
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::inherit())
            .output();
        if let Ok(out) = out
            && out.status.success()
        {
            let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !said.is_empty() && !said.starts_with(ASK_USER) {
                return Ok(Asked::Answer(said));
            }
        }
    }
    Ok(Asked::Queued(orchestrator.queue(task, question)?))
}
