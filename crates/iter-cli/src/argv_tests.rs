//! The command lines the core builds for `iter` to run again (a detached worker, the ingest, the
//! tmux hooks) must parse as the subcommand they name: rename a subcommand and these fail, not a
//! process that exits 2 unseen. They live here because only `cli` may name `Args`.

use super::Run;
use super::args::{Args, Command, HookEvent, InternalCommand, TaskCommand, WikiCommand};
use clap::Parser;
use iter_core::agent::ingest_job::{HarnessChoice, ingest_args};
use iter_core::agent::solve::worker_args;
use iter_core::app::App;
use iter_core::fixtures::{last_subject, wiki_repo as repo};
use iter_core::models::Task;
use iter_core::tmux::{HOOKS, hook_args};
use iter_core::voice::closing_ingest::ingest_transcript_args;

fn parse(argv: &[&str]) -> std::result::Result<Args, clap::Error> {
    Args::try_parse_from([&["iter", "wiki", "pending"], argv].concat())
}

/// Every hook iter installs must parse as the `internal hook` event of its name, with the
/// number of arguments that event takes: a renamed subcommand fails here, not in a tmux
/// that ignores a failing hook.
#[test]
fn every_installed_hook_parses_as_its_internal_event() {
    for (event, variables) in HOOKS {
        // what tmux fills the variables with; a leading dash is the case that broke
        let filled: String = variables
            .split(' ')
            .enumerate()
            .map(|(i, _)| format!("-v{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut argv = vec!["iter".to_string()];
        argv.extend(hook_args(event, &filled));
        let parsed = Args::try_parse_from(&argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        let Command::Internal {
            action: InternalCommand::Hook { event: parsed },
        } = parsed.command
        else {
            panic!("{argv:?} is not `internal hook`");
        };
        let name = match (&parsed, event) {
            (
                HookEvent::ClientSessionChanged {
                    client,
                    session,
                    previous,
                },
                "client-session-changed",
            ) => {
                assert_eq!((client.as_str(), session.as_str()), ("-v0", "-v1"));
                assert_eq!(previous.as_deref(), Some("-v2"));
                event
            }
            (HookEvent::ClientDetached { client }, "client-detached") => {
                assert_eq!(client, "-v0");
                event
            }
            (HookEvent::SessionClosed { session }, "session-closed") => {
                assert_eq!(session, "-v0");
                event
            }
            (other, event) => panic!("{event} parsed as {other:?}"),
        };
        assert_eq!(name, event);
    }
}

/// The command line the core starts must parse as `iter wiki ingest`, with the same
/// project, task, harness and extra arguments it was built from.
#[test]
fn the_ingest_command_line_parses_as_wiki_ingest() {
    use clap::Parser;
    use iter_core::agent::run::Harness;
    use {Args, Command, WikiCommand};
    let project = iter_core::fixtures::project("-odd project");
    let task = Task {
        id: Some(42),
        ..iter_core::fixtures::task(1, "-Fix it")
    };
    let choices = [
        HarnessChoice::default(),
        HarnessChoice {
            agent: Some(Harness::default()),
            model: Some("-model-x".into()),
            extra: vec!["--flag".into(), "-v".into()],
        },
    ];
    for opts in &choices {
        for task in [Some(&task), None] {
            let mut argv = vec!["iter".to_string()];
            argv.extend(ingest_args(&project, task, opts));
            let parsed = Args::try_parse_from(&argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
            let Command::Wiki {
                action:
                    WikiCommand::Ingest {
                        project: p,
                        task: t,
                        harness,
                        dry_run,
                        detach,
                        transcript,
                    },
            } = parsed.command
            else {
                panic!("{argv:?} is not `wiki ingest`");
            };
            assert_eq!((dry_run, detach), (false, false));
            assert!(transcript.is_none(), "{argv:?}");
            assert_eq!(t, task.map(|t| t.id.unwrap().to_string()));
            assert_eq!(p, task.is_none().then(|| "-odd project".to_string()));
            assert_eq!(harness.model, opts.model);
            assert_eq!(harness.extra, opts.extra);
            assert_eq!(harness.agent.is_some(), opts.agent.is_some());
        }
    }
}

/// V7 of task 344: the ingest `iter listen` starts for a closed conversation parses as
/// `iter wiki ingest --project P --transcript <file>`, with the path whole (a space, a leading
/// dash) and the project as given.
#[test]
fn the_transcript_ingest_command_line_parses_as_wiki_ingest() {
    use std::path::{Path, PathBuf};
    let project = iter_core::fixtures::project("-odd project");
    for file in ["/c/iter/transcripts/2026-11-29/1405.md", "/my talk/-x.md"] {
        let mut argv = vec!["iter".to_string()];
        argv.extend(ingest_transcript_args(
            &project,
            Path::new(file),
            &HarnessChoice::default(),
        ));
        let parsed = Args::try_parse_from(&argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        let Command::Wiki {
            action:
                WikiCommand::Ingest {
                    project: p,
                    task,
                    transcript,
                    ..
                },
        } = parsed.command
        else {
            panic!("{argv:?} is not `wiki ingest`");
        };
        assert_eq!(p.as_deref(), Some("-odd project"));
        assert_eq!(task, None);
        assert_eq!(transcript.map(PathBuf::from), Some(PathBuf::from(file)));
    }
    // a transcript is a project's: it does not go with --task
    assert!(
        Args::try_parse_from([
            "iter",
            "wiki",
            "ingest",
            "--task",
            "3",
            "--transcript",
            "/t.md"
        ])
        .is_err()
    );
}

/// V1, V3, V5 of task 344: with the feature `voice`, `iter listen` takes `--no-agent`,
/// `--quiet`, `--agent-model` (haiku when not given) and the hidden `--wav <file>`.
#[cfg(feature = "voice")]
#[test]
fn listen_parses_its_flags() {
    use clap::CommandFactory;
    let parsed = Args::try_parse_from(["iter", "listen"]).expect("iter listen");
    let Command::Listen {
        no_agent,
        quiet,
        agent_model,
        wav,
    } = parsed.command
    else {
        panic!("not listen");
    };
    assert_eq!(
        (no_agent, quiet, agent_model.as_str()),
        (false, false, "haiku")
    );
    assert_eq!(wav, None);
    let parsed = Args::try_parse_from([
        "iter",
        "listen",
        "--no-agent",
        "--quiet",
        "--agent-model",
        "sonnet",
        "--wav",
        "/tmp/two sentences.wav",
    ])
    .expect("every flag");
    let Command::Listen {
        no_agent,
        quiet,
        agent_model,
        wav,
    } = parsed.command
    else {
        panic!("not listen");
    };
    assert_eq!(
        (no_agent, quiet, agent_model.as_str()),
        (true, true, "sonnet")
    );
    assert_eq!(
        wav.map(std::path::PathBuf::from),
        Some(std::path::PathBuf::from("/tmp/two sentences.wav"))
    );
    let mut command = Args::command();
    let help = command
        .find_subcommand_mut("listen")
        .expect("listen")
        .render_long_help()
        .to_string();
    assert!(!help.contains("--wav"), "--wav is hidden: {help}");
    for flag in ["--no-agent", "--quiet", "--agent-model"] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
}

/// The command line a detached worker is started with must parse as `iter task run-worker`:
/// rename the subcommand and this fails, instead of a worker that exits 2 unseen.
#[test]
fn the_worker_command_line_parses_as_run_worker() {
    use clap::Parser;
    use {Args, Command, TaskCommand};
    for extra in [vec![], vec!["--model".to_string(), "-x".to_string()]] {
        let mut argv = vec!["iter".to_string()];
        argv.extend(worker_args(42, 3, &extra));
        let parsed = Args::try_parse_from(&argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        match parsed.command {
            Command::Task {
                action:
                    Some(TaskCommand::RunWorker {
                        task_id,
                        run,
                        extra: passed,
                    }),
            } => assert_eq!((task_id, run, passed), (42, 3, extra)),
            other => panic!("{argv:?} parsed as {other:?}"),
        }
    }
}

/// `iter wiki pending --accept -m <msg>` commits the pages with that message.
#[test]
fn accepting_with_a_message_uses_it() {
    let (db, _, notes) = repo("accept-message");
    std::fs::write(
        notes.join("wiki/ideas/a.md"),
        "---\ndescription: a\n---\nnew\n",
    )
    .unwrap();
    let message = "update: app/fix-it - 1a2b3c4";
    let args =
        parse(&["-p", "app", "--accept", "-m", message]).unwrap_or_else(|e| panic!("refused: {e}"));
    let Command::Wiki { action } = args.command else {
        panic!("not a wiki command")
    };
    action.run(&App::with_db(db)).unwrap();
    assert_eq!(last_subject(&notes), message);
}

/// A message means nothing without `--accept`.
#[test]
fn a_message_without_accept_is_refused() {
    assert!(parse(&["--accept", "--message", "x"]).is_ok());
    for argv in [&["-m", "x"][..], &["--revert", "-m", "x"]] {
        assert!(parse(argv).is_err(), "{argv:?}");
    }
}

/// R1 of task 367: `iter task list -F <template>` takes the line format a picker script wants,
/// with `--project`/`--status` as before; `-F` and `-f` say two different things about the
/// output, so together they are refused.
#[test]
fn task_list_takes_a_template() {
    for flag in ["-F", "--template"] {
        let argv = [
            "iter", "task", "list", "--status", "queue", flag, "local:#S",
        ];
        let parsed = Args::try_parse_from(argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        let Command::Task {
            action:
                Some(TaskCommand::List {
                    project,
                    status,
                    template,
                    ..
                }),
        } = parsed.command
        else {
            panic!("{argv:?} is not `task list`");
        };
        assert_eq!(project, None);
        assert_eq!(status.as_deref(), Some("queue"));
        assert_eq!(template.as_deref(), Some("local:#S"));
    }
    let parsed = Args::try_parse_from(["iter", "task", "list"]).expect("no template");
    let Command::Task {
        action: Some(TaskCommand::List { template, .. }),
    } = parsed.command
    else {
        panic!("not `task list`");
    };
    assert_eq!(template, None);
    for argv in [
        &["iter", "task", "list", "-F", "#S", "-f", "json"][..],
        &[
            "iter",
            "task",
            "list",
            "--format",
            "text",
            "--template",
            "#S",
        ],
    ] {
        assert!(Args::try_parse_from(argv).is_err(), "{argv:?}");
    }
}

/// R2/R3 of task 367: `iter session new -d <task>` (and `--detached`) parses, with the task and
/// the other flags as given; without it `detached` is false.
#[test]
fn session_new_takes_detached() {
    use super::args::SessionCommand;
    let new = |argv: &[&str]| {
        let parsed = Args::try_parse_from(argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        let Command::Session {
            action:
                SessionCommand::New {
                    task,
                    no_branch,
                    detached,
                    ..
                },
        } = parsed.command
        else {
            panic!("{argv:?} is not `session new`");
        };
        (task, no_branch, detached)
    };
    assert_eq!(
        new(&["iter", "session", "new", "-d", "web/x"]),
        ("web/x".to_string(), false, true)
    );
    assert_eq!(
        new(&[
            "iter",
            "session",
            "new",
            "web/x #3",
            "--detached",
            "--no-branch"
        ]),
        ("web/x #3".to_string(), true, true)
    );
    assert_eq!(
        new(&["iter", "session", "new", "web/x"]),
        ("web/x".to_string(), false, false)
    );
}

/// R1 of task 350: `iter session say <task> -m "-- In the morning"` takes the text as the
/// message, whatever spelling of the flag; a script answering a session may start with a dash.
/// `-m` with no value at all is still refused (R3).
#[test]
fn session_say_takes_a_message_that_starts_with_a_dash() {
    use super::args::SessionCommand;
    let say = |argv: &[&str]| {
        let argv = [&["iter", "session", "say", "app/t"][..], argv].concat();
        let parsed = Args::try_parse_from(&argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        let Command::Session {
            action: SessionCommand::Say { task, message },
        } = parsed.command
        else {
            panic!("{argv:?} is not `session say`");
        };
        (task.name().map(str::to_string), message)
    };
    for (argv, message) in [
        (&["-m", "-- In the morning"][..], "-- In the morning"),
        (&["-m", "-x"], "-x"),
        (&["-m", "--flag-like"], "--flag-like"),
        (&["--message", "-- x"], "-- x"),
        (&["--message=-- x"], "-- x"),
        (&["-m", "plain words"], "plain words"),
    ] {
        assert_eq!(
            say(argv),
            (Some("app/t".to_string()), Some(message.to_string())),
            "{argv:?}"
        );
    }
    assert!(Args::try_parse_from(["iter", "session", "say", "app/t", "-m"]).is_err());
}

/// R2 of task 350: every free-text `-m/--message` of iter takes a value that starts with a
/// dash, so a new `-m` cannot forget it; the failure names each command that does not.
#[test]
fn every_message_takes_a_leading_dash() {
    use clap::CommandFactory;
    fn walk(cmd: &clap::Command, path: &str, found: &mut usize, refused: &mut Vec<String>) {
        for arg in cmd.get_arguments() {
            if arg.get_short() == Some('m') || arg.get_long() == Some("message") {
                *found += 1;
                if !arg.is_allow_hyphen_values_set() {
                    refused.push(format!("{path} -m"));
                }
            }
        }
        for sub in cmd.get_subcommands() {
            walk(sub, &format!("{path} {}", sub.get_name()), found, refused);
        }
    }
    let mut cmd = Args::command();
    cmd.build();
    let (mut found, mut refused) = (0, Vec::new());
    walk(&cmd, "iter", &mut found, &mut refused);
    assert!(found >= 7, "only {found} -m found: the walk misses some");
    assert!(
        refused.is_empty(),
        "-m refuses a leading dash in: {refused:?}"
    );
    // a sample outside `session say`
    let parsed = Args::try_parse_from(["iter", "project", "ask", "-m", "-x"]);
    assert!(parsed.is_ok(), "project ask -m -x: {:?}", parsed.err());
}

/// `iter internal agent [<task>] <state>`: the task and state it parsed to.
fn agent(argv: &[&str]) -> (Option<i64>, super::args::AgentState) {
    let args = Args::try_parse_from(argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
    let Command::Internal {
        action: InternalCommand::Agent { task, state },
    } = args.command
    else {
        panic!("{argv:?} is not `internal agent`");
    };
    (task, state)
}

/// R1 of task 343: the Claude Code hooks `session new` installs name no task (two sessions on
/// one folder share the file, so a task id in it would be the last session's), and each parses
/// as `internal agent <state>` with no task, `awaiting` for Stop and Notification, `working` for
/// UserPromptSubmit, PreToolUse, PostToolUse and PostToolUseFailure (task 342). Fails today: the hooks carry the task id and the task is a
/// required positional (and the hooks are installed from the cli, not `iter_core`).
#[test]
fn every_installed_claude_hook_parses_as_internal_agent_with_no_task() {
    use super::args::AgentState;
    let cwd = iter_core::fixtures::scratch("argv343-hooks");
    std::fs::create_dir_all(&cwd).expect("a scratch folder");
    assert_eq!(iter_core::workspace::claude_hooks::install(&cwd), None);
    let text = std::fs::read_to_string(cwd.join(".claude").join("settings.local.json"))
        .expect("the settings file");
    let settings: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    for (event, state) in [
        ("Stop", AgentState::Awaiting),
        ("Notification", AgentState::Awaiting),
        ("UserPromptSubmit", AgentState::Working),
        ("PreToolUse", AgentState::Working),
        // task 342 R1: an approved tool's end clears the marker a permission prompt set
        ("PostToolUse", AgentState::Working),
        ("PostToolUseFailure", AgentState::Working),
    ] {
        let commands: Vec<&str> = settings["hooks"][event]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|g| g["hooks"].as_array().into_iter().flatten())
            .filter_map(|h| h["command"].as_str())
            .collect();
        assert_eq!(commands.len(), 1, "{event}: {text}");
        // what comes after the binary (its path may be quoted): `internal agent ...`
        let (_, tail) = commands[0]
            .split_once(" internal agent ")
            .unwrap_or_else(|| panic!("{event} runs no `internal agent`: {}", commands[0]));
        let mut argv = vec!["iter", "internal", "agent"];
        argv.extend(tail.split_whitespace());
        assert_eq!(agent(&argv), (None, state), "{event}: {}", commands[0]);
    }
}

/// R1 of task 343: a claude started before the update still runs the old hook, with the task's
/// id: it keeps parsing, as that task; the new one has none. Fails today: the task is a
/// required `i64`, so `agent working` does not parse (and `task` is not an `Option`).
#[test]
fn the_old_claude_hook_with_a_task_id_still_parses() {
    use super::args::AgentState;
    assert_eq!(
        agent(&["iter", "internal", "agent", "7", "awaiting"]),
        (Some(7), AgentState::Awaiting)
    );
    assert_eq!(
        agent(&["iter", "internal", "agent", "7", "working"]),
        (Some(7), AgentState::Working)
    );
    assert_eq!(
        agent(&["iter", "internal", "agent", "working"]),
        (None, AgentState::Working)
    );
}

/// R5 of task 240: `iter task done` takes `--keep` alone or with `--save` or `--pick`, and
/// `--pick` one or more commits; `--save` and `--pick` together are refused, as is a bare
/// `--pick`.
#[test]
fn task_done_takes_keep_and_pick() {
    let done = |argv: &[&str]| {
        let parsed = Args::try_parse_from(argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        let Command::Task {
            action:
                Some(TaskCommand::Done {
                    task,
                    save,
                    keep,
                    pick,
                }),
        } = parsed.command
        else {
            panic!("{argv:?} is not `task done`");
        };
        (task.name().map(str::to_string), save, keep, pick)
    };
    let none: Vec<String> = Vec::new();
    let t = Some("p/t".to_string());
    assert_eq!(
        done(&["iter", "task", "done", "p/t"]),
        (t.clone(), false, false, none.clone())
    );
    assert_eq!(
        done(&["iter", "task", "done", "p/t", "--keep"]),
        (t.clone(), false, true, none.clone())
    );
    assert_eq!(
        done(&["iter", "task", "done", "p/t", "--keep", "--save"]),
        (t.clone(), true, true, none.clone())
    );
    assert_eq!(
        done(&["iter", "task", "done", "p/t", "--keep", "--pick", "abc"]),
        (t.clone(), false, true, vec!["abc".to_string()])
    );
    assert_eq!(
        done(&["iter", "task", "done", "p/t", "--pick", "abc", "def"]),
        (t, false, false, vec!["abc".to_string(), "def".to_string()])
    );
    assert_eq!(
        done(&["iter", "task", "done", "--keep"]),
        (None, false, true, none)
    );
    for argv in [
        &["iter", "task", "done", "p/t", "--save", "--pick", "abc"][..],
        &["iter", "task", "done", "p/t", "--pick", "abc", "--save"],
        &["iter", "task", "done", "p/t", "--pick"],
    ] {
        assert!(Args::try_parse_from(argv).is_err(), "{argv:?}");
    }
}
