//! A run: one headless agent working on a task in its worktree, kept as `runs/<n>.yaml`, `.prompt.md` and `.log` in the task's folder.

use crate::agent::permissions::Permissions;
use crate::agent::taskdir::TaskDir;
use crate::error::{AgentError, AgentResult};
use crate::process::{Runner, SYSTEM};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The program that runs the loop. iter starts it; it does not know what it
/// does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    #[default]
    Claude,
}

/// What one headless run of a harness is asked to do.
#[derive(Clone, Copy)]
pub struct Invocation<'a> {
    /// Empty: the harness's own default.
    pub model: &'a str,
    /// Empty: the harness's own default.
    pub effort: &'a str,
    /// Extra folders the agent may read and write.
    pub dirs: &'a [&'a Path],
    /// The tools given and refused ([`crate::agent::permissions`]).
    pub permissions: &'a Permissions,
    /// Goes last, for what the harness takes that iter does not know about.
    pub extra: &'a [String],
}

/// Nothing allowed or refused: what [`Invocation::default`] points at.
static NO_PERMISSIONS: Permissions = Permissions {
    allowed: Vec::new(),
    disallowed: Vec::new(),
};

impl Default for Invocation<'_> {
    fn default() -> Self {
        Invocation {
            model: "",
            effort: "",
            dirs: &[],
            permissions: &NO_PERMISSIONS,
            extra: &[],
        }
    }
}

impl Harness {
    pub const ALL: [Harness; 1] = [Harness::Claude];

    /// The harness a form field names, in any letter case.
    pub fn parse(key: &str) -> Option<Harness> {
        Self::ALL
            .into_iter()
            .find(|h| h.key().eq_ignore_ascii_case(key))
    }

    pub fn key(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
        }
    }

    /// The models a form offers: the harness's aliases, unless `configured` (`agent.models`) overrides.
    pub fn models(self, configured: &[String]) -> Vec<String> {
        if !configured.is_empty() {
            return configured.to_vec();
        }
        match self {
            Harness::Claude => [
                "haiku",
                "sonnet",
                "opus",
                "claude-haiku-5-5",
                "claude-sonnet-5-5",
                "claude-opus-5-5",
                "claude-fable-5-1",
            ]
            .map(String::from)
            .to_vec(),
        }
    }

    pub fn efforts(self) -> &'static [&'static str] {
        match self {
            Harness::Claude => &["low", "medium", "high", "xhigh", "max"],
        }
    }

    pub fn command(self, job: &Invocation) -> (&'static str, Vec<String>) {
        self.backend().command(job)
    }

    fn backend(self) -> &'static dyn AgentBackend {
        match self {
            Harness::Claude => &ClaudeCode,
        }
    }
}

/// How one agent program is driven; `Harness::backend` dispatches here. The prompt is not in the
/// command: it goes on the program's standard input (`exec::run_logged`), out of `ps`.
pub(super) trait AgentBackend {
    fn command(&self, job: &Invocation) -> (&'static str, Vec<String>);
}

struct ClaudeCode;

impl AgentBackend for ClaudeCode {
    fn command(&self, job: &Invocation) -> (&'static str, Vec<String>) {
        let Invocation {
            model,
            effort,
            dirs,
            permissions:
                Permissions {
                    allowed,
                    disallowed,
                },
            extra,
        } = *job;
        // `-p` with no prompt argument reads it from standard input
        let mut args = vec!["-p".to_string()];
        if !model.is_empty() {
            args.push("--model".into());
            args.push(model.into());
        }
        if !effort.is_empty() {
            args.push("--effort".into());
            args.push(effort.into());
        }
        for dir in dirs {
            args.push("--add-dir".into());
            args.push(dir.display().to_string());
        }
        // headless: nobody to ask, so edits and the commands the prompts name are allowed
        args.push("--permission-mode".into());
        args.push("acceptEdits".into());
        if !allowed.is_empty() {
            args.push("--allowedTools".into());
            args.extend(allowed.iter().cloned());
        }
        if !disallowed.is_empty() {
            args.push("--disallowedTools".into());
            args.extend(disallowed.iter().cloned());
        }
        args.extend(extra.iter().cloned());
        ("claude", args)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Written down, not started.
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Running => "running",
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredRun")]
pub struct RunRecord {
    pub n: u32,
    pub agent: Harness,
    pub model: String,
    pub effort: String,
    /// The instruction the run follows (`plan`, `develop`, `review`...).
    pub instruction: String,
    /// The instruction asked for the task's worktree (`worktree: true`): the run gets it when it begins.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wants_worktree: bool,
    pub status: Status,
    /// `YYYY-MM-DD HH:MM:SS` local time the run began (queued: when written).
    pub started: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// A subagent of an interactive session (`iter task solve --subagent`): iter started no
    /// process, the session closes the run (`iter task runs --close`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub subagent: bool,
    /// The tools the harness was given and refused when the run began; none for a queued run, a
    /// subagent, and a run begun before iter stored them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
}

/// A run record as stored, older ones included: those named their instruction by `kind`
/// (`execute` and `investigate` before `develop` and `check`), and the kind said whether the run
/// had a worktree.
#[derive(Deserialize)]
struct StoredRun {
    n: u32,
    agent: Harness,
    model: String,
    effort: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    instruction: Option<String>,
    #[serde(default)]
    wants_worktree: Option<bool>,
    status: Status,
    started: String,
    #[serde(default)]
    ended: Option<String>,
    #[serde(default)]
    exit_code: Option<i32>,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    worktree: Option<String>,
    #[serde(default)]
    pid: Option<u32>,
    #[serde(default)]
    subagent: bool,
    #[serde(default)]
    permissions: Option<Permissions>,
}

impl TryFrom<StoredRun> for RunRecord {
    type Error = String;

    fn try_from(s: StoredRun) -> Result<RunRecord, String> {
        let kind = s.kind.as_deref().map(|k| match k {
            "execute" => "develop",
            "investigate" => "check",
            k => k,
        });
        let instruction = s
            .instruction
            .clone()
            .or_else(|| kind.map(String::from))
            .ok_or("a run record names its instruction")?;
        let legacy_worktree = kind.is_some_and(|k| matches!(k, "develop" | "test" | "fix"));
        Ok(RunRecord {
            n: s.n,
            agent: s.agent,
            model: s.model,
            effort: s.effort,
            instruction,
            wants_worktree: s.wants_worktree.unwrap_or(legacy_worktree),
            status: s.status,
            started: s.started,
            ended: s.ended,
            exit_code: s.exit_code,
            branch: s.branch,
            worktree: s.worktree,
            pid: s.pid,
            subagent: s.subagent,
            permissions: s.permissions,
        })
    }
}

impl RunRecord {
    /// The status to show: `lost` for a running run whose process is gone, or one that never got a process after a minute.
    /// A subagent's run has no process to watch: it is running until closed.
    pub fn shown_status(&self) -> &'static str {
        match self.lost_reason() {
            Some(_) => "lost",
            None => self.status.label(),
        }
    }

    /// Why a run shows as `lost`: none for any other run.
    pub fn lost_reason(&self) -> Option<&'static str> {
        if self.subagent {
            return None;
        }
        match (self.status, self.pid) {
            (Status::Running, Some(pid)) if !alive(pid) => Some(
                "Its process is gone, and it never wrote how the run ended: \
                 it was killed, or the machine stopped.",
            ),
            (Status::Running, None) if self.age_seconds() > 60 => Some(
                "It never got a process: more than a minute after it was started, no pid was \
                 recorded, so the harness did not start.",
            ),
            _ => None,
        }
    }

    /// The harness, and whether it ran as a subagent of a session.
    pub fn agent_label(&self) -> String {
        match self.subagent {
            true => format!("{} (subagent)", self.agent.key()),
            false => self.agent.key().to_string(),
        }
    }

    pub fn is_queued(&self) -> bool {
        self.status == Status::Queued
    }

    pub fn is_running(&self) -> bool {
        self.shown_status() == "running"
    }

    fn age_seconds(&self) -> i64 {
        chrono::NaiveDateTime::parse_from_str(&self.started, "%Y-%m-%d %H:%M:%S")
            .map(|t| (chrono::Local::now().naive_local() - t).num_seconds())
            .unwrap_or(i64::MAX)
    }
}

/// Whether `pid` exists and is not a zombie (`kill -0` answers for those). Pid 0 and 1 are
/// never a run: `kill -0 0` answers for the caller's own group.
pub fn alive(pid: u32) -> bool {
    Procs::recent().alive(pid)
}

/// Asks a run's process to stop: its whole group, when `pid` is a process iter can vouch for
/// (see [`Procs::signalable`]). The record is a file the agent can write, so its `pid` is a
/// claim; there is no fallback to a bare pid.
pub fn interrupt(pid: u32) -> bool {
    interrupt_with(&SYSTEM, pid)
}

fn interrupt_with(runner: &dyn Runner, pid: u32) -> bool {
    if !Procs::scan(runner).signalable(pid) {
        return false;
    }
    runner.succeeds("kill", None, &["-TERM", "--", &format!("-{pid}")])
}

/// One `ps` of every process: `pid pgid stat comm`.
struct Procs(Vec<Proc>);

struct Proc {
    pid: u32,
    pgid: u32,
    zombie: bool,
    /// The program's file name (macOS prints a path).
    comm: String,
}

impl Procs {
    fn scan(runner: &dyn Runner) -> Procs {
        let text = runner
            .output("ps", None, &["-A", "-o", "pid=,pgid=,stat=,comm="])
            .unwrap_or_default();
        Procs(text.lines().filter_map(Proc::parse).collect())
    }

    /// The scan of the last second, or a new one: a page asks about every running record in
    /// turn, and each used to cost two spawns.
    fn recent() -> std::sync::Arc<Procs> {
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        static LAST: Mutex<Option<(Instant, Arc<Procs>)>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        match last.as_ref() {
            Some((at, procs)) if at.elapsed() < Duration::from_secs(1) => procs.clone(),
            _ => {
                let procs = Arc::new(Procs::scan(&SYSTEM));
                *last = Some((Instant::now(), procs.clone()));
                procs
            }
        }
    }

    fn get(&self, pid: u32) -> Option<&Proc> {
        self.0.iter().find(|p| p.pid == pid)
    }

    /// Exists and is not a zombie; pid 0 and 1 are never a run.
    fn alive(&self, pid: u32) -> bool {
        pid > 1 && self.get(pid).is_some_and(|p| !p.zombie)
    }

    /// Whether iter may signal `-pid`: a live process other than 0 and init that leads its own
    /// group (what `spawn_detached` makes), whose program is iter or claude, and that is
    /// neither this process nor in its group (the record could name the server).
    fn signalable(&self, pid: u32) -> bool {
        let me = std::process::id();
        let my_group = self.get(me).map(|p| p.pgid);
        pid > 1
            && pid != me
            && self.get(pid).is_some_and(|p| {
                !p.zombie
                    && p.pgid == pid
                    && Some(p.pgid) != my_group
                    && matches!(p.comm.as_str(), "iter" | "claude")
            })
    }
}

impl Proc {
    fn parse(line: &str) -> Option<Proc> {
        let mut fields = line.split_whitespace();
        let pid = fields.next()?.parse().ok()?;
        let pgid = fields.next()?.parse().ok()?;
        let stat = fields.next()?;
        // The program's path may hold spaces: it is the rest of the line.
        let comm = (0..3).fold(line.trim_start(), |rest, _| {
            rest.trim_start_matches(|c: char| !c.is_whitespace())
                .trim_start()
        });
        Some(Proc {
            pid,
            pgid,
            zombie: stat.starts_with('Z'),
            comm: comm.rsplit('/').next().unwrap_or(comm).trim().to_string(),
        })
    }
}

impl TaskDir {
    pub(super) fn runs_dir(&self) -> PathBuf {
        self.root().join("runs")
    }

    pub fn run_path(&self, n: u32) -> PathBuf {
        self.runs_dir().join(format!("{n}.yaml"))
    }

    pub fn run_log_path(&self, n: u32) -> PathBuf {
        self.runs_dir().join(format!("{n}.log"))
    }

    /// The text of run `n`'s log; [`AgentError::RunLogMissing`] when it has none (yet).
    pub fn read_log(&self, n: u32) -> AgentResult<String> {
        std::fs::read_to_string(self.run_log_path(n)).map_err(|_| AgentError::RunLogMissing(n))
    }

    pub fn run_prompt_path(&self, n: u32) -> PathBuf {
        self.runs_dir().join(format!("{n}.prompt.md"))
    }

    /// The prompt run `n` was given; [`AgentError::RunPromptMissing`] when it has none.
    pub fn read_prompt(&self, n: u32) -> AgentResult<String> {
        std::fs::read_to_string(self.run_prompt_path(n))
            .map_err(|_| AgentError::RunPromptMissing(n))
    }

    /// The next run number: one past the highest file in the folder.
    pub(super) fn next_run(&self) -> u32 {
        let highest = std::fs::read_dir(self.runs_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name();
                name.to_str()?.split('.').next()?.parse::<u32>().ok()
            })
            .max();
        highest.unwrap_or(0) + 1
    }

    /// Claims the next number: the record is created with a call that fails if it exists, so concurrent runs get distinct numbers.
    pub fn claim_run(&self) -> AgentResult<u32> {
        std::fs::create_dir_all(self.runs_dir())?;
        loop {
            let n = self.next_run();
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.run_path(n))
            {
                Ok(_) => return Ok(n),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Run `n`, or [`AgentError::RunNotFound`].
    pub fn run(&self, n: u32) -> AgentResult<RunRecord> {
        self.read_run(n)?.ok_or(AgentError::RunNotFound(n))
    }

    pub fn read_run(&self, n: u32) -> AgentResult<Option<RunRecord>> {
        let Some(text) = super::taskdir::read_optional(&self.run_path(n))? else {
            return Ok(None);
        };
        let invalid = |e| std::io::Error::new(std::io::ErrorKind::InvalidData, e);
        Ok(Some(serde_yaml::from_str(&text).map_err(invalid)?))
    }

    pub fn write_run(&self, run: &RunRecord) -> AgentResult<()> {
        std::fs::create_dir_all(self.runs_dir())?;
        let text = serde_yaml::to_string(run)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        crate::files::write_whole(&self.runs_dir(), &self.run_path(run.n), &text)?;
        self.changed();
        Ok(())
    }

    /// Every run, first first; unreadable records are skipped.
    pub fn runs(&self) -> Vec<RunRecord> {
        let Ok(entries) = std::fs::read_dir(self.runs_dir()) else {
            return Vec::new();
        };
        let mut runs: Vec<RunRecord> = entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let n: u32 = path.file_stem()?.to_str()?.parse().ok()?;
                (path.extension()? == "yaml")
                    .then(|| self.read_run(n).ok().flatten())
                    .flatten()
            })
            .collect();
        runs.sort_by_key(|r| r.n);
        runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_harness_is_read_back_by_its_key_in_any_case() {
        for key in ["claude", "Claude", "CLAUDE"] {
            assert_eq!(Harness::parse(key), Some(Harness::Claude), "{key}");
        }
        assert_eq!(Harness::parse("gpt"), None);
    }

    #[test]
    fn the_harness_dispatches_to_its_backend() {
        let dirs = [Path::new("/tasks/7")];
        let permissions = Permissions {
            allowed: vec!["Bash(git:*)".to_string()],
            ..Permissions::default()
        };
        let extra = ["--verbose".to_string()];
        let job = Invocation {
            model: "opus",
            effort: "",
            dirs: &dirs,
            permissions: &permissions,
            extra: &extra,
        };
        let (program, args) = Harness::Claude.command(&job);
        assert_eq!(program, "claude");
        assert_eq!(
            args,
            [
                "-p",
                "--model",
                "opus",
                "--add-dir",
                "/tasks/7",
                "--permission-mode",
                "acceptEdits",
                "--allowedTools",
                "Bash(git:*)",
                "--verbose",
            ]
        );
        assert_eq!(ClaudeCode.command(&job), (program, args));
    }

    fn dir(name: &str) -> TaskDir {
        TaskDir::new(crate::fixtures::scratch(&format!("run-{name}")))
    }

    fn run(n: u32) -> RunRecord {
        RunRecord {
            n,
            agent: Harness::Claude,
            model: "haiku".into(),
            effort: "medium".into(),
            instruction: "develop".into(),
            wants_worktree: true,
            status: Status::Running,
            started: "2026-10-30 10:00:00".into(),
            ended: None,
            exit_code: None,
            branch: Some("feat/x".into()),
            worktree: None,
            pid: Some(42),
            subagent: false,
            permissions: None,
        }
    }

    #[test]
    fn a_subagent_run_is_running_until_closed_and_old_records_still_read() {
        let mut r = run(1);
        (r.pid, r.subagent) = (None, true);
        assert_eq!(
            (r.shown_status(), r.agent_label().as_str()),
            ("running", "claude (subagent)")
        );
        r.subagent = false;
        assert_eq!(
            (r.shown_status(), r.agent_label().as_str()),
            ("lost", "claude")
        );
        let text = serde_yaml::to_string(&r).unwrap();
        assert!(!text.contains("subagent"), "{text}");
        let old: RunRecord = serde_yaml::from_str(&text).unwrap();
        assert!(!old.subagent);
        r.subagent = true;
        let back: RunRecord = serde_yaml::from_str(&serde_yaml::to_string(&r).unwrap()).unwrap();
        assert!(back.subagent);
    }

    #[test]
    fn runs_are_numbered_stored_and_listed_in_order() {
        let d = dir("list");
        assert_eq!((d.next_run(), d.runs()), (1, vec![]));
        d.write_run(&run(1)).unwrap();
        d.write_run(&run(2)).unwrap();
        let mut first = run(1);
        first.status = Status::Done;
        first.exit_code = Some(0);
        d.write_run(&first).unwrap();
        assert_eq!(d.next_run(), 3);
        assert_eq!(d.runs(), vec![first, run(2)]);
        assert_eq!(d.read_run(9).unwrap(), None);
    }

    /// R1 of task 456: a run's stored lists survive a read and a write (the detached worker reads
    /// the record and writes it back); a record without them still reads and writes none.
    /// Fails today: `RunRecord` has no `permissions`, so writing the record back drops them.
    #[test]
    fn stored_permissions_survive_a_read_and_a_write_and_old_records_have_none() {
        let d = dir("permissions");
        d.write_run(&run(1)).unwrap();
        crate::fixtures::store_permissions(&d, 1, &["Bash(make old *)"], &["WebFetch"]);
        let read = d
            .read_run(1)
            .unwrap()
            .expect("a record with permissions reads");
        d.write_run(&read).unwrap();
        assert_eq!(
            crate::fixtures::stored_permissions(&d, 1),
            Some((vec!["Bash(make old *)".into()], vec!["WebFetch".into()])),
            "{}",
            std::fs::read_to_string(d.run_path(1)).unwrap()
        );

        d.write_run(&run(2)).unwrap();
        let old = d.read_run(2).unwrap().expect("an old record reads");
        d.write_run(&old).unwrap();
        assert_eq!(
            crate::fixtures::stored_permissions(&d, 2),
            None,
            "none written for an old run"
        );
    }

    fn ps(rows: &[&str]) -> crate::process::fake::FakeRunner {
        let runner = crate::process::fake::FakeRunner::default();
        runner.reply("ps ", &rows.join("\n"));
        runner
    }

    fn kills(runner: &crate::process::fake::FakeRunner) -> Vec<String> {
        let calls = runner.calls();
        calls
            .into_iter()
            .filter(|c| c.starts_with("kill"))
            .collect()
    }

    #[test]
    fn a_pid_below_two_is_never_signalled() {
        let runner = ps(&["0 0 Ss kernel_task", "1 1 Ss /sbin/launchd", "2 2 S iter"]);
        assert!(!interrupt_with(&runner, 0));
        assert!(!interrupt_with(&runner, 1));
        assert!(kills(&runner).is_empty());
        assert!(!alive(0) && !alive(1));
    }

    #[test]
    fn many_pids_cost_one_ps_and_zombies_are_not_alive() {
        let runner = ps(&["10 10 S iter", "11 11 Z iter", "12 12 R claude"]);
        let procs = Procs::scan(&runner);
        assert_eq!(runner.calls().len(), 1);
        assert!(procs.alive(10) && !procs.alive(11) && procs.alive(12));
        assert!(!procs.alive(13) && !procs.alive(0) && !procs.alive(1));
        assert_eq!(runner.calls().len(), 1, "asking again does not spawn");
    }

    #[test]
    fn a_group_leader_that_is_iter_or_claude_is_signalled_by_group() {
        let runner = ps(&["500 500 S /usr/local/bin/iter", "600 600 S+ claude"]);
        assert!(interrupt_with(&runner, 500));
        assert!(interrupt_with(&runner, 600));
        assert_eq!(kills(&runner), ["kill -TERM -- -500", "kill -TERM -- -600"]);
    }

    #[test]
    fn a_foreign_group_or_program_is_not_signalled() {
        let runner = ps(&[
            "500 1 S iter",
            "501 501 S vim",
            "502 502 Z iter",
            "503 503 S Google Chrome Helper",
        ]);
        for pid in [500, 501, 502, 503, 999] {
            assert!(!interrupt_with(&runner, pid), "{pid}");
        }
        assert!(kills(&runner).is_empty());
    }

    #[test]
    fn this_process_and_its_group_are_not_signalled() {
        let me = std::process::id();
        let runner = ps(&[
            &format!("{me} {me} S iter"),
            &format!("{} {me} S claude", me + 1),
        ]);
        assert!(!interrupt_with(&runner, me));
        assert!(!interrupt_with(&runner, me + 1));
        assert!(kills(&runner).is_empty());
    }

    #[test]
    fn a_program_path_with_spaces_is_read_whole() {
        let p = Proc::parse(" 77  77 S  /Applications/My App/iter").unwrap();
        assert_eq!((p.pid, p.pgid, p.comm.as_str()), (77, 77, "iter"));
        assert!(Proc::parse("garbage").is_none());
    }

    #[test]
    fn claude_runs_headless_with_the_prompt_and_the_model() {
        let dir = Path::new("/n/tasks/1");
        let (program, args) = Harness::Claude.command(&Invocation {
            model: "haiku",
            effort: "low",
            dirs: &[dir],
            permissions: &Permissions {
                allowed: vec!["Bash(git *)".into()],
                ..Permissions::default()
            },
            extra: &["--verbose".into()],
        });
        assert_eq!(program, "claude");
        assert_eq!(args[..5], ["-p", "--model", "haiku", "--effort", "low"]);
        assert!(args.windows(2).any(|w| w == ["--add-dir", "/n/tasks/1"]));
        assert!(
            args.windows(2)
                .any(|w| w == ["--allowedTools", "Bash(git *)"])
        );
        assert_eq!(args.last().map(String::as_str), Some("--verbose"));
        let (_, bare) = Harness::Claude.command(&Invocation::default());
        assert!(!bare.contains(&"--model".to_string()) && !bare.contains(&"--effort".to_string()));
    }

    /// R3 of task 245: what the instruction denies goes to `--disallowedTools`, after the allowed
    /// list and before the extra arguments; nothing denied, no flag.
    #[test]
    fn what_is_denied_goes_to_disallowed_tools() {
        let mut permissions = Permissions {
            allowed: vec!["Bash(cargo test *)".to_string()],
            disallowed: vec!["Bash".to_string(), "WebFetch".to_string()],
        };
        let extra = ["--verbose".to_string()];
        let (_, args) = Harness::Claude.command(&Invocation {
            permissions: &permissions,
            extra: &extra,
            ..Invocation::default()
        });
        assert_eq!(
            args[args.len() - 6..],
            [
                "--allowedTools",
                "Bash(cargo test *)",
                "--disallowedTools",
                "Bash",
                "WebFetch",
                "--verbose",
            ]
        );
        permissions.disallowed.clear();
        let (_, bare) = Harness::Claude.command(&Invocation {
            permissions: &permissions,
            ..Invocation::default()
        });
        assert!(!bare.contains(&"--disallowedTools".to_string()), "{bare:?}");
    }
}
