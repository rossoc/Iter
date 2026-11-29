//! V3, V4 and V5 of task 344: the brain is one `claude -p` session per conversation (the first
//! turn gives its id in the JSON, the next ones `--resume` it), allowed only the commands of
//! [`ALLOWED`]; the mouth is `say`, with the microphone told to ignore what it hears meanwhile.
//! No test runs the real `claude` or `say`: a shell script in a temp folder stands in.

use crate::brain::{
    ALLOWED, Brain, Claude, DENIED, args, first_message, inspect_line, parse_reply,
};
use crate::mouth::{Mouth, Say};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-voice-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The value after `flag` in `argv`.
fn after<'a>(argv: &'a [String], flag: &str) -> Option<&'a str> {
    argv.iter()
        .position(|a| a == flag)
        .and_then(|i| argv.get(i + 1))
        .map(String::as_str)
}

// ---- V3: the arguments, the reply, the instruction, the inspect line ----

/// First turn: print mode, JSON out (it carries the session id), the model, the allow list; no
/// `--resume`. The prompt is not an argument (it goes on standard input).
#[test]
fn the_first_turn_starts_a_session_with_json_out() {
    let argv = args("haiku", None);
    assert!(argv.iter().any(|a| a == "-p"), "{argv:?}");
    assert_eq!(after(&argv, "--output-format"), Some("json"), "{argv:?}");
    assert_eq!(after(&argv, "--model"), Some("haiku"), "{argv:?}");
    assert!(!argv.iter().any(|a| a == "--resume"), "{argv:?}");
    assert!(argv.iter().any(|a| a == "--allowedTools"), "{argv:?}");
    for tool in ALLOWED {
        assert!(
            argv.iter().any(|a| a == tool),
            "{tool} not passed: {argv:?}"
        );
    }
}

/// Later turns resume the session by its id, with the same model and allow list.
#[test]
fn a_later_turn_resumes_the_session() {
    let argv = args("sonnet", Some("abc-123"));
    assert_eq!(after(&argv, "--resume"), Some("abc-123"), "{argv:?}");
    assert_eq!(after(&argv, "--model"), Some("sonnet"), "{argv:?}");
    assert_eq!(after(&argv, "--output-format"), Some("json"), "{argv:?}");
    assert!(argv.iter().any(|a| a == "-p"), "{argv:?}");
    for tool in ALLOWED {
        assert!(argv.iter().any(|a| a == tool), "{tool}: {argv:?}");
    }
}

/// Nothing turns the permissions off: the allow list is the safety.
#[test]
fn no_argument_skips_the_permissions() {
    for argv in [args("haiku", None), args("haiku", Some("x"))] {
        let joined = argv.join(" ");
        assert!(!joined.contains("dangerously"), "{joined}");
        assert!(!joined.contains("bypassPermissions"), "{joined}");
    }
}

/// The reply and the session id are read from `claude -p --output-format json`.
#[test]
fn the_reply_and_the_session_id_come_from_the_json() {
    let json = r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":2100,"result":"You have three tasks.","session_id":"abc-123","total_cost_usd":0.001}"#;
    let (reply, id) = parse_reply(json).expect("a reply");
    assert_eq!(reply, "You have three tasks.");
    assert_eq!(id, "abc-123");
}

/// An error result, text that is not JSON, or JSON without an id is an error, not a reply.
#[test]
fn a_failed_or_unreadable_answer_is_an_error() {
    let error = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"boom","session_id":"abc"}"#;
    assert!(parse_reply(error).is_err());
    assert!(parse_reply("Error: not logged in").is_err());
    assert!(parse_reply(r#"{"type":"result","is_error":false,"result":"hi"}"#).is_err());
}

/// The first message of a conversation is the `voice` instruction, then what the user said.
#[test]
fn the_first_message_carries_the_instruction_before_the_words() {
    let text = first_message("INSTRUCTION TEXT", "list my tasks");
    let i = text.find("INSTRUCTION TEXT").expect("the instruction");
    let w = text.find("list my tasks").expect("the words");
    assert!(i < w, "{text}");
}

/// The line `iter listen` prints once per conversation, to open the same session by hand.
#[test]
fn the_inspect_line_opens_the_session_in_the_transcripts_folder() {
    assert_eq!(
        inspect_line(Path::new("/c/iter/transcripts"), "abc-123"),
        "cd /c/iter/transcripts && claude --resume abc-123"
    );
    // a folder with a space is one shell word
    let line = inspect_line(Path::new("/My Notes/t"), "x");
    assert!(
        line.starts_with("cd '/My Notes/t' && ") || line.starts_with(r"cd /My\ Notes/t && "),
        "{line}"
    );
}

// ---- V4: the allow list ----

/// Claude's `Bash(<pattern>)`: `*` matches anything, the rest literally, the whole command.
fn bash_allows(pattern: &str, command: &str) -> bool {
    let Some(glob) = pattern
        .strip_prefix("Bash(")
        .and_then(|p| p.strip_suffix(')'))
    else {
        return false;
    };
    let parts: Vec<&str> = glob.split('*').collect();
    let mut rest = command;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            match rest.strip_prefix(part) {
                Some(r) => rest = r,
                None => return false,
            }
        } else if i == parts.len() - 1 {
            return part.is_empty() || rest.ends_with(part);
        } else {
            match rest.find(part) {
                Some(at) => rest = &rest[at + part.len()..],
                None => return false,
            }
        }
    }
    rest.is_empty()
}

fn allowed(command: &str) -> bool {
    ALLOWED.iter().any(|p| bash_allows(p, command))
}

#[test]
fn the_glob_of_the_test_reads_claudes_syntax() {
    assert!(bash_allows(
        "Bash(iter task list *)",
        "iter task list --format json"
    ));
    assert!(bash_allows("Bash(iter task list*)", "iter task list"));
    assert!(!bash_allows("Bash(iter task list *)", "iter task done 3"));
    assert!(bash_allows("Bash(iter task *)", "iter task done 3"));
    assert!(bash_allows(
        "Bash(iter task solve * plan*)",
        "iter task solve a/b --instruction plan --yes"
    ));
}

/// No entry mentions done or delete, and none is a wildcard over a whole command group.
#[test]
fn the_allow_list_names_no_done_and_no_delete() {
    assert!(!ALLOWED.is_empty());
    for tool in ALLOWED {
        let lower = tool.to_lowercase();
        assert!(!lower.contains("done"), "{tool}");
        assert!(!lower.contains("delete"), "{tool}");
        for broad in [
            "Bash(*)",
            "Bash(iter *)",
            "Bash(iter task *)",
            "Bash(iter session *)",
        ] {
            assert_ne!(*tool, broad, "{tool} lets everything in its group through");
        }
    }
}

/// What the agent is for passes: list, read a task and its plan, create a task, start a
/// session, hand a task to the planner, read notes.
#[test]
fn the_allow_list_lets_the_agent_do_its_job() {
    for command in [
        "iter task list",
        "iter task list --format json",
        "iter task list --status awaiting --format json",
        "iter task info app/fix-it",
        "iter task plan 344 --show",
        "iter task new app --name Fix the login",
        "iter session new app/fix-the-login",
        "iter task solve app/fix-the-login --instruction plan --yes",
        "iter note read 2026-11-29",
        "iter note sketch read plan --task 344",
    ] {
        assert!(allowed(command), "refused: {command}");
    }
}

/// What it must never do is refused: close or delete anything, stop a session, push, run a
/// worker, any shell command that is not iter's.
#[test]
fn the_allow_list_refuses_what_destroys_or_closes() {
    for command in [
        "iter task done 3",
        "iter task delete 3",
        "iter task edit 3",
        "iter project delete app",
        "iter organization delete acme",
        "iter tag delete bug",
        "iter session stop app/fix-it",
        "iter task push app",
        "iter task run-worker 3 1",
        "git push",
        "rm -rf /",
    ] {
        assert!(!allowed(command), "allowed: {command}");
    }
}

// ---- V4, round 3 finding 3: the permissions do not depend on the user's machine ----

fn denied(command: &str) -> bool {
    DENIED.iter().any(|p| bash_allows(p, command))
}

/// What Claude Code lets through: an allow rule matches and no deny rule does (deny wins).
fn permitted(command: &str) -> bool {
    allowed(command) && !denied(command)
}

/// `dontAsk`: what no rule allows is refused, never asked (in `-p` there is no one to answer),
/// and it overrides a `defaultMode: plan` in the user's settings. On every turn.
#[test]
fn the_agent_runs_in_dont_ask_mode() {
    for argv in [args("haiku", None), args("haiku", Some("abc-123"))] {
        assert_eq!(
            after(&argv, "--permission-mode"),
            Some("dontAsk"),
            "{argv:?}"
        );
    }
}

/// The only built-in tools that exist for the agent are the shell and the readers: no Edit,
/// Write, web or subagent tool, whatever a rule says.
#[test]
fn the_agent_has_only_the_shell_and_the_readers() {
    for argv in [args("haiku", None), args("haiku", Some("abc-123"))] {
        let value = after(&argv, "--tools").unwrap_or_else(|| panic!("no --tools: {argv:?}"));
        let mut tools: Vec<&str> = value.split([',', ' ']).filter(|t| !t.is_empty()).collect();
        tools.sort();
        assert_eq!(tools, ["Bash", "Glob", "Grep", "Read"], "{argv:?}");
    }
}

/// No user, project or local settings: no hook rewrites or approves a command, no foreign allow
/// rule applies. `--setting-sources ""`, or `--restricted` if the empty value is not accepted
/// (the sketch `develop` says which).
#[test]
fn the_users_settings_and_hooks_do_not_apply() {
    for argv in [args("haiku", None), args("haiku", Some("abc-123"))] {
        let isolated = after(&argv, "--setting-sources") == Some("")
            || argv.iter().any(|a| a == "--restricted");
        assert!(isolated, "the user's settings still apply: {argv:?}");
        assert!(
            !argv.iter().any(|a| a == "--bare"),
            "--bare drops the OAuth login: {argv:?}"
        );
    }
}

/// The deny list is passed whole, right after `--disallowedTools`, on every turn.
#[test]
fn the_deny_list_is_passed_on_every_turn() {
    assert!(!DENIED.is_empty());
    for argv in [args("haiku", None), args("haiku", Some("abc-123"))] {
        let i = argv
            .iter()
            .position(|a| a == "--disallowedTools")
            .unwrap_or_else(|| panic!("no --disallowedTools: {argv:?}"));
        let given: Vec<&str> = argv[i + 1..]
            .iter()
            .take(DENIED.len())
            .map(String::as_str)
            .collect();
        assert_eq!(given, DENIED, "{argv:?}");
    }
}

/// Every iter subcommand that closes, deletes, stops, edits or pushes (as `iter --help` lists
/// them, the `org` alias too) is denied outright, so nothing Claude Code allows by itself or a
/// wider allow rule can let it through.
#[test]
fn the_deny_list_covers_what_closes_deletes_stops_edits_or_pushes() {
    for command in [
        "iter task done 3",
        "iter task delete 3",
        "iter task edit 3",
        "iter task push app",
        "iter task run-worker 3 1",
        "iter project delete app",
        "iter project edit app",
        "iter organization delete acme",
        "iter organization edit acme",
        "iter organization push acme",
        "iter org delete acme",
        "iter tag delete bug",
        "iter tag edit bug",
        "iter board delete week",
        "iter board edit week",
        "iter session stop app/fix-it",
        "iter wiki mv a b",
        "iter internal kill-server",
        "iter comment --message hi app/fix-it",
    ] {
        assert!(denied(command), "not denied: {command}");
        assert!(!permitted(command), "permitted: {command}");
    }
}

/// `--replace` overwrites a note: denied wherever it stands, so `iter note task new` stays
/// allowed for a new note only.
#[test]
fn replace_is_denied_anywhere() {
    for command in [
        "iter note task new findings --task 344 --replace -m x",
        "iter note task new findings --replace --task 344 -m x",
        "iter note sketch new plan --task 344 --replace",
    ] {
        assert!(denied(command), "not denied: {command}");
        assert!(!permitted(command), "permitted: {command}");
    }
    assert!(permitted(
        "iter note task new findings --task 344 -m \"call the plumber\""
    ));
}

/// Deny wins over allow: no deny rule may take away what the agent is for.
#[test]
fn the_deny_list_leaves_the_agents_job_alone() {
    for command in [
        "iter task list --format json",
        "iter task info app/fix-it",
        "iter task plan 344 --show",
        "iter project list",
        "iter task new app --name Fix the login",
        "iter session new app/fix-the-login",
        "iter task solve app/fix-the-login --instruction plan --yes",
        "iter note task new findings --task 344 -m x",
        "iter note sketch read plan --task 344",
        "iter wiki find voice",
    ] {
        assert!(permitted(command), "refused: {command}");
    }
}

/// Without `--name`, `iter task new` opens nvim, which has no terminal under `claude -p`.
#[test]
fn task_new_needs_a_name() {
    assert!(permitted("iter task new app --name Fix the login"));
    assert!(permitted(
        "iter task new app --name \"Fix the login\" --description \"the user's words\""
    ));
    for command in [
        "iter task new app",
        "iter task new app --description the login",
    ] {
        assert!(!permitted(command), "permitted without --name: {command}");
    }
}

/// `task solve` only hands a task to the planner, and only with `--yes` (else it asks, and no
/// one answers): `--instruction plan --yes` and nothing after it.
#[test]
fn task_solve_only_hands_a_task_to_the_planner() {
    assert!(permitted(
        "iter task solve app/fix-it --instruction plan --yes"
    ));
    for command in [
        "iter task solve app/fix-it --instruction plan",
        "iter task solve app/fix-it --instruction plan --yes --worktree",
        "iter task solve app/fix-it --instruction plan --yes -- --dangerously-skip-permissions",
        "iter task solve app/fix-it --instruction planner --yes",
        "iter task solve app/fix-it --instruction develop --yes",
    ] {
        assert!(!permitted(command), "permitted: {command}");
    }
}

// ---- V3 with a stand-in for `claude` ----

/// A shell script that logs its arguments, folder and standard input to `log`, and answers as
/// `claude -p --output-format json` does, with the session `abc-123`.
#[cfg(unix)]
fn fake_claude(dir: &Path, log: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("claude");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             echo \"ARGS: $*\" >> '{log}'\n\
             echo \"CWD: $(pwd -P)\" >> '{log}'\n\
             echo 'STDIN:' >> '{log}'\n\
             cat >> '{log}'\n\
             echo >> '{log}'\n\
             echo '{{\"type\":\"result\",\"is_error\":false,\"result\":\"ok, done\",\"session_id\":\"abc-123\"}}'\n",
            log = log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// The real brain against the stand-in: the first turn carries the instruction and no
/// `--resume`; the second resumes `abc-123` and carries only the words; it runs in the
/// transcripts folder; `forget` starts a new session with the instruction again.
#[cfg(unix)]
#[test]
fn the_claude_brain_starts_then_resumes_one_session_per_conversation() {
    let dir = scratch("brain-fake");
    let transcripts = dir.join("transcripts");
    std::fs::create_dir_all(&transcripts).unwrap();
    let log = dir.join("log.txt");
    let program = fake_claude(&dir, &log);
    let mut brain = Claude::new(
        program,
        transcripts.clone(),
        "haiku".into(),
        "VOICE-INSTRUCTION".into(),
    );
    assert_eq!(brain.session(), None);

    assert_eq!(brain.reply("list my tasks").unwrap(), "ok, done");
    assert_eq!(brain.session().as_deref(), Some("abc-123"));
    brain.reply("start the first one").unwrap();
    brain.forget();
    assert_eq!(brain.session(), None, "forget drops the session");
    brain.reply("a new conversation").unwrap();

    let text = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = text.split("ARGS: ").skip(1).collect();
    assert_eq!(calls.len(), 3, "{text}");
    assert!(
        !calls[0].lines().next().unwrap().contains("--resume"),
        "{}",
        calls[0]
    );
    assert!(calls[0].contains("VOICE-INSTRUCTION") && calls[0].contains("list my tasks"));
    assert!(
        calls[1]
            .lines()
            .next()
            .unwrap()
            .contains("--resume abc-123"),
        "{}",
        calls[1]
    );
    assert!(calls[1].contains("start the first one"));
    assert!(
        !calls[1].contains("VOICE-INSTRUCTION"),
        "the instruction is sent once: {}",
        calls[1]
    );
    assert!(
        !calls[2].lines().next().unwrap().contains("--resume"),
        "{}",
        calls[2]
    );
    assert!(calls[2].contains("VOICE-INSTRUCTION"), "{}", calls[2]);
    let cwd = transcripts.canonicalize().unwrap();
    for call in &calls {
        assert!(call.contains(&format!("CWD: {}", cwd.display())), "{call}");
    }
}

/// A `claude` that fails (exit 1, not logged in) is an error the loop can report, not a panic.
#[cfg(unix)]
#[test]
fn a_failing_claude_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("brain-fail");
    let program = dir.join("claude");
    std::fs::write(
        &program,
        "#!/bin/sh\ncat > /dev/null\necho 'not logged in' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut brain = Claude::new(program, dir.clone(), "haiku".into(), "I".into());
    assert!(brain.reply("hello").is_err());
    assert_eq!(brain.session(), None);
}

// ---- V5: the mouth ----

/// `say` gets the text on standard input (a text starting with `-` is no flag) and no argument;
/// while it speaks the shared flag is up, so the ears drop what the microphone hears; after,
/// it is down.
#[cfg(unix)]
#[test]
fn say_speaks_from_standard_input_and_raises_the_speaking_flag_meanwhile() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("mouth-say");
    let out = dir.join("spoken.txt");
    let args_file = dir.join("args.txt");
    let program = dir.join("say");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\necho \"$#\" > '{}'\ncat > '{}'\nsleep 0.4\n",
            args_file.display(),
            out.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();

    let speaking = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (speaking, seen) = (speaking.clone(), seen.clone());
        std::thread::spawn(move || {
            for _ in 0..200 {
                if speaking.load(Ordering::SeqCst) {
                    seen.store(true, Ordering::SeqCst);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };
    let mut mouth = Say::new(program, speaking.clone());
    mouth.say("-n Two tasks are waiting.");
    watcher.join().unwrap();
    assert!(
        seen.load(Ordering::SeqCst),
        "the flag never went up while say ran"
    );
    assert!(
        !speaking.load(Ordering::SeqCst),
        "the flag is down after say"
    );
    assert_eq!(
        std::fs::read_to_string(&out).unwrap().trim(),
        "-n Two tasks are waiting."
    );
    assert_eq!(std::fs::read_to_string(&args_file).unwrap().trim(), "0");
}
