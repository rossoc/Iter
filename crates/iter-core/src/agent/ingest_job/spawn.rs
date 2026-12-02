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
    let (program, args) = agent_command(target, opts);
    let env = [(
        crate::locate::ENV_PROJECT,
        crate::models::Table::id(&target.project).to_string(),
    )];
    let ok = exec::run_logged(program, &args, &target.notes_dir, &env, prompt, log)?.success();
    Ok((log_path, ok))
}

/// The harness command [`run_agent`] runs for `target`: its model and extra arguments from
/// `opts`, and what the wiki's agent may and may not run from `target.permissions`.
fn agent_command(target: &Target, opts: &HarnessChoice) -> (&'static str, Vec<String>) {
    opts.agent.unwrap_or_default().command(&Invocation {
        model: opts.model.as_deref().unwrap_or(""),
        allowed: &target.permissions.allowed,
        disallowed: &target.permissions.disallowed,
        extra: &opts.extra,
        ..Invocation::default()
    })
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

    /// R4 of task 245: the wiki's agent may run the project's commands, and is denied what the
    /// `ingest` instruction denies.
    #[test]
    fn the_ingest_may_run_the_project_commands_and_not_what_its_instruction_denies() {
        crate::config::load_defaults();
        let (db, mut project, notes) = crate::fixtures::wiki_repo("ingest-permissions");
        project.agent_commands = vec!["cargo test".into()];
        db.update(project.id(), &project).unwrap();
        std::fs::create_dir_all(notes.join("instructions")).unwrap();
        std::fs::write(
            notes.join("instructions").join("ingest.md"),
            "---\ndescription: Ingests\npermission:\n  webfetch: deny\n---\n\nIngest it.\n",
        )
        .unwrap();
        let target = Target::new(&db, project).unwrap();

        let (program, args) = agent_command(&target, &HarnessChoice::default());
        assert_eq!(program, "claude");
        let at = args
            .iter()
            .position(|a| a == "--allowedTools")
            .expect("allowed");
        let config = &crate::config::config().agent.allowed_tools;
        assert_eq!(
            args[at + 1..at + 1 + config.len()],
            config[..],
            "the config's list first: {args:?}"
        );
        assert_eq!(
            args[at + 1 + config.len()],
            "Bash(cargo test *)",
            "{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|w| w == ["--disallowedTools", "WebFetch"]),
            "{args:?}"
        );
    }

    fn args_with(project: &Project, task: Option<&Task>, opts: &HarnessChoice) -> Vec<String> {
        ingest_command(PathBuf::from("iter"), project, task, opts)
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }
}
