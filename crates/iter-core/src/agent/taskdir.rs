//! A task's folder (`tasks/<id>/` in the project's notes): plan, notes, sketches. Kept with the notes so discarding a branch keeps them.

use crate::agent::plan::{self, Progress, State};
use crate::claude_transcript::{self, Mark};
use crate::db::{Db, Table};
use crate::error::{AgentError, AgentResult};
use crate::error::{IterError, Result};
use crate::files::write_whole;
use crate::models::{Project, Task};
use crate::notes;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The name of the awaiting marker in a task folder.
pub const AWAITING: &str = "awaiting";

/// The most of what was asked the marker keeps: a longer text keeps its end, where the
/// question is.
pub const ASKED_MAX: usize = 16 * 1024;

/// What a waiting claude is waiting for (task 344, round 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskedKind {
    /// claude stopped: text answers it
    Question,
    /// a dialog is open (a permission prompt, a menu): only the user answers it, in the session
    Notice,
}

impl AskedKind {
    /// The first line of the marker.
    fn word(self) -> &'static str {
        match self {
            AskedKind::Question => "question",
            AskedKind::Notice => "notice",
        }
    }
}

/// What the marker holds: the kind and the text (empty when nothing was recorded).
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub kind: AskedKind,
    pub text: String,
}

impl Asked {
    /// `text` cut to its last [`ASKED_MAX`] bytes (at a character boundary).
    pub fn new(kind: AskedKind, text: &str) -> Asked {
        let mut start = text.len().saturating_sub(ASKED_MAX);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        Asked {
            kind,
            text: text[start..].to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TaskDir {
    root: PathBuf,
    /// Where a write that can change the task's state says so: the bus folder beside the
    /// database the folder was found through, and the task's id. A folder made with
    /// [`TaskDir::new`] knows no database and says nothing.
    bus: Option<(PathBuf, i64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
}

impl TaskDir {
    pub fn new(root: PathBuf) -> TaskDir {
        TaskDir { root, bus: None }
    }

    /// Tells the bus the task's state may have changed (never fails the write that asks).
    pub(super) fn changed(&self) {
        if let Some((dir, task)) = &self.bus {
            crate::bus::publish(dir, *task);
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn plan_path(&self) -> PathBuf {
        self.root.join("plan.md")
    }

    /// The plan before the last replacement.
    pub(super) fn previous_plan_path(&self) -> PathBuf {
        self.root.join("plan.prev.md")
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.root.join("notes")
    }

    pub fn sketches_dir(&self) -> PathBuf {
        self.root.join("sketches")
    }

    /// The marker the claude hooks leave while claude waits for the user (task 340).
    pub fn awaiting_path(&self) -> PathBuf {
        self.root.join(AWAITING)
    }

    pub fn is_awaiting(&self) -> bool {
        self.awaiting_path().is_file()
    }

    /// What the waiting claude asked, read off the marker; none when it is not waiting. An
    /// empty marker (an older build, a hook with no payload) is a question with nothing recorded.
    pub fn asked(&self) -> Option<Asked> {
        let raw = std::fs::read_to_string(self.awaiting_path()).ok()?;
        let (first, rest) = raw.split_once('\n').unwrap_or((raw.as_str(), ""));
        Some(match first {
            "question" => Asked::new(AskedKind::Question, rest),
            "notice" => Asked::new(AskedKind::Notice, rest),
            _ => Asked::new(AskedKind::Question, &raw),
        })
    }

    /// Makes (`Some`, holding what was asked) or removes (`None`) the marker; idempotent, and
    /// the file is only written when what it holds changes, so the live version moves only on
    /// a real change.
    pub fn set_awaiting(&self, asked: Option<&Asked>) -> std::io::Result<()> {
        let path = self.awaiting_path();
        match asked {
            Some(asked) => {
                let asked = Asked::new(asked.kind, &asked.text);
                if self.asked().as_ref() == Some(&asked) {
                    return Ok(());
                }
                std::fs::create_dir_all(&self.root)?;
                let text = format!("{}\n{}", asked.kind.word(), asked.text);
                write_whole(&self.root, &path, &text)?;
                self.changed();
                Ok(())
            }
            None => match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                Err(_) => Ok(()),
                Ok(()) => {
                    self.changed();
                    Ok(())
                }
            },
        }
    }

    /// The record of the transcript the task's claude writes (task 425).
    pub fn transcript_record_path(&self) -> PathBuf {
        self.root.join(claude_transcript::RECORD)
    }

    /// What a hook does with its payload's `transcript_path`: remembers the path, and where the
    /// transcript ends now, so an interrupt written after it reads as claude waiting. Not told
    /// to the bus: a hook runs on every tool call.
    pub fn record_transcript(&self, path: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let text = Mark::now(path).text();
        write_whole(&self.root, &self.transcript_record_path(), &text)
    }

    /// The recorded transcript recorded again where it ends now (a hook that names none, an
    /// answer sent): an interrupt before now no longer counts. Nothing recorded: nothing done.
    pub fn restamp_transcript(&self) -> std::io::Result<()> {
        match self.transcript() {
            Some(path) => self.record_transcript(&path),
            None => Ok(()),
        }
    }

    /// Forgets the recorded transcript (a new session: its claude writes another one).
    pub fn forget_transcript(&self) -> std::io::Result<()> {
        match std::fs::remove_file(self.transcript_record_path()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// The transcript the task's claude writes, as its last hook recorded it.
    pub fn transcript(&self) -> Option<PathBuf> {
        Mark::read(&self.transcript_record_path()).map(|m| m.path)
    }

    /// What claude waits for, read off the marker after settling an interrupt into it: when the
    /// user interrupted claude (Esc, which fires no hook) after its last hook, the marker becomes
    /// a question (its own when it holds one, else with nothing recorded: a dialog's notice went
    /// with the Esc), told to the bus, and the record moves to where the transcript ends now, so
    /// the next read reads no transcript. A write that fails still answers the question.
    pub fn waiting(&self) -> Option<Asked> {
        let asked = self.asked();
        let interrupted =
            Mark::read(&self.transcript_record_path()).is_some_and(|m| m.interrupted());
        if !interrupted {
            return asked;
        }
        let question = match asked {
            Some(asked) if asked.kind == AskedKind::Question => asked,
            _ => Asked::new(AskedKind::Question, ""),
        };
        // the marker first: a crash before the restamp settles again rather than losing it
        if self.set_awaiting(Some(&question)).is_ok() {
            let _ = self.restamp_transcript();
        }
        Some(question)
    }

    pub fn ensure(&self) -> AgentResult<()> {
        std::fs::create_dir_all(self.notes_dir())?;
        Ok(std::fs::create_dir_all(self.sketches_dir())?)
    }

    pub fn read_plan(&self) -> AgentResult<Option<String>> {
        Ok(read_optional(&self.plan_path())?)
    }

    /// Replaces the plan atomically: a reader never sees half of it.
    pub fn write_plan(&self, text: &str) -> AgentResult<()> {
        self.ensure()?;
        write_whole(&self.root, &self.plan_path(), text)?;
        self.changed();
        Ok(())
    }

    /// Read-modify-write of the plan under its lock, so concurrent writers (agent, page) do not lose changes; `change` returns `None` to leave it.
    pub fn update_plan<T>(
        &self,
        change: impl FnOnce(Option<String>) -> std::result::Result<(Option<String>, T), IterError>,
    ) -> Result<T> {
        self.ensure()?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join(".plan.lock"))?;
        lock.lock()?;
        let (new, out) = change(self.read_plan()?)?;
        if let Some(text) = new {
            self.write_plan(&text)?;
        }
        Ok(out)
    }

    pub fn files(dir: &Path) -> Vec<File> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut files: Vec<File> = entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let name = path.file_stem()?.to_str()?.to_string();
                let md = path.extension().is_some_and(|x| x == "md");
                (md && path.is_file() && !name.starts_with('.')).then(|| File {
                    name,
                    modified: e.metadata().and_then(|m| m.modified()).ok(),
                    path,
                })
            })
            .collect();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        files
    }
}

/// The text of `path`; none when there is no such file.
pub(super) fn read_optional(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The folder of `task`: in the project's notes, else (no notes anywhere) iter's config directory `tasks/<id>/`.
pub fn of(db: &Db, project: &Project, task: &Task) -> Result<TaskDir> {
    let org = db.org_of(project)?;
    let mut dir = TaskDir::new(match notes::project_dir(project, &org) {
        Some(dir) => notes::task_dir(&dir, task.id()),
        None => notes::task_dir(&crate::config::config_dir()?, task.id()),
    });
    dir.bus = db.path().map(|file| (crate::bus::dir_of(&file), task.id()));
    Ok(dir)
}

/// Whether the task's folder is in the project's notes (part of its wiki), not the config fallback.
pub fn in_notes(db: &Db, project: &Project) -> Result<bool> {
    Ok(notes::project_dir(project, &db.org_of(project)?).is_some())
}

pub struct Saved {
    pub steps: usize,
    pub problems: Vec<String>,
}

/// Saves `text` as the plan, numbering every step. Empty is refused; a missing Goal or Checklist is saved and reported.
pub fn save_plan(dir: &TaskDir, text: &str) -> Result<Saved> {
    if text.trim().is_empty() {
        return Err(AgentError::EmptyPlan.into());
    }
    let mut text = plan::normalize(text);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    dir.update_plan(|old| {
        // one level of undo
        if let Some(old) = old
            && old != text
        {
            write_whole(dir.root(), &dir.previous_plan_path(), &old)?;
        }
        Ok((
            Some(text.clone()),
            Saved {
                steps: plan::parse(&text).items.len(),
                problems: plan::problems(&text),
            },
        ))
    })
}

pub fn mark_step(dir: &TaskDir, id: &str, state: State) -> Result<Progress> {
    dir.update_plan(|content| {
        let content = content.ok_or(AgentError::NoPlan)?;
        let marked = plan::mark(&content, id, state).map_err(AgentError::from)?;
        let progress = plan::parse(&marked).progress();
        Ok((Some(marked), progress))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn a_plan_is_written_whole_and_read_back() {
        let dir = TaskDir::new(fixtures::scratch("taskdir-plan").join("tasks/7"));
        assert_eq!(dir.read_plan().unwrap(), None);
        dir.write_plan("## Goal\nx\n").unwrap();
        assert_eq!(dir.read_plan().unwrap().as_deref(), Some("## Goal\nx\n"));
        dir.write_plan("## Goal\ny\n").unwrap();
        assert_eq!(dir.read_plan().unwrap().as_deref(), Some("## Goal\ny\n"));
        assert!(dir.notes_dir().is_dir() && dir.sketches_dir().is_dir());
        let left: Vec<_> = std::fs::read_dir(dir.root())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(left.iter().all(|n| !n.ends_with(".tmp")), "{left:?}");
    }

    #[test]
    fn files_are_the_markdown_ones_by_name() {
        let dir = TaskDir::new(fixtures::scratch("taskdir-files"));
        dir.ensure().unwrap();
        for name in ["b.md", "a.md", "c.txt", ".hidden.md"] {
            std::fs::write(dir.sketches_dir().join(name), "x").unwrap();
        }
        let names: Vec<_> = TaskDir::files(&dir.sketches_dir())
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, ["a", "b"]);
        assert!(TaskDir::files(&dir.root().join("missing")).is_empty());
    }

    #[test]
    fn saving_numbers_the_steps_and_says_what_is_missing() {
        let dir = TaskDir::new(fixtures::scratch("agentcmd-save").join("tasks/1"));
        let saved = save_plan(
            &dir,
            "## Goal\nx\n\n## Checklist\n- [ ] a\n- [ ] (verify) b",
        )
        .unwrap();
        assert_eq!((saved.steps, saved.problems.len()), (2, 0));
        assert_eq!(
            dir.read_plan().unwrap().unwrap(),
            "## Goal\nx\n\n## Checklist\n- [ ] {s1} a\n- [ ] {s2} (verify) b\n"
        );
        let saved = save_plan(&dir, "only prose").unwrap();
        assert_eq!(saved.steps, 0);
        assert_eq!(saved.problems.len(), 2);
        assert!(save_plan(&dir, "  \n").is_err());
        assert_eq!(dir.read_plan().unwrap().unwrap(), "only prose\n");
        let previous = std::fs::read_to_string(dir.previous_plan_path()).unwrap();
        assert!(previous.contains("{s1} a"), "{previous}");
        save_plan(&dir, "only prose").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.previous_plan_path()).unwrap(),
            previous
        );
    }

    // ---- task 344, round 5, decision 1: the marker holds what was asked ----

    fn question(text: &str) -> Asked {
        Asked {
            kind: AskedKind::Question,
            text: text.into(),
        }
    }

    fn notice(text: &str) -> Asked {
        Asked {
            kind: AskedKind::Notice,
            text: text.into(),
        }
    }

    /// The kind on the first line, the text after it; read back as written. Still the one file
    /// `is_awaiting` and the live watcher look at.
    #[test]
    fn the_marker_keeps_the_kind_and_the_text() {
        let dir = TaskDir::new(fixtures::scratch("taskdir-asked").join("tasks/7"));
        assert_eq!(dir.asked(), None, "no marker, nothing asked");
        let q = question("Shall I use Postgres or SQLite?\nSay which.");
        dir.set_awaiting(Some(&q)).unwrap();
        assert!(dir.is_awaiting());
        assert_eq!(dir.asked(), Some(q));
        let raw = std::fs::read_to_string(dir.awaiting_path()).unwrap();
        assert!(raw.starts_with("question\n"), "kind first: {raw:?}");
        assert!(
            raw.contains("Shall I use Postgres or SQLite?\nSay which."),
            "{raw:?}"
        );
        let n = notice("Claude needs your permission to use Bash");
        dir.set_awaiting(Some(&n)).unwrap();
        assert_eq!(dir.asked(), Some(n));
        let raw = std::fs::read_to_string(dir.awaiting_path()).unwrap();
        assert!(raw.starts_with("notice\n"), "kind first: {raw:?}");
    }

    /// A marker written by hand in the format (a hook of another build, a test) reads back.
    #[test]
    fn a_marker_in_the_format_is_read() {
        let dir = TaskDir::new(fixtures::scratch("taskdir-asked-format").join("tasks/7"));
        std::fs::create_dir_all(dir.root()).unwrap();
        std::fs::write(dir.awaiting_path(), "notice\nAllow Bash(rm x)?").unwrap();
        assert_eq!(dir.asked(), Some(notice("Allow Bash(rm x)?")));
        std::fs::write(dir.awaiting_path(), "question\nWhich colour?\n").unwrap();
        assert_eq!(
            dir.asked().map(|a| (a.kind, a.text.trim_end().to_string())),
            Some((AskedKind::Question, "Which colour?".to_string()))
        );
    }

    /// The marker of today's build (and of a hook with no payload) is an empty file: still
    /// waiting, nothing recorded, counted as a question.
    #[test]
    fn an_empty_marker_is_waiting_with_nothing_recorded() {
        let dir = TaskDir::new(fixtures::scratch("taskdir-asked-empty").join("tasks/7"));
        std::fs::create_dir_all(dir.root()).unwrap();
        std::fs::write(dir.awaiting_path(), "").unwrap();
        assert!(dir.is_awaiting());
        assert_eq!(dir.asked(), Some(question("")));
    }

    /// Written only when the content changes, so the live version moves only on a real change.
    #[test]
    fn the_same_text_written_twice_leaves_the_file_alone() {
        let dir = TaskDir::new(fixtures::scratch("taskdir-asked-same").join("tasks/7"));
        let q = question("Which database?");
        dir.set_awaiting(Some(&q)).unwrap();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        std::fs::File::options()
            .write(true)
            .open(dir.awaiting_path())
            .unwrap()
            .set_modified(old)
            .unwrap();
        dir.set_awaiting(Some(&q)).unwrap();
        let modified = std::fs::metadata(dir.awaiting_path())
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(modified, old, "rewritten with the same content");
        dir.set_awaiting(Some(&question("Which colour?"))).unwrap();
        let modified = std::fs::metadata(dir.awaiting_path())
            .unwrap()
            .modified()
            .unwrap();
        assert_ne!(modified, old, "a new question is written");
    }

    /// `working` removes the marker; removing it again is no error.
    #[test]
    fn working_removes_the_marker() {
        let dir = TaskDir::new(fixtures::scratch("taskdir-asked-off").join("tasks/7"));
        dir.set_awaiting(Some(&question("Which?"))).unwrap();
        dir.set_awaiting(None).unwrap();
        assert!(!dir.awaiting_path().exists());
        assert_eq!(dir.asked(), None);
        dir.set_awaiting(None).unwrap();
    }

    /// A text over 16 kB keeps its end: the question is at the end of a long message.
    #[test]
    fn a_long_text_keeps_its_end() {
        assert_eq!(ASKED_MAX, 16 * 1024);
        let dir = TaskDir::new(fixtures::scratch("taskdir-asked-long").join("tasks/7"));
        let text = format!(
            "FIRST LINE\n{}\nShall I go on with the second half?",
            "a long page of text. ".repeat(1500)
        );
        assert!(text.len() > 20_000);
        dir.set_awaiting(Some(&question(&text))).unwrap();
        let kept = dir.asked().expect("waiting").text;
        assert!(kept.len() <= ASKED_MAX, "{} bytes kept", kept.len());
        assert!(
            kept.len() > ASKED_MAX - 64,
            "only {} bytes kept",
            kept.len()
        );
        assert!(
            kept.ends_with("Shall I go on with the second half?"),
            "the end: {}",
            &kept[kept.len().saturating_sub(80)..]
        );
        assert!(!kept.contains("FIRST LINE"), "the start is dropped");
        assert!(text.ends_with(&kept), "a tail of the text");
    }

    #[test]
    fn marking_a_step_edits_only_its_checkbox_and_reports_progress() {
        let dir = TaskDir::new(fixtures::scratch("agentcmd-mark").join("tasks/1"));
        assert!(
            mark_step(&dir, "s1", State::Done)
                .unwrap_err()
                .to_string()
                .contains("no plan yet")
        );
        save_plan(&dir, "## Goal\ng\n## Checklist\n- [ ] a\n- [ ] b\n  more\n").unwrap();
        let p = mark_step(&dir, "s2", State::Doing).unwrap();
        assert_eq!((p.done, p.doing, p.total), (0, 1, 2));
        let p = mark_step(&dir, "s1", State::Done).unwrap();
        assert_eq!((p.done, p.doing, p.total), (1, 1, 2));
        assert_eq!(
            dir.read_plan().unwrap().unwrap(),
            "## Goal\ng\n## Checklist\n- [x] {s1} a\n- [~] {s2} b\n  more\n"
        );
        let e = mark_step(&dir, "s9", State::Done).unwrap_err().to_string();
        assert_eq!(e, "no step 's9' (the steps are s1, s2)");
    }
}
