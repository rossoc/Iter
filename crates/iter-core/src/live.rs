//! The live version: one number that moves when what the pages show may have changed, so the web
//! app can update itself (`GET /live`). It moves when iter.db gets a commit from another
//! connection (SQLite's `data_version`, read on a connection kept open only for that) and when a
//! `.md` or `.yaml` file, a run's log or a task's `awaiting` marker, is made, changed or removed under an organization's or project's notes
//! folder or the config folder's `tasks/` (a task's notes, sketches, runs and plan), and when a
//! task's claude is interrupted (Esc) after its last hook, or a hook ends that (task 425). Anything
//! else leaves it alone. Asking costs a pragma, two small selects and a walk of those folders.

use crate::app::App;
use crate::claude_transcript::{self, Mark};
use crate::config::config_dir;
use crate::db::Db;
use crate::error::{IterError, Result};
use crate::models::{Organization, Project};
use crate::notes;
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

/// How deep under a notes folder files are watched: `tasks/<id>/runs/<n>.yaml` is four down.
const DEPTH: usize = 6;

pub struct Version {
    /// A connection of its own: `data_version` ignores the connection's own commits, and this
    /// one never writes.
    db: Db,
}

impl Version {
    /// Watches the database `app` is over, and the folders its rows name. A database in memory
    /// has nothing another connection could commit to, so it is refused.
    pub fn open(app: &App) -> Result<Version> {
        let path = app.db.path().ok_or_else(|| {
            IterError::Io(std::io::Error::other(
                "a database in memory has no live version",
            ))
        })?;
        Ok(Version {
            db: Db::open(path)?,
        })
    }

    /// The version now: equal numbers mean nothing watched has changed in between.
    pub fn current(&self) -> u64 {
        let parts = self.parts();
        let mut hasher = DefaultHasher::new();
        parts.hash(&mut hasher);
        hasher.finish()
    }

    /// The version in two parts: what every page may show (the database, the notes), and the run
    /// logs, which only a page following a running agent shows. A log grows with every line an
    /// agent prints, so the pages that do not show one leave its part alone.
    pub fn parts(&self) -> Parts {
        let (mut pages, mut logs) = (DefaultHasher::new(), DefaultHasher::new());
        // an error reads as a version of its own, so a database that comes back moves it
        self.db.data_version().ok().hash(&mut pages);
        for root in roots(&self.db) {
            let mut files = Vec::new();
            walk(&root, DEPTH, &mut files);
            files.sort();
            let (log, other): (Vec<&Seen>, Vec<&Seen>) =
                files.iter().partition(|f| is_run_log(&f.path));
            other.hash(&mut pages);
            log.hash(&mut logs);
        }
        Parts {
            pages: pages.finish(),
            logs: logs.finish(),
        }
    }
}

/// [`Version::parts`]: equal parts mean nothing of that kind changed in between.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Parts {
    pub pages: u64,
    pub logs: u64,
}

impl std::fmt::Display for Parts {
    /// `<pages>.<logs>`: what `GET /live` sends and `live.js` splits.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.pages, self.logs)
    }
}

/// The folders to watch, a folder inside another watched one left out (a project's folder is
/// often inside its organization's).
fn roots(db: &Db) -> Vec<PathBuf> {
    let orgs: Vec<Organization> = db.list().unwrap_or_default();
    let projects: Vec<Project> = db.list().unwrap_or_default();
    let mut all: BTreeSet<PathBuf> = orgs.iter().filter_map(notes::org_dir).collect();
    for project in &projects {
        let org = project
            .organization_id
            .and_then(|id| orgs.iter().find(|o| o.id == Some(id)).cloned());
        all.extend(notes::project_dir(project, &org));
    }
    if let Ok(config) = config_dir() {
        all.insert(config.join("tasks"));
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    // sorted, so a folder comes before the folders inside it
    for dir in all {
        if !roots.iter().any(|r| dir.starts_with(r)) {
            roots.push(dir);
        }
    }
    roots
}

/// What tells one state of a file from another.
#[derive(Hash, PartialEq, Eq, PartialOrd, Ord)]
struct Seen {
    path: PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
}

/// A run's log (`runs/<n>.log`): a running agent's page follows it. It moves the version only as
/// often as `/live` is asked, since only its size and time are compared.
fn is_run_log(path: &Path) -> bool {
    path.extension().is_some_and(|x| x == "log")
        && path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|dir| dir == "runs")
}

/// The claude hooks' `tasks/<id>/awaiting` marker (task 340): made and removed as claude waits
/// for the user and goes back to work, so the pages show the task Awaiting without a reload. The
/// name is `agent::taskdir::AWAITING`, which this module ranks below.
fn is_awaiting_marker(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == "awaiting")
        && path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .is_some_and(|dir| dir == "tasks")
}

/// The record of the transcript a task's claude writes, `tasks/<id>/transcript` (task 425):
/// rewritten by every hook, so only whether the transcript ends on an interrupt after it is
/// looked at, not its size or time; claude working moves nothing.
fn is_transcript_record(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n == claude_transcript::RECORD)
        && path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .is_some_and(|dir| dir == "tasks")
}

/// The `.md` and `.yaml` files, the run logs and the awaiting markers, under `dir`, and for each
/// transcript record whether its claude was interrupted; hidden files and folders (`.git`,
/// `.obsidian`) and links skipped.
fn walk(dir: &Path, depth: usize, out: &mut Vec<Seen>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|x| x.to_str());
        if kind.is_dir() {
            if depth > 0 {
                walk(&path, depth - 1, out);
            }
        } else if kind.is_file() && is_transcript_record(&path) {
            let interrupted = Mark::read(&path).is_some_and(|m| m.interrupted());
            out.push(Seen {
                path,
                len: u64::from(interrupted),
                modified: None,
            });
        } else if kind.is_file()
            && (matches!(ext, Some("md" | "yaml" | "yml"))
                || is_run_log(&path)
                || is_awaiting_marker(&path))
            && let Ok(meta) = entry.metadata()
        {
            out.push(Seen {
                path,
                len: meta.len(),
                modified: meta.modified().ok(),
            });
        }
    }
}
