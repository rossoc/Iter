//! Running the agent, and starting an ingest as a detached process.

use super::*;

/// Runs the harness on `prompt` in the notes folder; the log goes to `.iter/` (git-ignored). Returns the log path.
pub fn run_agent(
    target: &Target,
    opts: &HarnessChoice,
    prompt: &str,
    what: &str,
) -> Result<(PathBuf, bool)> {
    let dot = target.notes_dir.join(".iter");
    std::fs::create_dir_all(&dot)?;
    std::fs::write(dot.join(".gitignore"), "*\n")?;
    let log_path = dot.join(format!("{what}-{}.log", now().replace(':', "")));
    let log = crate::files::create_private(&log_path)?;
    let _lock = lock(target)?;
    let harness = opts.agent.unwrap_or_default();
    let (program, args) = harness.command(&Invocation {
        model: opts.model.as_deref().unwrap_or(""),
        allowed: &crate::config::config().agent.allowed_tools,
        extra: &opts.extra,
        ..Invocation::default()
    });
    let env = [(
        crate::locate::ENV_PROJECT,
        crate::models::Table::id(&target.project).to_string(),
    )];
    let ok = exec::run_logged(program, &args, &target.notes_dir, &env, prompt, log)?.success();
    Ok((log_path, ok))
}

/// Starts `iter wiki ingest` for `project` (and `task`) as a process that outlives this one.
pub fn spawn_ingest(project: &Project, task: Option<&Task>, opts: &HarnessChoice) -> Result<()> {
    let mut command = ingest_command(crate::process::host()?, project, task, opts);
    exec::spawn_detached(&mut command)?;
    Ok(())
}

/// The command [`spawn_ingest`] runs, before it is started (so a test can read its arguments).
fn ingest_command(
    exe: PathBuf,
    project: &Project,
    task: Option<&Task>,
    opts: &HarnessChoice,
) -> std::process::Command {
    let mut command = std::process::Command::new(exe);
    command.args(ingest_args(project, task, opts));
    command
}

/// The arguments of `iter wiki ingest` for `project` (or `task`, by id) and `opts`: what
/// [`ingest_command`] puts after the program. Each is `--flag=value`, so a name starting with
/// `-` is a value, not a flag.
pub fn ingest_args(project: &Project, task: Option<&Task>, opts: &HarnessChoice) -> Vec<String> {
    let target = match task {
        Some(task) => format!("--task={}", task.id()),
        None => format!("--project={}", project.name),
    };
    let mut args = vec!["wiki".to_string(), "ingest".to_string(), target];
    args.extend(opts.agent.map(|agent| format!("--agent={}", agent.key())));
    args.extend(opts.model.as_ref().map(|model| format!("--model={model}")));
    if !opts.extra.is_empty() {
        args.push("--".to_string());
        args.extend(opts.extra.iter().cloned());
    }
    args
}

/// The arguments of `iter wiki ingest` for a voice transcript of `project`: like
/// [`ingest_args`], with `--transcript=<file>` in place of a task.
pub fn ingest_transcript_args(
    project: &Project,
    transcript: &std::path::Path,
    opts: &HarnessChoice,
) -> Vec<String> {
    let mut args = ingest_args(project, None, opts);
    args.insert(3, format!("--transcript={}", transcript.display()));
    args
}

/// Starts an ingest of `transcript` (a conversation of `iter listen`) into the wiki of `project`,
/// as a process that outlives this one. Refused, like [`ingest_in_background`], when the notes
/// are not in git or an ingest is already writing that wiki.
pub fn ingest_transcript_in_background(
    db: &Db,
    project: &Project,
    transcript: &std::path::Path,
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
    transcript: &std::path::Path,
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
pub fn spawn_handed(
    command: &mut std::process::Command,
    transcripts: &std::path::Path,
) -> Result<u32> {
    let pid = exec::spawn_detached(command)?;
    if let Err(e) = crate::voice::listen_state::hand_ingest(transcripts, pid) {
        eprintln!("warning: could not mark the ingest as running: {e}");
    }
    Ok(pid)
}

/// Starts an ingest of the project (and `task`'s sketches) in the background.
pub fn ingest_in_background(db: &Db, project: &Project, task: Option<&Task>) -> Result<()> {
    let target = Target::new(db, project.clone())?;
    target.require_git()?;
    if busy(&target) {
        return Err(AgentError::IngestRunning.into());
    }
    let none = HarnessChoice::default();
    spawn_ingest(project, task, &none)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(project: &Project, task: Option<&Task>) -> Vec<String> {
        ingest_command(
            PathBuf::from("iter"),
            project,
            task,
            &HarnessChoice::default(),
        )
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
    }

    /// The task is passed by its id, not its title: titles repeat, and a title starting with
    /// `-` or holding a space is one more thing to get wrong.
    #[test]
    fn the_task_is_handed_to_the_ingest_by_id() {
        let project = crate::fixtures::project("app");
        let task = Task {
            id: Some(42),
            ..crate::fixtures::task(1, "Fix it")
        };
        assert_eq!(args(&project, Some(&task)), ["wiki", "ingest", "--task=42"]);
        assert_eq!(args(&project, None), ["wiki", "ingest", "--project=app"]);
    }

    /// `ingest_command` is these arguments after the program: one list, not two.
    #[test]
    fn the_command_carries_exactly_those_arguments() {
        let project = crate::fixtures::project("app");
        let task = Task {
            id: Some(7),
            ..crate::fixtures::task(1, "x")
        };
        let opts = HarnessChoice {
            agent: None,
            model: Some("m".into()),
            extra: vec!["--".into()],
        };
        assert_eq!(
            args_with(&project, Some(&task), &opts),
            ingest_args(&project, Some(&task), &opts)
        );
    }

    /// V7 of task 344: a closed conversation is ingested into a project's wiki by its file,
    /// `--flag=value` like the rest, so a path with a space or a leading `-` stays one value.
    #[test]
    fn a_transcript_is_handed_to_the_ingest_of_a_project_by_its_path() {
        let project = crate::fixtures::project("app");
        let path = std::path::Path::new("/c/iter/my talk/2026-11-29/1405.md");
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

    fn args_with(project: &Project, task: Option<&Task>, opts: &HarnessChoice) -> Vec<String> {
        ingest_command(PathBuf::from("iter"), project, task, opts)
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }
}
