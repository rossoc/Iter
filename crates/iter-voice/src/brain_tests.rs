//! V3, V4 and V5 of task 344: the brain is one `claude -p` session per conversation (the first
//! turn gives it an id with `--session-id`, the next ones `--resume` it), allowed only the commands of
//! [`ALLOWED`] and never those of [`DENIED`]. Round 4 (barge-in): the brain is asked, polled,
//! cancelled and waited for, so the loop never blocks on it. The mouth's tests are in
//! `mouth_tests.rs`. No test runs the real `claude`: a shell script in a temp folder stands in.
//!
//! Task 347, R6: the brain moved to `iter_core::voice::brain` (the web asks the same agent
//! without whisper); these tests are unchanged but for this import.

use iter_core::voice::brain::{
    ALLOWED, Brain, Claude, DENIED, NO_SESSION, Session, args, first_message, inspect_line,
    new_session_id, parse_reply, uuid_v4,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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

/// First turn: print mode, JSON out, the model, the allow list, the session's id given with
/// `--session-id`; no `--resume`. The prompt is not an argument (it goes on standard input).
#[test]
fn the_first_turn_starts_a_session_with_json_out() {
    let argv = args(
        "haiku",
        Session::New("1b4e28ba-2fa1-41d2-883f-0016d3cca427"),
    );
    assert_eq!(
        after(&argv, "--session-id"),
        Some("1b4e28ba-2fa1-41d2-883f-0016d3cca427"),
        "{argv:?}"
    );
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
    let argv = args("sonnet", Session::Resume("abc-123"));
    assert_eq!(after(&argv, "--resume"), Some("abc-123"), "{argv:?}");
    assert!(!argv.iter().any(|a| a == "--session-id"), "{argv:?}");
    assert_eq!(after(&argv, "--model"), Some("sonnet"), "{argv:?}");
    assert_eq!(after(&argv, "--output-format"), Some("json"), "{argv:?}");
    assert!(argv.iter().any(|a| a == "-p"), "{argv:?}");
    for tool in ALLOWED {
        assert!(argv.iter().any(|a| a == tool), "{tool}: {argv:?}");
    }
}

/// The id of a new session is a v4 UUID (`claude --session-id` takes only a valid one): the
/// version and variant bits set over random bytes, 8-4-4-4-12 hex; two ids differ.
#[test]
fn a_new_session_id_is_a_v4_uuid() {
    assert_eq!(uuid_v4([0xff; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
    assert_eq!(uuid_v4([0; 16]), "00000000-0000-4000-8000-000000000000");
    let id = new_session_id().unwrap();
    let parts: Vec<&str> = id.split('-').collect();
    assert_eq!(
        parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
        [8, 4, 4, 4, 12]
    );
    assert!(parts[2].starts_with('4'), "{id}");
    assert!("89ab".contains(&parts[3][..1]), "{id}");
    assert_ne!(id, new_session_id().unwrap());
}

/// Nothing turns the permissions off: the allow list is the safety.
#[test]
fn no_argument_skips_the_permissions() {
    for argv in [
        args("haiku", Session::New("x")),
        args("haiku", Session::Resume("x")),
    ] {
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
    for argv in [
        args("haiku", Session::New("abc-123")),
        args("haiku", Session::Resume("abc-123")),
    ] {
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
    for argv in [
        args("haiku", Session::New("abc-123")),
        args("haiku", Session::Resume("abc-123")),
    ] {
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
    for argv in [
        args("haiku", Session::New("abc-123")),
        args("haiku", Session::Resume("abc-123")),
    ] {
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
    for argv in [
        args("haiku", Session::New("abc-123")),
        args("haiku", Session::Resume("abc-123")),
    ] {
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

/// Round 5, decision 5: the agent may read what a waiting session asks and send the user's
/// answer; it still may not stop a session. Fails today: neither rule is in `ALLOWED`.
#[test]
fn the_agent_may_read_and_answer_a_waiting_session() {
    for rule in ["Bash(iter session last *)", "Bash(iter session say * -m *)"] {
        assert!(ALLOWED.contains(&rule), "ALLOWED lacks {rule}: {ALLOWED:?}");
    }
    for command in [
        "iter session last app/fix-it",
        "iter session last \"app/Fix it\"",
        "iter session say app/fix-it -m Use SQLite.",
        "iter session say \"app/Fix it\" -m \"Use SQLite, and keep the tests.\"",
    ] {
        assert!(permitted(command), "refused: {command}");
    }
    assert!(
        DENIED
            .iter()
            .any(|d| d.starts_with("Bash(iter session stop")),
        "DENIED lost iter session stop: {DENIED:?}"
    );
    for command in [
        "iter session stop app/fix-it",
        "iter session stop app/fix-it -m done",
    ] {
        assert!(!permitted(command), "permitted: {command}");
    }
}

/// Round 5 addition, decision 8: the agent may bring a session in front of the user (it only
/// shows a window), so the user picks in a menu themselves. Fails today: no such rule.
#[test]
fn the_agent_may_open_a_session_for_the_user() {
    assert!(
        ALLOWED.contains(&"Bash(iter session open *)"),
        "ALLOWED lacks Bash(iter session open *): {ALLOWED:?}"
    );
    for command in [
        "iter session open app/fix-it",
        "iter session open \"app/Fix it\"",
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

    brain.ask("list my tasks").unwrap();
    assert_eq!(brain.wait().unwrap(), "ok, done");
    assert_eq!(brain.session().as_deref(), Some("abc-123"));
    brain.ask("start the first one").unwrap();
    brain.wait().unwrap();
    brain.forget();
    assert_eq!(brain.session(), None, "forget drops the session");
    brain.ask("a new conversation").unwrap();
    brain.wait().unwrap();

    let text = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = text.split("ARGS: ").skip(1).collect();
    assert_eq!(calls.len(), 3, "{text}");
    assert!(
        !calls[0].lines().next().unwrap().contains("--resume"),
        "{}",
        calls[0]
    );
    assert!(
        calls[0].lines().next().unwrap().contains("--session-id"),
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
    let failed = brain.ask("hello").and_then(|()| brain.wait());
    assert!(failed.is_err(), "{failed:?}");
    assert!(brain.session().is_some(), "the id given to the first turn");
}

// ---- Round 4 (barge-in), decision 8: the brain is asked, polled and stopped ----

/// Writes an executable stand-in for `claude` to `dir`: logs its arguments (`ARGS: ...`) to
/// `log`, reads standard input into it, then runs `body`.
#[cfg(unix)]
fn stand_in(dir: &Path, log: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("claude");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             echo \"ARGS: $*\" >> '{log}'\n\
             cat >> '{log}'\n\
             echo >> '{log}'\n\
             {body}\n",
            log = log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

const ANSWER: &str =
    r#"echo '{"type":"result","is_error":false,"result":"ok, done","session_id":"abc-123"}'"#;

/// Polls every 10 ms for up to `limit`; the reply, if one came.
fn poll_for(brain: &mut dyn Brain, limit: Duration) -> Option<crate::Result<String>> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Some(reply) = brain.poll() {
            return Some(reply);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// `ask` starts claude and returns at once; `poll` gives nothing while it thinks, then the reply
/// once it exited (and the session id is known then), then nothing again.
#[cfg(unix)]
#[test]
fn ask_returns_at_once_and_poll_gives_the_reply_when_claude_exited() {
    let dir = scratch("brain-poll");
    let log = dir.join("log.txt");
    let program = stand_in(&dir, &log, &format!("sleep 0.5\n{ANSWER}"));
    let mut brain = Claude::new(program, dir.clone(), "haiku".into(), "I".into());
    let started = Instant::now();
    brain.ask("list my tasks").unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "ask waited for claude ({:?})",
        started.elapsed()
    );
    assert!(brain.poll().is_none(), "a reply before claude exited");
    let reply = poll_for(&mut brain, Duration::from_secs(5)).expect("a reply in time");
    assert_eq!(reply.unwrap(), "ok, done");
    assert!(
        started.elapsed() >= Duration::from_millis(450),
        "the reply came before claude slept"
    );
    assert_eq!(brain.session().as_deref(), Some("abc-123"));
    assert!(brain.poll().is_none(), "the reply is given once");
}

/// A claude that writes a lot (a long reply, a chatty standard error) must not stall on a full
/// pipe: the brain reads while it waits, so the reply still comes.
#[cfg(unix)]
#[test]
fn a_long_answer_does_not_stall_on_a_full_pipe() {
    let dir = scratch("brain-pipe");
    let log = dir.join("log.txt");
    let body = "i=0\n\
                while [ $i -lt 4000 ]; do echo 'noise noise noise noise noise noise noise noise' >&2; i=$((i+1)); done\n\
                printf '{\"type\":\"result\",\"is_error\":false,\"session_id\":\"abc-123\",\"result\":\"'\n\
                i=0\n\
                while [ $i -lt 4000 ]; do printf 'word word word word word word word word word word '; i=$((i+1)); done\n\
                printf 'end\"}\\n'";
    let program = stand_in(&dir, &log, body);
    let mut brain = Claude::new(program, dir.clone(), "haiku".into(), "I".into());
    brain.ask("tell me everything").unwrap();
    let reply = poll_for(&mut brain, Duration::from_secs(10))
        .expect("no reply: the pipe filled up and claude stalled")
        .unwrap();
    assert!(reply.len() > 150_000, "{} bytes", reply.len());
    assert!(reply.ends_with("end"));
}

/// `cancel` stops claude at once (it must not run on and answer later); its reply is never
/// given; the session is the one before (here: the first turn's), so the next turn resumes it
/// with the note. Which signal stops it is the trial's choice (s27); the stand-in sleeps as its
/// own process, so either reaches it.
#[cfg(unix)]
#[test]
fn cancel_stops_claude_at_once_and_its_reply_is_never_given() {
    let dir = scratch("brain-cancel");
    let log = dir.join("log.txt");
    let program = stand_in(
        &dir,
        &log,
        &format!("case \"$*\" in *--resume*) exec sleep 30 ;; esac\n{ANSWER}"),
    );
    let mut brain = Claude::new(program, dir.clone(), "haiku".into(), "I".into());
    brain.ask("first").unwrap();
    assert_eq!(brain.wait().unwrap(), "ok, done");
    assert_eq!(brain.session().as_deref(), Some("abc-123"));

    brain.ask("second, which thinks for long").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let asked = Instant::now();
    brain.cancel();
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "cancel took {:?}",
        asked.elapsed()
    );
    assert!(
        poll_for(&mut brain, Duration::from_millis(300)).is_none(),
        "a cancelled turn gave a reply"
    );
    assert_eq!(
        brain.session().as_deref(),
        Some("abc-123"),
        "the session before the cancelled turn"
    );
    brain.cancel(); // nothing in flight: no effect, no panic
}

/// `wait` blocks until claude exited and gives its reply: the closing question and the end of the
/// input use it.
#[cfg(unix)]
#[test]
fn wait_blocks_until_the_reply() {
    let dir = scratch("brain-wait");
    let log = dir.join("log.txt");
    let program = stand_in(&dir, &log, &format!("sleep 0.3\n{ANSWER}"));
    let mut brain = Claude::new(program, dir.clone(), "haiku".into(), "I".into());
    brain.ask("hello").unwrap();
    let started = Instant::now();
    assert_eq!(brain.wait().unwrap(), "ok, done");
    assert!(started.elapsed() >= Duration::from_millis(200));
}

/// The trial (s27) chose to keep the session after a cancel (decision 5 (a)): the turn after a
/// cancelled one resumes the same id, with the same arguments as any later turn (no
/// `--fork-session`), and carries only the new words, not the instruction again.
#[cfg(unix)]
#[test]
fn a_turn_after_a_cancel_resumes_the_same_session_with_the_same_flags() {
    let dir = scratch("brain-after-cancel");
    let log = dir.join("log.txt");
    let program = stand_in(&dir, &log, &format!("sleep 0.3\n{ANSWER}"));
    let mut brain = Claude::new(
        program,
        dir.clone(),
        "haiku".into(),
        "VOICE-INSTRUCTION".into(),
    );
    brain.ask("first").unwrap();
    brain.wait().unwrap();
    std::fs::write(&log, "").unwrap();
    brain.ask("second").unwrap();
    brain.wait().unwrap();
    brain.ask("third").unwrap();
    std::thread::sleep(Duration::from_millis(100));
    brain.cancel();
    brain.ask("[iter: a note]\n\nfourth").unwrap();
    assert_eq!(brain.wait().unwrap(), "ok, done");

    let text = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = text.split("ARGS: ").skip(1).collect();
    let argv_of = |call: &str| call.lines().next().unwrap().to_string();
    let last = calls.last().unwrap();
    assert_eq!(
        argv_of(last),
        argv_of(calls[0]),
        "the turn after a cancel has the arguments of any later turn"
    );
    assert!(argv_of(last).contains("--resume abc-123"), "{last}");
    assert!(!argv_of(last).contains("--fork-session"), "{last}");
    assert!(
        last.contains("fourth") && !last.contains("VOICE-INSTRUCTION"),
        "{last}"
    );
    assert_eq!(brain.session().as_deref(), Some("abc-123"));
}

/// Waits until the stand-in wrote `path`. The bound is generous (30 s): macOS checks a script
/// just written on its first run, which takes seconds while the machine compiles, and a bound only
/// has to catch a stand-in that never starts.
fn started(path: &Path) {
    let start = Instant::now();
    while !path.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the stand-in never started"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Check of round 4, runs A and E: a first turn killed while thinking (no reply, so no id from
/// the JSON) used to leave its session orphaned and start a new one that ran nothing. Now the
/// first turn names its session with `--session-id`, and the next turn resumes that id, with only
/// the words (the instruction is in that session already).
#[cfg(unix)]
#[test]
fn a_first_turn_cancelled_before_its_reply_keeps_its_session() {
    let dir = scratch("brain-first-cancel");
    let log = dir.join("log.txt");
    let program = stand_in(
        &dir,
        &log,
        // The flag is touched only once the first call is fully logged: waiting for the log
        // alone cancels mid-`cat`, which then appends the first prompt after the second call.
        &format!(
            "case \"$*\" in *--session-id*) touch '{flag}'; exec sleep 30 ;; esac\n{ANSWER}",
            flag = dir.join("started").display()
        ),
    );
    let mut brain = Claude::new(
        program,
        dir.clone(),
        "haiku".into(),
        "VOICE-INSTRUCTION".into(),
    );
    brain.ask("first, which thinks for long").unwrap();
    started(&dir.join("started"));
    brain.cancel();
    let id = brain.session().expect("the first turn's id");
    brain.ask("[iter: a note]\n\nsecond").unwrap();
    assert_eq!(brain.wait().unwrap(), "ok, done");

    let text = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = text.split("ARGS: ").skip(1).collect();
    assert_eq!(calls.len(), 2, "{text}");
    let argv_of = |call: &str| call.lines().next().unwrap().to_string();
    assert!(
        argv_of(calls[0]).contains(&format!("--session-id {id}")),
        "{}",
        calls[0]
    );
    assert!(
        argv_of(calls[1]).contains(&format!("--resume {id}")),
        "{}",
        calls[1]
    );
    assert!(
        calls[1].contains("second") && !calls[1].contains("VOICE-INSTRUCTION"),
        "{}",
        calls[1]
    );
}

/// A first turn killed before claude wrote its session (at once) leaves nothing to resume:
/// `--resume` then says "No conversation found", and the brain starts that same id anew with
/// the instruction and the words, so the turn still gets its reply.
#[cfg(unix)]
#[test]
fn a_resume_of_a_session_never_written_starts_it_with_the_instruction() {
    let dir = scratch("brain-never-written");
    let log = dir.join("log.txt");
    let program = stand_in(
        &dir,
        &log,
        &format!(
            "case \"$*\" in *--resume*) echo '{NO_SESSION} with session ID: x' >&2; exit 1 ;; \
             *--session-id*) [ -e '{flag}' ] || {{ touch '{flag}'; exec sleep 30; }} ;; esac\n{ANSWER}",
            flag = dir.join("started").display()
        ),
    );
    let mut brain = Claude::new(
        program,
        dir.clone(),
        "haiku".into(),
        "VOICE-INSTRUCTION".into(),
    );
    brain.ask("first").unwrap();
    started(&dir.join("started"));
    brain.cancel();
    let id = brain.session().unwrap();
    brain.ask("second").unwrap();
    let reply = poll_for(&mut brain, Duration::from_secs(5));
    assert_eq!(reply.unwrap().unwrap(), "ok, done");

    let text = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = text.split("ARGS: ").skip(1).collect();
    assert_eq!(calls.len(), 3, "{text}");
    let argv_of = |call: &str| call.lines().next().unwrap().to_string();
    assert!(
        argv_of(calls[1]).contains(&format!("--resume {id}")),
        "{}",
        calls[1]
    );
    assert!(
        argv_of(calls[2]).contains(&format!("--session-id {id}")),
        "{}",
        calls[2]
    );
    assert!(
        calls[2].contains("VOICE-INSTRUCTION") && calls[2].contains("second"),
        "{}",
        calls[2]
    );
}
