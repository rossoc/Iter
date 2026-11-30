//! Task 347, the voice panel's server side (R1, R3, R5, R9, R10): the button every page carries
//! outside `<main>`, the no-JS `/voice` page, the history newest first a page at a time, a typed
//! turn (to the inbox while `iter listen` runs, else asked in the background), starting and
//! stopping the loop, and what is going on now.
//!
//! Like `toast_tests`, each test runs again in a child process whose config folder (and so the
//! transcripts folder, `<config>/transcripts`) is a scratch one. Nothing runs the real `claude` or
//! `iter listen`: a shell script on `PATH` stands in for `claude`, and `$ITER_LISTEN_PROGRAM`
//! names the stand-in started instead of `<iter> listen`. No test name here holds the word
//! "listen", so a start that wrongly runs this test binary with `listen` runs no test.

use super::toast_tests::{Answer, get, isolated_in, post, send};
use chrono::{Duration as Span, Local, NaiveDateTime};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use topcoat::router::{Method, StatusCode};

const ORIGIN: &str = "http://127.0.0.1:3000";

/// The scratch transcripts folder (in the child).
pub(super) fn transcripts() -> PathBuf {
    iter_core::config::config()
        .transcripts_dir()
        .expect("a transcripts folder")
}

/// Writes a transcript in the R4 format: `<dir>/<YYYY-MM-DD>/<name>.md` begun at `start`, with
/// `session` under the heading and `lines` as `(seconds after start, who, text)`, `who` being
/// `user` or `iter`.
pub(super) fn transcript(
    dir: &Path,
    start: NaiveDateTime,
    name: &str,
    session: Option<&str>,
    lines: &[(i64, &str, &str)],
) -> PathBuf {
    let day = dir.join(start.format("%Y-%m-%d").to_string());
    std::fs::create_dir_all(&day).expect("day folder");
    let mut text = format!("# {}\n\n", start.format("%Y-%m-%d %H:%M"));
    if let Some(id) = session {
        text.push_str(&format!("<!-- session: {id} -->\n\n"));
    }
    for (after, who, words) in lines {
        let at = (start + Span::seconds(*after)).format("%H:%M:%S");
        match *who {
            "iter" => text.push_str(&format!("- {at} **iter:** {words}\n")),
            _ => text.push_str(&format!("- {at} {words}\n")),
        }
    }
    let path = day.join(format!("{name}.md"));
    std::fs::write(&path, text).expect("transcript written");
    path
}

fn json(answer: &Answer) -> serde_json::Value {
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert!(
        answer
            .header("content-type")
            .is_some_and(|t| t.starts_with("application/json")),
        "JSON: {:?}",
        answer.header("content-type")
    );
    serde_json::from_str(&answer.body).unwrap_or_else(|e| panic!("{e}: {}", answer.body))
}

/// The ids of a history page's conversations, and its cursor.
fn page(path: &str) -> (Vec<String>, Option<String>) {
    let value = json(&get(path));
    let ids = value["conversations"]
        .as_array()
        .unwrap_or_else(|| panic!("conversations: {value}"))
        .iter()
        .map(|c| c["id"].as_str().expect("an id").to_string())
        .collect();
    (ids, value["before"].as_str().map(String::from))
}

/// `%`-encodes a cursor for a query.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Waits up to `limit` for `done`, every 50 ms.
fn wait_for(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < limit, "waited {limit:?} for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// A POST from the panel's script on `/settings` (`fetch`, same origin).
fn fetch_post(path: &str, body: &str) -> Answer {
    post(path, body, "cors", Some("http://127.0.0.1:3000/settings"))
}

/// The opening tag of the element whose attributes hold `marker`.
pub(super) fn tag_with<'a>(html: &'a str, marker: &str) -> &'a str {
    let at = html
        .find(marker)
        .unwrap_or_else(|| panic!("{marker} in the page"));
    let open = html[..at].rfind('<').expect("inside a tag");
    let close = at + html[at..].find('>').expect("a closed tag");
    &html[open..=close]
}

#[cfg(unix)]
fn executable(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
    std::fs::write(path, text).expect("script written");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

// ---- R1: the button --------------------------------------------------------------------------

/// R1: every framed page has the voice button (`id="voice"`) outside `<main>` (so a live swap
/// never replaces it), with the three features of the pie (History, Send, Talk); without a script
/// the button is a link to `/voice`. The page loads `/voice.js`, which is served, and the
/// stylesheet has the button's rules. Fails today: no button, no script.
#[test]
fn every_page_has_the_voice_button_outside_main() {
    if isolated_in(
        module_path!(),
        "every_page_has_the_voice_button_outside_main",
        None,
    ) {
        return;
    }
    for path in ["/", "/settings", "/agents", "/boards"] {
        let page = get(path);
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
        let frame = page.outside_main();
        let open = page.body.find("<main").expect("main");
        let close = page.body.find("</main>").expect("main");
        let at = page
            .body
            .find(r#"id="voice""#)
            .unwrap_or_else(|| panic!("{path}: no voice button"));
        assert!(
            at < open || at > close,
            "{path}: the button is inside <main>"
        );
        for marker in [
            r#"href="/voice""#,
            r#"data-voice-feature="history""#,
            r#"data-voice-feature="send""#,
            r#"data-voice-feature="talk""#,
            r#"id="voice-panel""#,
        ] {
            assert!(frame.contains(marker), "{path}: {marker} outside <main>");
        }
        assert!(
            page.body.contains(r#"<script src="/voice.js""#),
            "{path}: loads voice.js"
        );
        let panel = tag_with(&page.body, r#"id="voice-panel""#);
        assert!(
            !panel.starts_with("<dialog"),
            "the panel is not a <dialog> (not modal): {panel}"
        );
        assert!(panel.contains("hidden"), "the panel starts closed: {panel}");
    }
    let script = get("/voice.js");
    assert_eq!(script.status, StatusCode::OK);
    assert!(
        script
            .header("content-type")
            .is_some_and(|t| t.starts_with("text/javascript"))
    );
    let css = get("/style.css").body;
    assert!(css.contains(".voice"), "the stylesheet has the button");
}

/// R1: when a pop-up covers the page the voice button is `inert` like the rest of the frame
/// (`frame.rs` already makes the bar and `<main>` inert). Fails today: no button.
#[test]
fn the_voice_button_is_inert_under_a_dialog() {
    if isolated_in(
        module_path!(),
        "the_voice_button_is_inert_under_a_dialog",
        None,
    ) {
        return;
    }
    let db = iter_core::db::Db::open(
        iter_core::config::config()
            .db_path()
            .expect("a scratch database path"),
    )
    .expect("opens");
    let project = iter_core::fixtures::add_project(&db, "app");
    iter_core::fixtures::add_task(&db, project, "Fix it");
    drop(db);
    let covered = get("/task/1?tab=notes&new=note");
    assert_eq!(covered.status, StatusCode::OK, "{}", covered.body);
    assert!(
        covered.body.contains(r#"id="note-title""#),
        "the pop-up is open"
    );
    let tag = tag_with(&covered.body, r#"id="voice""#);
    assert!(
        tag.contains("inert"),
        "the button is inert under the pop-up: {tag}"
    );

    let plain = get("/task/1?tab=notes");
    let tag = tag_with(&plain.body, r#"id="voice""#);
    assert!(!tag.contains("inert"), "no pop-up, not inert: {tag}");
}

// ---- R5: the history -------------------------------------------------------------------------

/// R5: `GET /voice/history` gives the conversations newest first (by day, minute, then the later
/// file of the same minute), both sides of each, a page at a time: `before` is the cursor of the
/// next older page (`?before=<cursor>`), `null` on the last. Fails today: no route.
#[test]
fn the_history_is_newest_first_a_page_at_a_time() {
    if isolated_in(
        module_path!(),
        "the_history_is_newest_first_a_page_at_a_time",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let mut written = Vec::new();
    for n in 0..30u32 {
        let start = (day + Span::days(i64::from(n / 6)))
            .and_hms_opt(8 + n % 6, 0, 0)
            .unwrap();
        let name = start.format("%H%M").to_string();
        transcript(
            &dir,
            start,
            &name,
            Some("s"),
            &[(0, "user", "words"), (3, "iter", "reply")],
        );
        written.push(format!("{}/{name}", start.format("%Y-%m-%d")));
    }
    // a second conversation in the last minute: newer than the plain file of that minute
    let last = written.last().unwrap().clone();
    let (folder, minute) = last.split_once('/').unwrap();
    let start =
        NaiveDateTime::parse_from_str(&format!("{folder} {minute}"), "%Y-%m-%d %H%M").unwrap();
    transcript(
        &dir,
        start,
        &format!("{minute}-2"),
        None,
        &[(40, "user", "again")],
    );
    written.push(format!("{last}-2"));
    std::fs::write(dir.join("listen.log"), "not a transcript").unwrap();

    let mut seen = Vec::new();
    let (first, mut cursor) = page("/voice/history");
    assert!(
        !first.is_empty() && first.len() < written.len(),
        "a first page, not all {} at once: {first:?}",
        written.len()
    );
    seen.extend(first);
    while let Some(c) = cursor {
        let (ids, next) = page(&format!("/voice/history?before={}", encode(&c)));
        assert!(!ids.is_empty(), "a cursor to an empty page");
        seen.extend(ids);
        cursor = next;
        assert!(seen.len() <= written.len(), "pages repeat: {seen:?}");
    }
    let mut newest_first = written.clone();
    newest_first.reverse();
    assert_eq!(seen, newest_first);

    let value = json(&get("/voice/history"));
    let top = &value["conversations"][0];
    assert_eq!(top["id"], last.clone() + "-2");
    let older = &value["conversations"][1];
    assert_eq!(older["session"], "s");
    let lines = older["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), 2, "{older}");
    assert_eq!(lines[0]["who"], "user");
    assert_eq!(lines[0]["text"], "words");
    assert_eq!(lines[0]["at"], "13:00:00");
    assert_eq!(lines[1]["who"], "iter");
    assert_eq!(lines[1]["text"], "reply");
}

/// R5: no transcripts yet: an empty history, not an error.
#[test]
fn an_empty_history_is_no_error() {
    if isolated_in(module_path!(), "an_empty_history_is_no_error", None) {
        return;
    }
    let (ids, before) = page("/voice/history");
    assert!(ids.is_empty());
    assert_eq!(before, None);
}

/// R5: `/voice` works without JavaScript: since task 358 it sends to the chat (`/`), which shows
/// the history (the newest day's conversations, oldest first, both sides in order; other days
/// are a link away, `chat_tests`) and the Send form (`POST /voice/send`, field `text`).
#[test]
fn the_voice_page_shows_the_history_and_a_send_form() {
    if isolated_in(
        module_path!(),
        "the_voice_page_shows_the_history_and_a_send_form",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 2).unwrap();
    for n in 0..40u32 {
        let start = day.and_hms_opt(n / 4, (n % 4) * 15, 0).unwrap();
        let name = start.format("%H%M").to_string();
        transcript(
            &dir,
            start,
            &name,
            None,
            &[
                (0, "user", &format!("words {n:02}")),
                (2, "iter", &format!("reply {n:02}")),
            ],
        );
    }
    let voice = get("/voice");
    assert_eq!(voice.status, StatusCode::SEE_OTHER, "{}", voice.body);
    assert_eq!(voice.header("location"), Some("/"));
    let page = get("/");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let open = page.body.find("<main").expect("main");
    let main = &page.body[open..page.body.find("</main>").expect("main")];
    let newest = main.find("words 39").expect("the newest conversation");
    let reply = main.find("reply 39").expect("its reply");
    let older = main.find("words 38").expect("the one before");
    let older_reply = main.find("reply 38").expect("its reply");
    assert!(older < newest, "oldest first, as a chat reads");
    assert!(
        older < older_reply && older_reply < newest && newest < reply,
        "both sides, in order"
    );
    assert!(main.contains("words 00"), "the whole day");
    let form = tag_with(main, r#"action="/voice/send""#);
    assert!(form.contains(r#"method="post""#), "{form}");
    assert!(main.contains(r#"name="text""#), "the text field");
}

// ---- R9: send --------------------------------------------------------------------------------

/// R9: a typed turn from another site is refused before anything is written (`local_only`).
/// Passes today (the guard refuses every cross-site POST); kept so the route never loosens it.
#[test]
fn a_cross_site_send_is_refused() {
    if isolated_in(module_path!(), "a_cross_site_send_is_refused", None) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    let answer = send(
        Method::POST,
        "/voice/send",
        &[
            ("host", "127.0.0.1:3000"),
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "cross-site"),
            ("sec-fetch-mode", "cors"),
            ("content-type", "application/x-www-form-urlencoded"),
        ],
        "text=delete+everything",
    );
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert!(
        std::fs::read_dir(dir.join("inbox")).map_or(true, |mut d| d.next().is_none()),
        "nothing reached the inbox"
    );
}

/// R9: while `iter listen` runs (a pid file whose process is alive: this one), a typed turn goes
/// to the inbox for the loop to answer, and the request returns at once with a success; the
/// server writes no transcript itself. A blank turn is refused. Fails today: no route.
#[test]
fn a_send_while_talk_runs_goes_to_the_inbox() {
    if isolated_in(
        module_path!(),
        "a_send_while_talk_runs_goes_to_the_inbox",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();

    let answer = fetch_post("/voice/send", "text=Remember+the+milk.");
    assert!(
        answer.status.is_success(),
        "{} {}",
        answer.status,
        answer.body
    );
    let files: Vec<PathBuf> = std::fs::read_dir(dir.join("inbox"))
        .expect("the inbox")
        .map(|e| e.expect("entry").path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(read(&files[0]).trim(), "Remember the milk.");
    let days = std::fs::read_dir(&dir)
        .unwrap()
        .filter(|e| {
            e.as_ref().unwrap().path().is_dir() && e.as_ref().unwrap().file_name() != "inbox"
        })
        .count();
    assert_eq!(days, 0, "the loop writes the transcript, not the server");

    let blank = fetch_post("/voice/send", "text=+++");
    assert_eq!(blank.status, StatusCode::BAD_REQUEST, "{}", blank.body);
}

/// R9 without JavaScript: a Send form posts as a navigation and comes back (303) to the chat,
/// `/`, where the turn shows (task 358; it came back to `/voice` before, which now sends there
/// too). Also from an old `/voice` tab.
#[test]
fn a_send_from_the_voice_page_comes_back_to_the_chat() {
    if isolated_in(
        module_path!(),
        "a_send_from_the_voice_page_comes_back_to_the_chat",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    let answer = post(
        "/voice/send",
        "text=Hello.",
        "navigate",
        Some(&format!("{ORIGIN}/voice")),
    );
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_eq!(answer.header("location"), Some("/"));
}

/// Installs a stand-in `claude` first on `PATH` (it sleeps `think` seconds, logs its arguments
/// to `<home>/claude.log` and answers `Noted.` in the session it was given) and the `voice`
/// instruction in the scratch config folder. Returns the log.
#[cfg(unix)]
fn fake_claude(think: &str) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
    let bin = home.join("bin");
    let log = home.join("claude.log");
    executable(
        &bin.join("claude"),
        &format!(
            "#!/bin/sh\n\
             id=''\nprev=''\n\
             for a in \"$@\"; do\n\
               if [ \"$prev\" = --session-id ] || [ \"$prev\" = --resume ]; then id=\"$a\"; fi\n\
               prev=\"$a\"\n\
             done\n\
             echo \"ARGS: $*\" >> '{log}'\n\
             cat >> '{log}'\n\
             sleep {think}\n\
             printf '{{\"type\":\"result\",\"is_error\":false,\"result\":\"Noted.\",\"session_id\":\"%s\"}}\\n' \"$id\"\n",
            log = log.display()
        ),
    );
    let path = std::env::var("PATH").unwrap_or_default();
    // SAFETY: the child runs this one test on one thread, before the server starts any.
    unsafe { std::env::set_var("PATH", format!("{}:{path}", bin.display())) };
    let instructions = iter_core::config::config_dir()
        .expect("the config folder")
        .join("instructions");
    std::fs::create_dir_all(&instructions).unwrap();
    std::fs::write(instructions.join("voice.md"), "YOU ARE THE VOICE.\n").unwrap();
    log
}

/// The newest transcript file under `dir`, if any.
fn newest_transcript(dir: &Path) -> Option<PathBuf> {
    let mut files = Vec::new();
    for day in std::fs::read_dir(dir).ok()?.flatten() {
        if day.path().is_dir() && day.file_name() != "inbox" {
            for f in std::fs::read_dir(day.path()).ok()?.flatten() {
                files.push(f.path());
            }
        }
    }
    files.sort();
    files.pop()
}

/// R9 and R10: with `iter listen` off, a typed turn is asked of the same voice agent in the
/// background: the request returns before `claude` answered, `/voice/now` says it is thinking
/// meanwhile, then the transcript holds the user's line and the reply and `/voice/now` shows them.
/// Fails today: no route.
#[cfg(unix)]
#[test]
fn a_send_with_talk_off_asks_the_agent_in_the_background() {
    if isolated_in(
        module_path!(),
        "a_send_with_talk_off_asks_the_agent_in_the_background",
        None,
    ) {
        return;
    }
    let log = fake_claude("3");
    let dir = transcripts();
    let started = Instant::now();
    let answer = fetch_post("/voice/send", "text=What+are+my+tasks%3F");
    assert!(
        answer.status.is_success(),
        "{} {}",
        answer.status,
        answer.body
    );
    assert!(
        started.elapsed() < Duration::from_millis(1500),
        "the request waited for claude ({:?})",
        started.elapsed()
    );
    // claude thinks 3 s: meanwhile the open conversation holds the typed line, and a reply is due
    let mut last = serde_json::Value::Null;
    wait_for(
        "the typed line while thinking",
        Duration::from_millis(2500),
        || {
            last = json(&get("/voice/now"));
            last["thinking"] == true
                && last["conversation"]["lines"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|l| l["text"] == "What are my tasks?"))
        },
    );
    assert_eq!(last["listening"], false, "{last}");

    wait_for(
        "the reply in the transcript",
        Duration::from_secs(15),
        || newest_transcript(&dir).is_some_and(|p| read(&p).contains("**iter:** Noted.")),
    );
    let text = read(&newest_transcript(&dir).unwrap());
    assert!(text.contains(" What are my tasks?\n"), "{text}");
    assert!(text.contains("<!-- session: "), "{text}");
    assert!(
        read(&log).contains("YOU ARE THE VOICE."),
        "the instruction went first"
    );
    let now = json(&get("/voice/now"));
    assert_eq!(now["thinking"], false, "{now}");
    let lines = now["conversation"]["lines"].as_array().expect("lines");
    assert_eq!(lines.last().unwrap()["who"], "iter", "{now}");
    assert_eq!(lines.last().unwrap()["text"], "Noted.", "{now}");
}

/// R9: with `iter listen` off, a typed turn within ten minutes of the last line of a conversation
/// that has a session resumes that session (`--resume`) and is written in the same file.
#[cfg(unix)]
#[test]
fn a_send_with_talk_off_resumes_a_recent_conversation() {
    if isolated_in(
        module_path!(),
        "a_send_with_talk_off_resumes_a_recent_conversation",
        None,
    ) {
        return;
    }
    let log = fake_claude("0");
    let dir = transcripts();
    let start = Local::now().naive_local() - Span::minutes(3);
    let file = transcript(
        &dir,
        start,
        &start.format("%H%M").to_string(),
        Some("sess-42"),
        &[(0, "user", "Hello."), (2, "iter", "Hi.")],
    );
    let answer = fetch_post("/voice/send", "text=And+then%3F");
    assert!(
        answer.status.is_success(),
        "{} {}",
        answer.status,
        answer.body
    );
    wait_for("the reply", Duration::from_secs(15), || {
        read(&file).matches("**iter:**").count() == 2
    });
    assert!(read(&log).contains("--resume sess-42"), "{}", read(&log));
    assert!(read(&file).contains(" And then?\n"), "{}", read(&file));
}

// ---- R10: talk ---------------------------------------------------------------------------------

/// A stand-in for `iter listen`: writes its pid to `<transcripts>/listen.pid` as the real one
/// does, says `started` on standard output (the server sends it to `listen.log`), and on SIGINT
/// writes `INT` to `<home>/marker`, removes the pid file and exits. It gives up after 60 s.
#[cfg(unix)]
fn fake_loop(transcripts: &Path) -> (PathBuf, PathBuf) {
    let home = PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
    let program = home.join("bin/fake-loop");
    let marker = home.join("marker");
    let pid = transcripts.join("listen.pid");
    executable(
        &program,
        &format!(
            "#!/bin/sh\n\
             trap 'echo INT >> \"{marker}\"; rm -f \"{pid}\"; exit 0' INT\n\
             mkdir -p '{dir}'\n\
             echo $$ > '{pid}'\n\
             echo \"ARGS: $*\" >> '{marker}'\n\
             echo started\n\
             i=0\n\
             while [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\n\
             rm -f '{pid}'\n",
            dir = transcripts.display(),
            pid = pid.display(),
            marker = marker.display(),
        ),
    );
    // SAFETY: the child runs this one test on one thread, before the server starts any.
    unsafe { std::env::set_var("ITER_LISTEN_PROGRAM", &program) };
    (marker, pid)
}

/// R10: `POST /voice/listen/start` starts the loop detached and returns at once (its output goes
/// to `<transcripts>/listen.log`); `/voice/now` then says it is listening; a second start while
/// it runs starts nothing; `POST /voice/listen/stop` sends it SIGINT, so it closes the
/// conversation politely, and `/voice/now` says it is not listening. Fails today: no routes.
#[cfg(unix)]
#[test]
fn talk_starts_and_stops_the_voice_loop() {
    if isolated_in(module_path!(), "talk_starts_and_stops_the_voice_loop", None) {
        return;
    }
    let dir = transcripts();
    let (marker, pid) = fake_loop(&dir);
    assert_eq!(json(&get("/voice/now"))["listening"], false);

    let started = Instant::now();
    let answer = fetch_post("/voice/listen/start", "");
    assert!(
        answer.status.is_success(),
        "{} {}",
        answer.status,
        answer.body
    );
    assert!(started.elapsed() < Duration::from_secs(2), "start waited");
    wait_for("the loop's pid file", Duration::from_secs(10), || {
        pid.exists()
    });
    wait_for(
        "the loop's output in listen.log",
        Duration::from_secs(10),
        || read(&dir.join("listen.log")).contains("started"),
    );
    assert_eq!(json(&get("/voice/now"))["listening"], true);

    let again = fetch_post("/voice/listen/start", "");
    assert!(
        !again.status.is_server_error(),
        "{} {}",
        again.status,
        again.body
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        read(&marker).matches("ARGS:").count(),
        1,
        "a second loop was started: {}",
        read(&marker)
    );

    let stop = fetch_post("/voice/listen/stop", "");
    assert!(stop.status.is_success(), "{} {}", stop.status, stop.body);
    wait_for("SIGINT reaching the loop", Duration::from_secs(10), || {
        read(&marker).contains("INT")
    });
    wait_for("the pid file gone", Duration::from_secs(10), || {
        !pid.exists()
    });
    assert_eq!(json(&get("/voice/now"))["listening"], false);
}

/// R10: a stop with no loop running is no error and sends nothing to anyone (a stale pid file
/// of a dead process is not signalled).
#[cfg(unix)]
#[test]
fn a_stop_with_nothing_running_is_harmless() {
    if isolated_in(
        module_path!(),
        "a_stop_with_nothing_running_is_harmless",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    std::fs::write(dir.join("listen.pid"), dead.to_string()).unwrap();
    let stop = fetch_post("/voice/listen/stop", "");
    assert!(
        !stop.status.is_server_error(),
        "{} {}",
        stop.status,
        stop.body
    );
    assert_eq!(json(&get("/voice/now"))["listening"], false);
}

/// R10: `/voice/now` while the loop runs: listening, the open conversation (the newest, its last
/// line within ten minutes) with both sides, "thinking" while its last line is the user's (a
/// reply is due); a conversation older than ten minutes is not open. The last line of
/// `listen.log` is given (an iter built without `voice` says so there). Fails today: no route.
#[test]
fn now_shows_the_open_conversation_and_the_log() {
    if isolated_in(
        module_path!(),
        "now_shows_the_open_conversation_and_the_log",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    std::fs::write(
        dir.join("listen.log"),
        "loading whisper...\nerror: this iter was built without the voice feature\n\n",
    )
    .unwrap();

    let old = Local::now().naive_local() - Span::hours(2);
    transcript(
        &dir,
        old,
        &old.format("%H%M").to_string(),
        Some("a"),
        &[(0, "user", "Old.")],
    );
    let now = json(&get("/voice/now"));
    assert_eq!(now["listening"], true, "{now}");
    assert!(
        now["conversation"].is_null(),
        "an old conversation is not open: {now}"
    );
    assert_eq!(now["thinking"], false, "{now}");
    assert_eq!(
        now["log"], "error: this iter was built without the voice feature",
        "{now}"
    );

    let start = Local::now().naive_local() - Span::minutes(1);
    let file = transcript(
        &dir,
        start,
        &start.format("%H%M").to_string(),
        Some("b"),
        &[
            (0, "user", "List my tasks."),
            (5, "iter", "Three."),
            (20, "user", "And the web?"),
        ],
    );
    let now = json(&get("/voice/now"));
    let lines = now["conversation"]["lines"]
        .as_array()
        .unwrap_or_else(|| panic!("{now}"));
    assert_eq!(lines.len(), 3, "{now}");
    assert_eq!(lines[1]["who"], "iter");
    assert_eq!(now["thinking"], true, "the last line is the user's: {now}");

    std::fs::write(
        &file,
        read(&file)
            + &format!(
                "- {} **iter:** Two.\n",
                (start + Span::seconds(25)).format("%H:%M:%S")
            ),
    )
    .unwrap();
    let now = json(&get("/voice/now"));
    assert_eq!(now["thinking"], false, "answered: {now}");
}

// ---- round 2: R12, R13 -------------------------------------------------------------------------

/// R12 (round 2): the voice button is a link with an icon, and Safari and Firefox drag a link
/// natively on a press-and-move, cancelling the pointer before the drag-to-pick release. The
/// link and its icon say `draggable="false"`. Fails today: neither does.
#[test]
fn the_voice_button_is_not_dragged_as_a_link() {
    if isolated_in(
        module_path!(),
        "the_voice_button_is_not_dragged_as_a_link",
        None,
    ) {
        return;
    }
    let page = get("/");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let link = tag_with(&page.body, r#"id="voice-button""#);
    assert!(
        link.contains(r#"draggable="false""#),
        "the link drags: {link}"
    );
    let at = page.body.find(r#"id="voice-button""#).expect("the button");
    let inside = &page.body[at..at + page.body[at..].find("</a>").expect("the link closes")];
    let svg = inside.find("<svg").expect("the button's icon");
    let icon = &inside[svg..=svg + inside[svg..].find('>').expect("a closed tag")];
    assert!(
        icon.contains(r#"draggable="false""#),
        "the icon drags: {icon}"
    );
}

/// A stand-in for `iter listen` still loading its models: it says `ARGS` in `<home>/marker` at
/// once and writes no pid file for its first 5 s; on SIGINT it writes `INT` there and exits.
/// It gives up after 60 s.
#[cfg(unix)]
fn slow_loop(transcripts: &Path) -> (PathBuf, PathBuf) {
    let home = PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
    let program = home.join("bin/slow-loop");
    let marker = home.join("marker");
    let pid = transcripts.join("listen.pid");
    executable(
        &program,
        &format!(
            "#!/bin/sh\n\
             trap 'echo INT >> \"{marker}\"; rm -f \"{pid}\"; exit 130' INT\n\
             echo \"ARGS: $*\" >> '{marker}'\n\
             echo 'loading whisper...'\n\
             i=0\n\
             while [ $i -lt 50 ]; do sleep 0.1; i=$((i+1)); done\n\
             echo $$ > '{pid}'\n\
             while [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\n\
             rm -f '{pid}'\n",
            pid = pid.display(),
            marker = marker.display(),
        ),
    );
    // SAFETY: the child runs this one test on one thread, before the server starts any.
    unsafe { std::env::set_var("ITER_LISTEN_PROGRAM", &program) };
    (marker, pid)
}

/// R13 (round 2): a Stop pressed while the loop is still loading (it has not written its pid file
/// yet) stops it: the server remembers the child it started and sends it SIGINT. Fails today:
/// the stop only reads `listen.pid`, so the loop goes on loading and starts listening.
#[cfg(unix)]
#[test]
fn a_stop_while_talk_is_loading_stops_it() {
    if isolated_in(
        module_path!(),
        "a_stop_while_talk_is_loading_stops_it",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    let (marker, pid) = slow_loop(&dir);
    let answer = fetch_post("/voice/listen/start", "");
    assert!(
        answer.status.is_success(),
        "{} {}",
        answer.status,
        answer.body
    );
    wait_for("the loop started", Duration::from_secs(5), || {
        read(&marker).contains("ARGS:")
    });
    assert!(!pid.exists(), "the stand-in wrote its pid file early");

    let stop = fetch_post("/voice/listen/stop", "");
    assert!(stop.status.is_success(), "{} {}", stop.status, stop.body);
    wait_for(
        "SIGINT reaching the loading loop",
        Duration::from_secs(3),
        || read(&marker).contains("INT"),
    );
    std::thread::sleep(Duration::from_secs(3));
    assert!(!pid.exists(), "the loop went on and listens");
    assert_eq!(json(&get("/voice/now"))["listening"], false);
    // stopped, a new start starts again
    let again = fetch_post("/voice/listen/start", "");
    assert!(again.status.is_success(), "{} {}", again.status, again.body);
    wait_for("a second loop", Duration::from_secs(5), || {
        read(&marker).matches("ARGS:").count() == 2
    });
    let _ = fetch_post("/voice/listen/stop", "");
}

/// R13 (round 2): a `listen.pid` whose process is gone (a loop killed before it could remove it)
/// is reported by `/voice/now` as a loop that exited, with the log's last line, and the stale file
/// is removed. Fails today: the panel says "Not listening" and nothing more, and the file stays.
#[cfg(unix)]
#[test]
fn now_reports_a_loop_that_died_and_clears_its_pid_file() {
    if isolated_in(
        module_path!(),
        "now_reports_a_loop_that_died_and_clears_its_pid_file",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    std::fs::write(dir.join("listen.pid"), format!("{dead}\n")).unwrap();
    std::fs::write(dir.join("listen.log"), "loading whisper...\n").unwrap();

    let answer = get("/voice/now");
    let now = json(&answer);
    assert_eq!(now["listening"], false, "{now}");
    assert_eq!(now["log"], "loading whisper...", "{now}");
    assert!(
        answer.body.to_lowercase().contains("exited"),
        "the loop is said to have exited: {now}"
    );
    assert!(!dir.join("listen.pid").exists(), "the stale pid file stays");
}
