//! The brain: one Claude session per conversation. The first turn runs `claude -p --output-format
//! json` with the `voice` instruction before the words; the JSON gives the reply and the session
//! id, and later turns `--resume` it. What keeps it from closing or deleting anything is not a gate
//! in this code but the permissions of the run: `dontAsk` (what no rule allows is refused), only
//! the shell and the readers as tools, none of the user's settings or hooks, [`ALLOWED`] and
//! [`DENIED`] (deny wins).

use iter_core::error::IterError;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What the voice agent may run (in `dontAsk` mode anything else is refused, never asked):
/// reads, `task new` with a name (without one iter opens nvim, which has no terminal here),
/// `session new`, `task solve` handing a task to the planner and nothing more, task notes, and its
/// own Read/Grep/Glob over the past transcripts in its working folder. Nothing closes, deletes,
/// stops or pushes.
pub const ALLOWED: &[&str] = &[
    "Bash(iter task list*)",
    "Bash(iter task info *)",
    "Bash(iter task plan * --show)",
    "Bash(iter project list*)",
    "Bash(iter task new * --name *)",
    "Bash(iter session new *)",
    "Bash(iter task solve * --instruction plan --yes)",
    "Bash(iter note list*)",
    "Bash(iter note show*)",
    "Bash(iter note read *)",
    "Bash(iter note sketch list*)",
    "Bash(iter note sketch read *)",
    "Bash(iter note task list*)",
    "Bash(iter note task read *)",
    "Bash(iter note task new *)",
    "Bash(iter wiki find *)",
    "Bash(iter wiki show *)",
    "Read",
    "Grep",
    "Glob",
];

/// What the voice agent may never run, whatever allows it (a deny rule wins over an allow rule and
/// over the read-only commands Claude Code allows by itself): every `iter` subcommand that closes,
/// deletes, stops, edits or pushes, as `iter --help` lists them (`org` is `organization`'s alias),
/// and `--replace` anywhere (it overwrites a note).
pub const DENIED: &[&str] = &[
    "Bash(iter task done*)",
    "Bash(iter task delete*)",
    "Bash(iter task edit*)",
    "Bash(iter task push*)",
    "Bash(iter task run-worker*)",
    "Bash(iter project delete*)",
    "Bash(iter project edit*)",
    "Bash(iter organization delete*)",
    "Bash(iter organization edit*)",
    "Bash(iter organization push*)",
    "Bash(iter organization key*)",
    "Bash(iter org delete*)",
    "Bash(iter org edit*)",
    "Bash(iter org push*)",
    "Bash(iter org key*)",
    "Bash(iter tag delete*)",
    "Bash(iter tag edit*)",
    "Bash(iter board delete*)",
    "Bash(iter board edit*)",
    "Bash(iter session stop*)",
    "Bash(iter wiki mv*)",
    "Bash(iter internal*)",
    "Bash(iter comment*)",
    "Bash(* --replace*)",
];

pub trait Brain {
    /// The reply to what the user said.
    fn reply(&mut self, said: &str) -> crate::Result<String>;
    /// Drops the session: the next reply starts a new one.
    fn forget(&mut self);
    /// The id of the session, once a reply gave one.
    fn session(&self) -> Option<String>;
}

/// `claude`'s arguments for a turn: print mode, JSON out, the model, `--resume` after the first
/// turn, then the permissions, the same on every turn: `dontAsk`, only the shell and the readers,
/// no settings file (so no hook or foreign rule of the user's applies; the login is not a
/// setting), the allow list and the deny list last. The prompt goes on standard input.
pub fn args(model: &str, resume: Option<&str>) -> Vec<String> {
    let mut argv: Vec<String> = ["-p", "--output-format", "json", "--model", model]
        .into_iter()
        .map(String::from)
        .collect();
    if let Some(id) = resume {
        argv.extend(["--resume".to_string(), id.to_string()]);
    }
    argv.extend(
        [
            "--permission-mode",
            "dontAsk",
            "--tools",
            "Bash,Read,Grep,Glob",
            "--setting-sources",
            "",
        ]
        .map(String::from),
    );
    argv.push("--allowedTools".into());
    argv.extend(ALLOWED.iter().map(|t| t.to_string()));
    argv.push("--disallowedTools".into());
    argv.extend(DENIED.iter().map(|t| t.to_string()));
    argv
}

/// The reply and the session id of `claude -p --output-format json`'s answer.
pub fn parse_reply(json: &str) -> crate::Result<(String, String)> {
    let value: serde_json::Value = serde_json::from_str(json.trim())
        .map_err(|_| IterError::CommandFailed(format!("claude answered: {}", json.trim())))?;
    let text = value["result"].as_str().unwrap_or_default().to_string();
    if value["is_error"].as_bool() == Some(true) {
        return Err(IterError::CommandFailed(format!("claude failed: {text}")));
    }
    let id = value["session_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| IterError::CommandFailed("claude gave no session id".into()))?;
    Ok((text, id.to_string()))
}

/// The first message of a conversation: the instruction, then what the user said.
pub fn first_message(instruction: &str, said: &str) -> String {
    format!(
        "{}\n\n## What the user said\n\n{said}\n",
        instruction.trim_end()
    )
}

/// The command that opens the session by hand (`claude` finds a session by its folder).
pub fn inspect_line(dir: &Path, id: &str) -> String {
    format!(
        "cd {} && claude --resume {}",
        iter_core::process::shell_word(&dir.display().to_string()),
        iter_core::process::shell_word(id)
    )
}

/// The real brain: `program` (`claude`) run in `cwd` (the transcripts folder).
pub struct Claude {
    program: PathBuf,
    cwd: PathBuf,
    model: String,
    instruction: String,
    session: Option<String>,
}

impl Claude {
    pub fn new(program: PathBuf, cwd: PathBuf, model: String, instruction: String) -> Self {
        Claude {
            program,
            cwd,
            model,
            instruction,
            session: None,
        }
    }
}

impl Brain for Claude {
    fn reply(&mut self, said: &str) -> crate::Result<String> {
        let prompt = match self.session {
            Some(_) => said.to_string(),
            None => first_message(&self.instruction, said),
        };
        std::fs::create_dir_all(&self.cwd)?;
        let mut child = Command::new(&self.program)
            .args(args(&self.model, self.session.as_deref()))
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| IterError::Spawn {
                tool: "claude",
                source,
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            // a claude that exits early closes the pipe: its exit status says why
            let _ = stdin.write_all(prompt.as_bytes());
        }
        let out = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() && stdout.trim().is_empty() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(IterError::CommandFailed(format!(
                "claude {}: {}",
                out.status,
                stderr.trim()
            )));
        }
        let (reply, id) = parse_reply(&stdout)?;
        self.session = Some(id);
        Ok(reply)
    }

    fn forget(&mut self) {
        self.session = None;
    }

    fn session(&self) -> Option<String> {
        self.session.clone()
    }
}
