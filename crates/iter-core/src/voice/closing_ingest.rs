//! The closing ingest of a conversation: `iter wiki ingest --transcript` started as a process that
//! outlives listen, its pid handed to the ingest marker at spawn (task 373). It sits in `voice`,
//! not `agent::ingest_job`, because it writes the voice marker: `agent` names no `voice`.

use crate::agent::exec;
use crate::agent::ingest_job::{HarnessChoice, Target, busy, ingest_args};
use crate::db::Db;
use crate::error::{AgentError, Result};
use crate::models::Project;
use std::path::Path;

/// The arguments of `iter wiki ingest` for a voice transcript of `project`: like
/// [`ingest_args`], with `--transcript=<file>` in place of a task.
pub fn ingest_transcript_args(
    project: &Project,
    transcript: &Path,
    opts: &HarnessChoice,
) -> Vec<String> {
    let mut args = ingest_args(project, None, opts);
    args.insert(3, format!("--transcript={}", transcript.display()));
    args
}

/// Starts an ingest of `transcript` (a conversation of `iter listen`) into the wiki of `project`,
/// as a process that outlives this one. Refused, like `ingest_in_background`, when the notes
/// are not in git or an ingest is already writing that wiki.
pub fn ingest_transcript_in_background(
    db: &Db,
    project: &Project,
    transcript: &Path,
) -> Result<()> {
    let target = Target::new(db, project.clone())?;
    target.require_git()?;
    if busy(&target) {
        return Err(AgentError::IngestRunning.into());
    }
    spawn_transcript_ingest(project, transcript, &HarnessChoice::default())
}

/// Starts `iter wiki ingest --transcript` for `project` as a process that outlives this one.
pub fn spawn_transcript_ingest(
    project: &Project,
    transcript: &Path,
    opts: &HarnessChoice,
) -> Result<()> {
    let mut command = std::process::Command::new(crate::process::host()?);
    command.args(ingest_transcript_args(project, transcript, opts));
    spawn_handed(&mut command, &crate::config::config().transcripts_dir()?)?;
    Ok(())
}

/// Starts `command` (a closing ingest) as a process that outlives this one and writes its pid in
/// the ingest marker of `transcripts` before it returns (task 373): the chat says Ingesting from
/// the spawn on, not only once the child has started up. A marker that cannot be written is a
/// warning: the ingest runs all the same, and its own hold writes the line.
pub fn spawn_handed(command: &mut std::process::Command, transcripts: &Path) -> Result<u32> {
    let pid = exec::spawn_detached(command)?;
    if let Err(e) = super::listen_state::hand_ingest(transcripts, pid) {
        eprintln!("warning: could not mark the ingest as running: {e}");
    }
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// V7 of task 344: a closed conversation is ingested into a project's wiki by its file,
    /// `--flag=value` like the rest, so a path with a space or a leading `-` stays one value.
    #[test]
    fn a_transcript_is_handed_to_the_ingest_of_a_project_by_its_path() {
        let project = crate::fixtures::project("app");
        let path = Path::new("/c/iter/my talk/2026-11-29/1405.md");
        assert_eq!(
            ingest_transcript_args(&project, path, &HarnessChoice::default()),
            [
                "wiki",
                "ingest",
                "--project=app",
                "--transcript=/c/iter/my talk/2026-11-29/1405.md"
            ]
        );
        let opts = HarnessChoice {
            agent: None,
            model: Some("haiku".into()),
            extra: vec![],
        };
        let with = ingest_transcript_args(&project, path, &opts);
        assert!(with.contains(&"--model=haiku".to_string()), "{with:?}");
    }
}
