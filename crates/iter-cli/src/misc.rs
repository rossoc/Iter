//! The commands that belong to no entity: `iter comment`, `iter t`, and
//! the hidden `iter internal hook`/`kill-server`/`restore` that tmux invokes.

use crate::Run;
use crate::args::{AgentState, HookEvent, InternalCommand};
use iter_core::app::App;
use iter_core::error::Result;
use iter_core::github::{GhCli, IssueTracker};
use iter_core::locate::{current_task, linked_issue, require_github, task_or_current};
use iter_core::models::{Project, SessionConfig, Task};
use iter_core::tmux::{Multiplexer, TmuxClient};
use iter_core::workspace::clock::{
    client_left_tmux_session, close_stale_session, start_for_tmux_session, stop_for_tmux_session,
};
use std::path::Path;

pub(crate) fn comment_cmd(app: &App, task_ref: Option<&str>, message: &str) -> Result<()> {
    let db = &app.db;
    let (project, task) = task_or_current(db, task_ref)?;
    require_github(&project)?;
    let issue = linked_issue(&project, &task)?;
    GhCli::system().comment(&project.base_path, issue, message)?;
    println!("posted comment on issue #{issue}");
    Ok(())
}

pub(crate) fn t_cmd(app: &App) -> Result<()> {
    let db = &app.db;
    let (project, task) = current_task(db)?;
    println!("{}", task.label(&project));
    Ok(())
}

fn hook_cmd(app: &App, tmux: &dyn Multiplexer, event: &HookEvent) -> Result<()> {
    let db = &app.db;
    match event {
        // fires on attach and `switch-client` alike. The session left is closed before the one entered opens;
        // `previous` is empty on a first attach, equal to `session` when a switch stays put
        HookEvent::ClientSessionChanged {
            client,
            session,
            previous,
        } => {
            tmux.remember_client_session(client, session)?;
            if let Some(previous) = previous
                .as_deref()
                .filter(|p| !p.is_empty() && p != session)
            {
                client_left_tmux_session(db, tmux, previous)?;
            }
            start_for_tmux_session(db, session)
        }
        HookEvent::ClientDetached { client } => match tmux.take_client_session(client) {
            Some(session) => client_left_tmux_session(db, tmux, &session),
            None => Ok(()), // attached before the hooks were installed
        },
        HookEvent::SessionClosed { session } => stop_for_tmux_session(db, tmux, session),
    }
}

/// Stops every tmux session's clock, then kills the server: tmux fires no hook when the server goes away with clients attached.
fn kill_server_cmd(app: &App, tmux: &dyn Multiplexer) -> Result<()> {
    // one session failing to stop must not leave the server behind: kill it regardless, report the first error
    let mut stopped: Result<()> = Ok(());
    for session in tmux.list_sessions() {
        let result = stop_for_tmux_session(&app.db, tmux, &session);
        if stopped.is_ok() {
            stopped = result;
        }
    }
    tmux.kill_server()?;
    stopped
}

/// Puts iter back on a tmux server that just came up (e.g. tmux-resurrect restored the sessions by name, which reconnects tasks);
/// redoes everything else. Safe to repeat.
fn restore_cmd(app: &App, tmux: &dyn Multiplexer) -> Result<()> {
    let db = &app.db;
    let tracked: Vec<(SessionConfig, String)> = db
        .list::<SessionConfig>()?
        .into_iter()
        .filter_map(|config| {
            let name = config.tmux_session_name.clone()?;
            Some((config, name))
        })
        .collect();

    // a session newer than resurrect's last save is started again
    for (config, name) in &tracked {
        if tmux.session_exists(name) {
            continue;
        }
        let base_path = match db.get::<Task>(config.task_id)? {
            Some(task) => db.get::<Project>(task.project_id)?.map(|p| p.base_path),
            None => None,
        };
        let cwd = [config.worktree_path.clone(), base_path]
            .into_iter()
            .flatten()
            .find(|path| Path::new(path).is_dir());
        match cwd {
            Some(cwd) => tmux.create_session(name, &cwd)?,
            None => eprintln!("note: not recreating '{name}': its directory is gone"),
        }
    }

    // hooks live in the server, so the old server's went with it
    tmux.install_hooks_for_current_exe()?;

    if let Some(server_start) = tmux.server_start_time() {
        let last_save = tmux.last_resurrect_save();
        for (config, _) in &tracked {
            close_stale_session(db, config.task_id, server_start, last_save)?;
        }
    }

    // resurrect re-attaches the client before the hooks existed, so that attach was never seen
    for (_, name) in &tracked {
        if tmux.any_client_attached(name) {
            start_for_tmux_session(db, name)?;
        }
    }

    // resurrect brings a claude window back as a shell (task 449), and a session started again
    // above has none at all (task 452): each is named with what resumes it, nothing is typed
    for (config, name) in &tracked {
        if !tmux.session_exists(name) {
            continue;
        }
        let Some(task) = db.get::<Task>(config.task_id)? else {
            continue;
        };
        let Some(project) = db.get::<Project>(task.project_id)? else {
            continue;
        };
        if let Some(note) = crate::session::restored_note(app, tmux, &project, &task, name)? {
            eprintln!("{note}");
        }
    }
    Ok(())
}

impl Run for InternalCommand {
    fn run(&self, app: &App) -> Result<()> {
        match self {
            Self::Hook { event } => hook_cmd(app, &TmuxClient::system(), event),
            Self::KillServer => kill_server_cmd(app, &TmuxClient::system()),
            Self::Restore => restore_cmd(app, &TmuxClient::system()),
            Self::Paste {
                session,
                window,
                instruction,
                send,
            } => {
                let outcome = crate::session::send::paste(
                    app,
                    &TmuxClient::system(),
                    session,
                    window,
                    instruction,
                    *send,
                )?;
                eprintln!("{outcome}");
                Ok(())
            }
            Self::Agent { task, state } => {
                // a headless claude in the same folder fires the same hooks (task 342)
                let entrypoint = std::env::var(crate::claude_hooks::ENTRYPOINT).ok();
                if crate::claude_hooks::headless(entrypoint.as_deref()) {
                    return Ok(());
                }
                // the hooks name no task (task 343): found like every command finds it; none
                // found is said and is no error, a hook must never break claude
                let task_id = match task {
                    Some(id) => *id,
                    None => match iter_core::locate::current_task(&app.db) {
                        Ok((_, task)) => iter_core::db::Table::id(&task),
                        Err(e) => {
                            eprintln!("iter internal agent: no task to mark: {e}");
                            return Ok(());
                        }
                    },
                };
                agent_cmd(app, task_id, *state, &hook_payload());
                Ok(())
            }
        }
    }
}

/// How long a hook waits for its payload: Claude Code writes it and closes the pipe at once,
/// so this is only reached when standard input is a pipe nobody closes (a hook must not hang).
const PAYLOAD_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// What Claude Code hands a hook on standard input; empty when standard input is a terminal,
/// cannot be read, or stays open past [`PAYLOAD_WAIT`].
fn hook_payload() -> String {
    use std::io::{IsTerminal, Read};
    if std::io::stdin().is_terminal() {
        return String::new();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut bytes);
        let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    rx.recv_timeout(PAYLOAD_WAIT).unwrap_or_default()
}

/// Makes (`awaiting`, holding what the hook's `payload` says was asked) or removes (`working`)
/// task `task_id`'s `awaiting` marker. A hook must never break claude: an unknown task, or a
/// folder that cannot be written, is said on stderr and is not an error; any payload (none,
/// garbage) still marks the task.
fn agent_cmd(app: &App, task_id: i64, state: AgentState, payload: &str) {
    let set = || -> Result<bool> {
        let Some(task) = app.db.get::<Task>(task_id)? else {
            return Ok(false);
        };
        let Some(project) = app.db.get::<Project>(task.project_id)? else {
            return Ok(false);
        };
        let dir = iter_core::agent::taskdir::of(&app.db, &project, &task)?;
        // task 425: where the transcript stands now, so an Esc after this hook (which fires
        // none) reads as claude waiting; a hook naming none moves the recorded one's mark on
        match crate::claude_hooks::transcript_path(payload) {
            Some(path) => dir.record_transcript(&path)?,
            None => dir.restamp_transcript()?,
        }
        match state {
            AgentState::Working => dir.set_awaiting(None)?,
            AgentState::Awaiting => {
                if let Some(asked) = crate::claude_hooks::asked(payload, dir.asked().as_ref()) {
                    dir.set_awaiting(Some(&asked))?;
                }
            }
        }
        Ok(true)
    };
    if let Err(e) = set() {
        eprintln!("iter internal agent: {e}");
    }
}

/// Task 344, round 5, decision 2: `iter internal agent <task> awaiting` reads the hook's JSON
/// (the caller reads standard input; here it is a string) and records what was asked. The hook
/// command does not change, and whatever the payload is the task is marked and nothing fails.
/// Which payload fields the installed claude really sends is settled by the trial (s37): the
/// field names here are the documented ones.
#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::agent::taskdir::{Asked, AskedKind, TaskDir};
    use iter_core::fixtures;
    use iter_core::process::fake::FakeRunner;

    /// The app over the world's database and the folder of its task `Fix it`.
    fn world(tag: &str) -> (App, i64, TaskDir) {
        let w = fixtures::world(tag);
        let dir = TaskDir::new(w.notes.join("tasks").join(w.task_id.to_string()));
        (App::with_db(w.db), w.task_id, dir)
    }

    fn asked(kind: AskedKind, text: &str) -> Option<Asked> {
        Some(Asked {
            kind,
            text: text.into(),
        })
    }

    /// `Stop` with `last_assistant_message`: that text, a question.
    #[test]
    fn a_stop_records_the_last_assistant_message_as_a_question() {
        let (app, task, dir) = world("hook-stop-message");
        let payload = r#"{"session_id":"abc","transcript_path":"/nowhere.jsonl","cwd":"/tmp","hook_event_name":"Stop","stop_hook_active":false,"last_assistant_message":"Shall I use Postgres or SQLite?"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, payload);
        assert!(dir.is_awaiting());
        assert_eq!(
            dir.asked(),
            asked(AskedKind::Question, "Shall I use Postgres or SQLite?")
        );
    }

    /// `Stop` without `last_assistant_message`: the text of the last assistant entry of
    /// `transcript_path` (JSONL), not an earlier one, not a later entry of another type.
    #[test]
    fn a_stop_without_the_message_takes_the_last_assistant_entry_of_the_transcript() {
        let (app, task, dir) = world("hook-stop-transcript");
        let folder = fixtures::scratch("hook-stop-transcript-file");
        std::fs::create_dir_all(&folder).unwrap();
        let transcript = folder.join("session.jsonl");
        let lines = [
            r#"{"type":"user","message":{"role":"user","content":"Add a login page."}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Looking at the routes first."}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Which database do you want, Postgres or SQLite?"}]}}"#,
            r#"{"type":"system","subtype":"stop_hook_summary","content":"hooks ran"}"#,
        ];
        std::fs::write(&transcript, lines.join("\n") + "\n").unwrap();
        let payload = serde_json::json!({
            "session_id": "abc",
            "transcript_path": transcript,
            "hook_event_name": "Stop",
            "stop_hook_active": false,
        })
        .to_string();
        agent_cmd(&app, task, AgentState::Awaiting, &payload);
        assert_eq!(
            dir.asked(),
            asked(
                AskedKind::Question,
                "Which database do you want, Postgres or SQLite?"
            )
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// `Stop` with neither the field nor a readable transcript: waiting, nothing recorded.
    #[test]
    fn a_stop_with_nothing_to_read_still_marks_the_task() {
        let (app, task, dir) = world("hook-stop-nothing");
        let payload = r#"{"hook_event_name":"Stop","transcript_path":"/no/such/file.jsonl"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, payload);
        assert_eq!(dir.asked(), asked(AskedKind::Question, ""));
    }

    /// A permission prompt in the middle of work (`PreToolUse` removed the marker): the
    /// notification's `message`, a notice.
    #[test]
    fn a_permission_notification_is_written_as_a_notice() {
        let (app, task, dir) = world("hook-notice");
        let payload = r#"{"session_id":"abc","hook_event_name":"Notification","message":"Claude needs your permission to use Bash","notification_type":"permission_prompt"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, payload);
        assert_eq!(
            dir.asked(),
            asked(
                AskedKind::Notice,
                "Claude needs your permission to use Bash"
            )
        );
    }

    /// About a minute after a stop Claude Code says "Claude is waiting for your input": a
    /// notification never replaces a recorded question.
    #[test]
    fn an_idle_notification_leaves_a_recorded_question_as_it_is() {
        let (app, task, dir) = world("hook-idle");
        let stop = r#"{"hook_event_name":"Stop","last_assistant_message":"Shall I use Postgres or SQLite?"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, stop);
        let idle = r#"{"hook_event_name":"Notification","message":"Claude is waiting for your input","notification_type":"idle_prompt"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, idle);
        assert_eq!(
            dir.asked(),
            asked(AskedKind::Question, "Shall I use Postgres or SQLite?")
        );
        // nor an empty marker (a question with nothing recorded)
        let (app, task, dir) = world("hook-idle-empty");
        agent_cmd(&app, task, AgentState::Awaiting, "");
        agent_cmd(&app, task, AgentState::Awaiting, idle);
        assert_eq!(dir.asked(), asked(AskedKind::Question, ""));
    }

    /// Task 342 R2: an idle input prompt means no dialog is open, so a notice still in the
    /// marker is stale (Esc on a menu, a denied permission, an interrupt): it gives way to a
    /// question with nothing recorded, and the task reads as waiting for an answer, not for a
    /// dialog. Fails today: `idle_prompt` keeps whatever marker is there.
    #[test]
    fn an_idle_notification_replaces_a_stale_notice_with_a_question() {
        let (app, task, dir) = world("hook-idle-notice");
        let notice = r#"{"hook_event_name":"Notification","message":"Claude needs your permission to use Bash","notification_type":"permission_prompt"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, notice);
        assert_eq!(dir.asked().map(|a| a.kind), Some(AskedKind::Notice));
        let idle = r#"{"hook_event_name":"Notification","message":"Claude is waiting for your input","notification_type":"idle_prompt"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, idle);
        assert_eq!(dir.asked(), asked(AskedKind::Question, ""));
    }

    /// A notification replaces a notice (a second dialog), and a stop replaces a notice.
    #[test]
    fn a_notice_gives_way_to_a_newer_notice_and_to_a_stop() {
        let (app, task, dir) = world("hook-notice-newer");
        let first = r#"{"hook_event_name":"Notification","message":"Claude needs your permission to use Bash"}"#;
        let second = r#"{"hook_event_name":"Notification","message":"Claude needs your permission to use Read"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, first);
        agent_cmd(&app, task, AgentState::Awaiting, second);
        assert_eq!(
            dir.asked(),
            asked(
                AskedKind::Notice,
                "Claude needs your permission to use Read"
            )
        );
        let stop = r#"{"hook_event_name":"Stop","last_assistant_message":"Done. Shall I push?"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, stop);
        assert_eq!(
            dir.asked(),
            asked(AskedKind::Question, "Done. Shall I push?")
        );
    }

    /// Garbage, an empty payload or an unknown event: the task is still marked, nothing
    /// recorded, no panic.
    #[test]
    fn any_payload_still_marks_the_task() {
        for (i, payload) in [
            "",
            "not json {",
            "[1, 2, 3]",
            r#"{"hook_event_name":"SubagentStop"}"#,
            r#"{"hook_event_name":"Stop","last_assistant_message":42}"#,
        ]
        .into_iter()
        .enumerate()
        {
            let (app, task, dir) = world(&format!("hook-any-{i}"));
            agent_cmd(&app, task, AgentState::Awaiting, payload);
            assert_eq!(
                dir.asked(),
                asked(AskedKind::Question, ""),
                "payload {payload:?}"
            );
        }
    }

    /// `working` removes the marker whatever it held, and whatever its payload says.
    #[test]
    fn working_removes_what_was_asked() {
        let (app, task, dir) = world("hook-working");
        let stop = r#"{"hook_event_name":"Stop","last_assistant_message":"Which one?"}"#;
        agent_cmd(&app, task, AgentState::Awaiting, stop);
        agent_cmd(
            &app,
            task,
            AgentState::Working,
            r#"{"hook_event_name":"UserPromptSubmit","prompt":"The first."}"#,
        );
        assert!(!dir.awaiting_path().exists());
        agent_cmd(&app, task, AgentState::Working, "garbage");
        assert!(!dir.awaiting_path().exists());
    }

    // ---- round 5 addition, decision 7: a notice carries its content ----

    /// A scratch transcript of `entries` (JSONL) and a Notification payload naming it.
    fn notice_payload(tag: &str, entries: &[serde_json::Value], message: &str) -> String {
        let folder = fixtures::scratch(tag);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("session.jsonl");
        let text: Vec<String> = entries.iter().map(|e| e.to_string()).collect();
        std::fs::write(&path, text.join("\n") + "\n").unwrap();
        serde_json::json!({
            "session_id": "abc",
            "transcript_path": path,
            "hook_event_name": "Notification",
            "message": message,
        })
        .to_string()
    }

    fn user(text: &str) -> serde_json::Value {
        serde_json::json!({"type":"user","message":{"role":"user","content":text}})
    }

    /// The last assistant entry: some text, then a call of `tool` with `input`, no result yet.
    fn pending(tool: &str, input: serde_json::Value) -> serde_json::Value {
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
            {"type":"text","text":"One thing first."},
            {"type":"tool_use","id":"toolu_1","name":tool,"input":input}
        ]}})
    }

    /// A pending `AskUserQuestion`: the notice holds each question and its options' labels.
    #[test]
    fn a_notice_records_the_pending_questions_and_their_options() {
        let (app, task, dir) = world("hook-ask");
        let ask = pending(
            "AskUserQuestion",
            serde_json::json!({"questions":[
                {"question":"Which database should the login use?","header":"Database","multiSelect":false,
                 "options":[
                    {"label":"Postgres","description":"The server the app already runs"},
                    {"label":"SQLite","description":"A file beside the binary"}]},
                {"question":"Keep the old sessions?","header":"Sessions","multiSelect":false,
                 "options":[{"label":"Keep them","description":""},{"label":"Drop them","description":""}]}
            ]}),
        );
        let payload = notice_payload(
            "hook-ask-file",
            &[user("Add a login."), ask],
            "Claude needs your input",
        );
        agent_cmd(&app, task, AgentState::Awaiting, &payload);
        let got = dir.asked().expect("waiting");
        assert_eq!(got.kind, AskedKind::Notice);
        for wanted in [
            "Which database should the login use?",
            "Postgres",
            "SQLite",
            "Keep the old sessions?",
            "Keep them",
            "Drop them",
        ] {
            assert!(got.text.contains(wanted), "{wanted} in {:?}", got.text);
        }
        let at = |s: &str| got.text.find(s).unwrap();
        assert!(
            at("Which database") < at("Postgres") && at("Postgres") < at("Keep the old"),
            "each question before its options: {:?}",
            got.text
        );
    }

    /// Task 342 R2b: `idle_prompt` while the transcript still ends on a tool call with no
    /// result: the dialog is still open, so its notice stays. Once the call has its result
    /// (the dialog went: Esc on a menu, a denial), idle_prompt replaces the notice with a
    /// question with nothing recorded. Fails today: round 1 replaces any notice.
    #[test]
    fn an_idle_notification_keeps_the_notice_of_a_dialog_still_open() {
        let bash = pending(
            "Bash",
            serde_json::json!({"command":"rm -rf target/debug","description":"Clean the build"}),
        );
        let transcript_of = |payload: &str| {
            let v: serde_json::Value = serde_json::from_str(payload).unwrap();
            std::path::PathBuf::from(v["transcript_path"].as_str().unwrap())
        };
        let idle = |path: &std::path::Path| {
            serde_json::json!({
                "hook_event_name": "Notification",
                "transcript_path": path,
                "message": "Claude is waiting for your input",
                "notification_type": "idle_prompt",
            })
            .to_string()
        };

        // the call is still pending: the notice stays
        let (app, task, dir) = world("hook-idle-open");
        let payload = notice_payload(
            "hook-idle-open-file",
            &[user("Clean up."), bash.clone()],
            "Claude needs your permission to use Bash",
        );
        agent_cmd(&app, task, AgentState::Awaiting, &payload);
        let notice = dir.asked().expect("waiting");
        assert_eq!(notice.kind, AskedKind::Notice);
        let path = transcript_of(&payload);
        agent_cmd(&app, task, AgentState::Awaiting, &idle(&path));
        assert_eq!(dir.asked(), Some(notice));

        // the call has its result (the dialog went): the notice gives way
        let (app, task, dir) = world("hook-idle-gone");
        let payload = notice_payload(
            "hook-idle-gone-file",
            &[user("Clean up."), bash],
            "Claude needs your permission to use Bash",
        );
        agent_cmd(&app, task, AgentState::Awaiting, &payload);
        let path = transcript_of(&payload);
        let denied = serde_json::json!({"type":"user","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":"toolu_1","content":"The user doesn't want to proceed with this tool use.","is_error":true}
        ]}});
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str(&format!("{denied}\n"));
        std::fs::write(&path, text).unwrap();
        agent_cmd(&app, task, AgentState::Awaiting, &idle(&path));
        assert_eq!(dir.asked(), asked(AskedKind::Question, ""));
    }

    /// A pending Bash call held for permission: the notice names the tool and the command.
    #[test]
    fn a_permission_notice_records_the_pending_command() {
        let (app, task, dir) = world("hook-perm-bash");
        let bash = pending(
            "Bash",
            serde_json::json!({"command":"rm -rf target/debug","description":"Clean the build"}),
        );
        let payload = notice_payload(
            "hook-perm-bash-file",
            &[user("Clean up."), bash],
            "Claude needs your permission to use Bash",
        );
        agent_cmd(&app, task, AgentState::Awaiting, &payload);
        let got = dir.asked().expect("waiting");
        assert_eq!(got.kind, AskedKind::Notice);
        assert!(got.text.contains("Bash"), "{:?}", got.text);
        assert!(got.text.contains("rm -rf target/debug"), "{:?}", got.text);
    }

    /// Nothing pending to read (no transcript, or the last call already has its result): the
    /// plain notification message, as before.
    #[test]
    fn an_unreadable_transcript_keeps_the_plain_message() {
        let message = "Claude needs your permission to use Bash";
        let (app, task, dir) = world("hook-perm-none");
        let payload = serde_json::json!({
            "hook_event_name": "Notification",
            "transcript_path": "/no/such/transcript.jsonl",
            "message": message,
        })
        .to_string();
        agent_cmd(&app, task, AgentState::Awaiting, &payload);
        assert_eq!(dir.asked(), asked(AskedKind::Notice, message));

        let (app, task, dir) = world("hook-perm-answered");
        let done = serde_json::json!({"type":"user","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":"toolu_1","content":"removed"}]}});
        let payload = notice_payload(
            "hook-perm-answered-file",
            &[
                user("Clean up."),
                pending("Bash", serde_json::json!({"command":"rm -rf target/debug"})),
                done,
            ],
            message,
        );
        agent_cmd(&app, task, AgentState::Awaiting, &payload);
        assert_eq!(dir.asked(), asked(AskedKind::Notice, message));
    }

    // ---- task 425: Esc interrupting claude fires no hook, so the hooks remember the transcript ----

    /// R1: every hook, `working` and `awaiting` alike, records its payload's `transcript_path`
    /// in the task folder (read back with `TaskDir::transcript`); a payload without one, or no
    /// payload at all, leaves the record as it is. Fails today: nothing is recorded.
    #[test]
    fn a_hook_records_the_transcript_its_claude_writes() {
        let (app, task, dir) = world("hook-record-transcript");
        let folder = fixtures::scratch("hook-record-transcript-file");
        std::fs::create_dir_all(&folder).unwrap();
        let first = folder.join("first.jsonl");
        let second = folder.join("second.jsonl");
        std::fs::write(&first, format!("{}\n", user("Add a login."))).unwrap();
        std::fs::write(&second, format!("{}\n", user("Add a logout."))).unwrap();
        assert_eq!(dir.transcript(), None, "nothing recorded yet");

        let prompt = serde_json::json!({
            "session_id": "abc",
            "transcript_path": first,
            "hook_event_name": "UserPromptSubmit",
            "prompt": "Add a login.",
        })
        .to_string();
        agent_cmd(&app, task, AgentState::Working, &prompt);
        assert_eq!(
            dir.transcript(),
            Some(first.clone()),
            "a working hook records"
        );

        // no transcript_path, garbage, nothing: the record stays
        for payload in [
            r#"{"hook_event_name":"PostToolUse","tool_name":"Bash"}"#,
            "not json {",
            "",
        ] {
            agent_cmd(&app, task, AgentState::Working, payload);
            assert_eq!(dir.transcript(), Some(first.clone()), "{payload:?}");
        }

        // an awaiting hook records too (a new claude in the same folder: a new transcript)
        let stop = serde_json::json!({
            "session_id": "def",
            "transcript_path": second,
            "hook_event_name": "Stop",
            "last_assistant_message": "Which page?",
        })
        .to_string();
        agent_cmd(&app, task, AgentState::Awaiting, &stop);
        assert_eq!(
            dir.transcript(),
            Some(second.clone()),
            "an awaiting hook records"
        );
        assert_eq!(dir.asked(), asked(AskedKind::Question, "Which page?"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// An unknown task with a payload: nothing written anywhere, no panic.
    #[test]
    fn an_unknown_task_with_a_payload_does_nothing() {
        let (app, _, dir) = world("hook-unknown");
        let stop = r#"{"hook_event_name":"Stop","last_assistant_message":"Which one?"}"#;
        agent_cmd(&app, 999, AgentState::Awaiting, stop);
        let other = dir.root().with_file_name("999");
        assert!(!other.exists(), "{}", other.display());
        assert!(!dir.awaiting_path().exists());
    }

    // ---- task 449: restore names the sessions whose claude window came back a shell ----

    /// A tracked tmux session as tmux-resurrect restores it (it exists), whose row names a
    /// worktree, there when `worktree_lives`, and whose panes run `pane`; an empty `pane` is no
    /// claude window at all.
    fn restored(tag: &str, pane: &str, worktree_lives: bool) -> (App, FakeRunner, String, String) {
        let app = App::with_db(fixtures::db());
        let project_id = app
            .db
            .insert(&Project {
                tmux: true,
                ..fixtures::project("app")
            })
            .unwrap();
        let task_id = fixtures::add_task(&app.db, project_id, "Fix it");
        let session = format!("app/{task_id} Fix it");
        let worktree = fixtures::scratch(tag);
        if worktree_lives {
            std::fs::create_dir_all(&worktree).unwrap();
        }
        app.db
            .insert(&SessionConfig {
                id: None,
                task_id,
                tmux_session_name: Some(session.clone()),
                github_branch: None,
                worktree_path: Some(worktree.display().to_string()),
            })
            .unwrap();
        let runner = FakeRunner::default();
        runner.reply("tmux list-sessions", &format!("{session}\n"));
        if pane.is_empty() {
            // no claude window, as tmux 3.7b answers it (task 452): list-panes fails ("can't
            // find window"), display-message falls back to another pane, the bare shell
            runner.fail("tmux list-panes");
            runner.reply("tmux display", "zsh\n");
        } else {
            runner.reply("tmux display", &format!("{pane}\n"));
            runner.reply("tmux list-panes", &format!("{pane}\n"));
        }
        (app, runner, session, worktree.display().to_string())
    }

    /// R4 of task 449: after a restore, a tracked session whose claude window runs only a shell
    /// and whose worktree lives is named on stderr, with the `iter session say` that resumes it;
    /// nothing is respawned nor typed in any session. A pane running claude, or a shell whose
    /// worktree is gone, gets no note. Run again in a child of the test binary (scratch HOME and
    /// config, no TMUX) so its stderr can be read; the child marks each case on stderr. Fails
    /// today: restore prints no note.
    #[test]
    fn restore_names_a_session_whose_claude_window_is_a_shell() {
        const CHILD: &str = "ITER_TEST_449_RESTORE_CHILD";
        let cases = [
            ("shell", "zsh", true),
            ("claude", "claude", true),
            ("gone", "zsh", false),
        ];
        if std::env::var_os(CHILD).is_none() {
            let home = fixtures::scratch("restore-449-home");
            std::fs::create_dir_all(home.join("config")).unwrap();
            let module = module_path!().split_once("::").map_or("", |(_, m)| m);
            let test = format!("{module}::restore_names_a_session_whose_claude_window_is_a_shell");
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join("config"))
                .env("TMUX_TMPDIR", &home)
                .env_remove("TMUX")
                .output()
                .expect("the test binary runs");
            let _ = std::fs::remove_dir_all(&home);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success() && stdout.contains("1 passed"),
                "the child failed:\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
            );
            let mut case = "";
            let mut noted: Vec<(&str, &str)> = Vec::new();
            for line in stderr.lines() {
                if let Some(name) = line.strip_prefix("== case ") {
                    case = cases
                        .iter()
                        .map(|c| c.0)
                        .find(|c| *c == name)
                        .unwrap_or_default();
                } else if line.starts_with("note: claude is not running in '") {
                    noted.push((case, line));
                }
            }
            let names: Vec<&str> = noted.iter().map(|n| n.0).collect();
            assert_eq!(names, ["shell"], "one note, for the shell:\n{stderr}");
            let note = noted[0].1;
            for piece in [
                ":claude'",
                "Fix it",
                "`iter session say ",
                "claude --continue",
            ] {
                assert!(note.contains(piece), "`{piece}` in {note}");
            }
            return;
        }

        for (name, pane, lives) in cases {
            eprintln!("== case {name}");
            let (app, runner, _, worktree) = restored(&format!("restore-449-{name}"), pane, lives);
            restore_cmd(&app, &TmuxClient::new(&runner, false)).unwrap();
            let calls = runner.calls();
            for kind in [
                "tmux respawn-pane",
                "tmux send-keys",
                "tmux set-buffer",
                "tmux paste-buffer",
            ] {
                assert!(
                    !calls.iter().any(|c| c.starts_with(kind)),
                    "{name}: {kind}: {calls:?}"
                );
            }
            let _ = std::fs::remove_dir_all(&worktree);
        }
    }

    // ---- task 452: restore names the sessions that have no claude window at all ----

    /// R4 of task 452: after a restore, a tracked session with NO claude window (`list-panes`
    /// fails on it, `display-message` answers the fallback `zsh`) and a live worktree is named on stderr with the `iter session say`
    /// that creates it, whether it was there already ("missing") or restore itself just started
    /// it again bare ("recreated": `has-session` fails until restore's `new-session`); a gone
    /// worktree ("gone") gets no note. Restore creates no window and types nothing. Run again
    /// in a child of the test binary (scratch HOME and config, no TMUX) so its stderr can be
    /// read; the child marks each case on stderr. Fails today: no note for either.
    #[test]
    fn restore_names_a_session_with_no_claude_window() {
        const CHILD: &str = "ITER_TEST_452_RESTORE_CHILD";
        let cases = [
            ("missing", false, true),
            ("recreated", true, true),
            ("gone", false, false),
        ];
        if std::env::var_os(CHILD).is_none() {
            let home = fixtures::scratch("restore-452-home");
            std::fs::create_dir_all(home.join("config")).unwrap();
            let module = module_path!().split_once("::").map_or("", |(_, m)| m);
            let test = format!("{module}::restore_names_a_session_with_no_claude_window");
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join("config"))
                .env("TMUX_TMPDIR", &home)
                .env_remove("TMUX")
                .output()
                .expect("the test binary runs");
            let _ = std::fs::remove_dir_all(&home);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success() && stdout.contains("1 passed"),
                "the child failed:\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
            );
            let mut case = "";
            let mut noted: Vec<(&str, &str)> = Vec::new();
            for line in stderr.lines() {
                if let Some(name) = line.strip_prefix("== case ") {
                    case = cases
                        .iter()
                        .map(|c| c.0)
                        .find(|c| *c == name)
                        .unwrap_or_default();
                } else if line.starts_with("note: '") && line.contains("has no claude window") {
                    noted.push((case, line));
                }
            }
            let names: Vec<&str> = noted.iter().map(|n| n.0).collect();
            assert_eq!(
                names,
                ["missing", "recreated"],
                "one note each, none for the gone worktree:\n{stderr}"
            );
            for (_, note) in &noted {
                for piece in [
                    "Fix it'",
                    "has no claude window",
                    "`iter session say ",
                    "creates it",
                    "claude --continue",
                ] {
                    assert!(note.contains(piece), "`{piece}` in {note}");
                }
            }
            return;
        }

        for (name, recreated, lives) in cases {
            eprintln!("== case {name}");
            let (app, runner, session, worktree) =
                restored(&format!("restore-452-{name}"), "", lives);
            let runner = std::rc::Rc::new(runner);
            if recreated {
                // the session is gone until restore starts it again
                runner.fail("tmux has-session");
                let weak = std::rc::Rc::downgrade(&runner);
                runner.on_call("tmux new-session", move |_| {
                    if let Some(runner) = weak.upgrade() {
                        runner
                            .failing
                            .borrow_mut()
                            .retain(|p| p != "tmux has-session");
                    }
                });
            }
            restore_cmd(&app, &TmuxClient::new(&*runner, false)).unwrap();
            let calls = runner.calls();
            if recreated {
                assert!(
                    calls
                        .iter()
                        .any(|c| c.starts_with(&format!("tmux new-session -d -s {session}"))),
                    "{name}: restore starts it again: {calls:?}"
                );
            }
            for kind in [
                "tmux new-window",
                "tmux respawn-pane",
                "tmux send-keys",
                "tmux set-buffer",
                "tmux paste-buffer",
            ] {
                assert!(
                    !calls.iter().any(|c| c.starts_with(kind)),
                    "{name}: {kind}: {calls:?}"
                );
            }
            let _ = std::fs::remove_dir_all(&worktree);
        }
    }
}
