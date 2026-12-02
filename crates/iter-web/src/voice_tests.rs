//! Task 351 changes the button's markup (chat/talk/open, a badge, the chat layer), makes `/voice`
//! a full chat page (R7) without the bottom chat (R12), and adds `activity` and `waiting` to
//! `/voice/now` (R8).
//!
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

/// Task 358: writes a conversation today and gives the URL of today's chat page,
/// `/chat/<today>` (the chat page is `/` and every day's page).
fn today_page() -> String {
    let today = Local::now().date_naive();
    transcript(
        &transcripts(),
        today.and_hms_opt(9, 5, 0).expect("a time"),
        "0905",
        None,
        &[(0, "user", "Good morning"), (3, "iter", "Morning")],
    );
    format!("/chat/{}", today.format("%Y-%m-%d"))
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
/// never replaces it); without a script the button is a link to `/voice`. The page loads
/// `/voice.js`, which is served, and the stylesheet has the button's rules. Task 351 (R1, R4, R10,
/// R11): the pie's dots are chat, talk and open; the button holds a `.voice-badge`; the chat
/// (`#voice-chat`, not a `<dialog>`, closed at load) has its list, composer (posting to
/// `/voice/send`, its field with no `name`), talk status and close control; 347's
/// History/Send dots, panel and tabs are gone. Round 3 (R23) adapted it: the collapse (−) control
/// is gone too (a click outside the chat collapses it), the close (×) stays. Fails today: the
/// collapse control is still rendered. Round 8 (R61) adapted it: the talk status is gone too (no
/// `data-voice-status`: the button's icon tells the state, errors are toasts). Fails today: the
/// status line is still rendered.
#[test]
fn every_page_has_the_voice_button_outside_main() {
    if isolated_in(
        module_path!(),
        "every_page_has_the_voice_button_outside_main",
        None,
    ) {
        return;
    }
    // task 358 (R11): `/` is the chat page, without the bottom chat; the old home is /projects
    for path in ["/projects", "/settings", "/agents", "/boards"] {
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
        // task 358 (R13): without script the button leads to the chat, `/`
        let button = tag_with(&frame, r#"id="voice-button""#);
        assert!(
            button.contains(r#"href="/""#),
            "{path}: the button's no-script link is not the chat, /: {button}"
        );
        for marker in [
            r#"data-voice-feature="chat""#,
            r#"data-voice-feature="talk""#,
            r#"data-voice-feature="open""#,
            r#"id="voice-chat""#,
            "voice-badge",
            "data-voice-list",
            "data-voice-compose",
            "data-voice-close",
        ] {
            assert!(frame.contains(marker), "{path}: {marker} outside <main>");
        }
        for gone in [
            r#"data-voice-feature="history""#,
            r#"data-voice-feature="send""#,
            r#"id="voice-panel""#,
            "data-voice-show",
            "data-voice-collapse",
            "data-voice-status",
        ] {
            assert!(
                !frame.contains(gone),
                "{path}: {gone} is still there (347's markup, the collapse control R23 removed, or the status line R61 removed)"
            );
        }
        assert!(
            page.body.contains(r#"<script src="/voice.js""#),
            "{path}: loads voice.js"
        );
        let chat = tag_with(&page.body, r#"id="voice-chat""#);
        assert!(
            !chat.starts_with("<dialog"),
            "the chat is not a <dialog> (not modal): {chat}"
        );
        assert!(chat.contains("hidden"), "the chat starts closed: {chat}");
        let composer = tag_with(&page.body, "data-voice-compose");
        assert!(
            composer.contains(r#"action="/voice/send""#),
            "the composer posts to /voice/send: {composer}"
        );
        let field = tag_with(&page.body, r#"id="voice-text""#);
        assert!(
            !field.contains("name="),
            "the chat's field has no name (voice.js posts it; a page's own `text` stays the only one): {field}"
        );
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
    // R25 (round 3): the chat is still in the page under the pop-up (the sheet hides it under
    // `.voice[inert]`), so voice.js finds it and keeps its saved state for the next page
    assert!(
        covered.body.contains(r#"id="voice-chat""#),
        "the chat is not rendered under the pop-up"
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

/// The classes of the element that holds `text` (the nearest opening tag before it).
fn classes_around(html: &str, text: &str) -> String {
    let at = html
        .find(text)
        .unwrap_or_else(|| panic!("{text} in the page"));
    let open = html[..at].rfind('<').expect("inside an element");
    let tag = &html[open..at];
    tag.split("class=\"")
        .nth(1)
        .and_then(|c| c.split('"').next())
        .unwrap_or("")
        .to_string()
}

/// Writes forty conversations on 2026-11-02, `words NN` and `reply NN` each, NN = 00..39 in
/// time order.
fn forty_conversations() {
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
}

/// R7 (351; replaces 347's history-first `/voice` page test): the chat page is a full chat
/// without script: the agent's lines are `.voice-bubble.iter` and the user's `.voice-bubble.user`;
/// the newest conversation is at the bottom and each one reads oldest to newest; the composer (a
/// `POST /voice/send` form with its `text` field) comes after the conversations.
///
/// Task 358 (R11): the chat page is `/`, the newest day, and a day is one page: all forty
/// conversations of the day show, with no link to an older page (351's Older/Newer paging, and
/// its `the_older_voice_page_links_to_the_newer_one`, gave way to the days; chat_tests'
/// `only_the_newest_day_goes_on_live` keeps what the older page's mark guarded). Fails at
/// fe77535: `/` is not 351's page (no `.voice-bubble`).
#[test]
fn the_voice_page_is_a_full_chat_newest_at_the_bottom() {
    if isolated_in(
        module_path!(),
        "the_voice_page_is_a_full_chat_newest_at_the_bottom",
        None,
    ) {
        return;
    }
    forty_conversations();
    let page = get("/");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let open = page.body.find("<main").expect("main");
    let main = &page.body[open..page.body.find("</main>").expect("main")];
    let newest = main.find("words 39").expect("the newest conversation");
    let reply = main.find("reply 39").expect("its reply");
    let before = main.find("words 38").expect("the one before");
    assert!(before < newest, "the newest conversation is at the bottom");
    assert!(newest < reply, "a conversation reads oldest to newest");
    assert!(main.contains("words 00"), "the whole day, all forty");
    for (text, who) in [("reply 39", "iter"), ("words 39", "user")] {
        let classes = classes_around(main, text);
        let classes: Vec<&str> = classes.split_whitespace().collect();
        assert!(
            classes.contains(&"voice-bubble") && classes.contains(&who),
            "{text} is not in a .voice-bubble.{who}: {classes:?}"
        );
    }
    assert!(
        !main.contains(r#"href="/voice?before="#) && !main.contains("data-voice-older"),
        "no link to an older page: the days replace it"
    );
    let form = main.find(r#"action="/voice/send""#).expect("the composer");
    assert!(form > reply, "the composer comes after the conversations");
    let tag = tag_with(main, r#"action="/voice/send""#);
    assert!(tag.contains(r#"method="post""#), "{tag}");
    assert!(
        main[form..].contains(r#"name="text""#),
        "the no-script composer has its text field"
    );
}

/// R12: the chat page is the chat, so it does not carry the bottom chat layer (`#voice-chat`),
/// while every other page does. Task 358 (R11): the chat page is `/` and each day's
/// `/chat/<day>`. Fails at fe77535: `/` carries the bottom chat.
#[test]
fn the_voice_page_has_no_bottom_chat() {
    if isolated_in(module_path!(), "the_voice_page_has_no_bottom_chat", None) {
        return;
    }
    for path in ["/".to_string(), today_page()] {
        let voice = get(&path);
        assert_eq!(voice.status, StatusCode::OK, "{path}: {}", voice.body);
        assert!(
            !voice.body.contains(r#"id="voice-chat""#),
            "{path} carries the bottom chat too"
        );
    }
    let other = get("/settings");
    assert!(
        other.body.contains(r#"id="voice-chat""#),
        "/settings has no bottom chat"
    );
}

/// The text of the element whose opening tag holds `marker`, up to its closing tag (same-name
/// tags counted, so nested ones do not end it).
pub(super) fn element_with<'a>(html: &'a str, marker: &str) -> &'a str {
    let tag = tag_with(html, marker);
    let start = html.find(tag).expect("the tag");
    let name: String = tag[1..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut depth = 0;
    let mut at = start;
    loop {
        let next_open = html[at + 1..].find(&open).map(|i| at + 1 + i);
        let next_close = html[at..]
            .find(&close)
            .map(|i| at + i)
            .unwrap_or_else(|| panic!("<{name}> with {marker} is never closed"));
        match next_open {
            Some(o) if o < next_close => {
                depth += 1;
                at = o;
            }
            _ => {
                if depth == 0 {
                    return &html[start..next_close + close.len()];
                }
                depth -= 1;
                at = next_close + 1;
            }
        }
    }
}

/// R13, R16 (round 2): the chat has an opaque core (`class="voice-core"`) inside `#voice-chat`
/// that holds the list, the composer and the talk status, so it is white behind all of them and
/// takes the wheel between the bubbles. Fails today: there is no core.
#[test]
fn the_chat_core_holds_the_list_the_composer_and_the_status() {
    if isolated_in(
        module_path!(),
        "the_chat_core_holds_the_list_the_composer_and_the_status",
        None,
    ) {
        return;
    }
    let page = get("/settings");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let chat = element_with(&page.body, r#"id="voice-chat""#);
    assert!(
        chat.contains("voice-core"),
        "#voice-chat has no .voice-core: {chat}"
    );
    let core = element_with(chat, "voice-core");
    // round 8 (R61): no status line any more (`every_page_has_the_voice_button_outside_main`)
    for marker in ["data-voice-list", "data-voice-compose"] {
        assert!(
            core.contains(marker),
            "{marker} is outside the core: {core}"
        );
    }
}

/// R14 (round 2): on the chat page nothing of the chat section comes after the sticky composer:
/// it is the last thing of the section, so the scroll that lands on the newest bubble shows the
/// composer. Round 3 (R19) adapted it: its "the footer, if any, comes after the composer" part is
/// replaced by `the_voice_page_has_no_site_footer_and_its_button_stays_below` (no footer at all).
/// Task 358 (R11): the chat page is `/` (the days and the ticks may sit round the section, not
/// after the composer inside it). Fails at fe77535: `/` has no `[data-voice-page]`.
#[test]
fn the_voice_page_ends_with_its_composer() {
    if isolated_in(
        module_path!(),
        "the_voice_page_ends_with_its_composer",
        None,
    ) {
        return;
    }
    let page = get("/");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let section = element_with(&page.body, "data-voice-page");
    let form = element_with(section, "data-voice-page-send");
    let after = section[section.find(form).expect("the form") + form.len()..].trim();
    assert!(
        after.starts_with("</") && after.matches('<').count() == 1,
        "something follows the composer in the chat: {after}"
    );
}

/// R19 (round 3; task 358: the chat page is `/` and `/chat/<day>`, so they take this over from
/// `/voice`; fails at fe77535): `/voice` shows no site footer (only that page: `/settings` keeps it), and its
/// AI button says it is on the chat page (`data-page="voice"` on `#voice`), so the sheet keeps it
/// at the bottom right; elsewhere `#voice` has no `data-page`. Fails today: the root layout adds
/// the footer to every page and the button is the same everywhere.
#[test]
fn the_voice_page_has_no_site_footer_and_its_button_stays_below() {
    if isolated_in(
        module_path!(),
        "the_voice_page_has_no_site_footer_and_its_button_stays_below",
        None,
    ) {
        return;
    }
    // task 358 (R11): the chat page is `/` and each day's page
    for path in ["/".to_string(), today_page()] {
        let voice = get(&path);
        assert_eq!(voice.status, StatusCode::OK, "{path}: {}", voice.body);
        assert!(
            !voice.body.contains(r#"class="site-foot""#),
            "{path} shows the site footer"
        );
        let tag = tag_with(&voice.body, r#"id="voice""#);
        assert!(
            tag.contains(r#"data-page="voice""#),
            "{path}: #voice does not say it is on the chat page: {tag}"
        );
    }
    let other = get("/settings");
    assert!(
        other.body.contains(r#"class="site-foot""#),
        "/settings lost the site footer"
    );
    let tag = tag_with(&other.body, r#"id="voice""#);
    assert!(
        !tag.contains("data-page="),
        "/settings: #voice says it is on another page: {tag}"
    );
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

/// R9 without JavaScript: the Send form on the chat page posts as a navigation and comes back to
/// it (303). Task 358 (R12, R13): the chat page is `/`, so a send from `/voice` (an old tab) comes
/// back to `/` as well. Failed at fe77535, which still asked for `/voice`.
#[test]
fn a_send_from_the_voice_page_comes_back_to_it() {
    if isolated_in(
        module_path!(),
        "a_send_from_the_voice_page_comes_back_to_it",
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
pub(super) fn fake_claude(think: &str) -> PathBuf {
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
pub(super) fn newest_transcript(dir: &Path) -> Option<PathBuf> {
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
/// once and writes no pid file until the test creates `<home>/release` (so a Stop always lands
/// while it loads, however slow the machine); on SIGINT it writes `INT` there and exits.
/// It gives up after about 60 s. Returns the marker, the pid file and the release file.
#[cfg(unix)]
fn slow_loop(transcripts: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let home = PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
    let program = home.join("bin/slow-loop");
    let marker = home.join("marker");
    let release = home.join("release");
    let pid = transcripts.join("listen.pid");
    executable(
        &program,
        &format!(
            "#!/bin/sh\n\
             trap 'echo INT >> \"{marker}\"; rm -f \"{pid}\"; exit 130' INT\n\
             echo \"ARGS: $*\" >> '{marker}'\n\
             echo 'loading whisper...'\n\
             i=0\n\
             while [ ! -e '{release}' ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\n\
             echo $$ > '{pid}'\n\
             while [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\n\
             rm -f '{pid}'\n",
            pid = pid.display(),
            marker = marker.display(),
            release = release.display(),
        ),
    );
    // SAFETY: the child runs this one test on one thread, before the server starts any.
    unsafe { std::env::set_var("ITER_LISTEN_PROGRAM", &program) };
    (marker, pid, release)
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
    let (marker, pid, release) = slow_loop(&dir);
    let answer = fetch_post("/voice/listen/start", "");
    assert!(
        answer.status.is_success(),
        "{} {}",
        answer.status,
        answer.body
    );
    // Generous bounds for what must happen: the first run of a script just written can take
    // seconds on a loaded machine; a bound only has to catch what never happens.
    wait_for("the loop started", Duration::from_secs(30), || {
        read(&marker).contains("ARGS:")
    });
    assert!(!pid.exists(), "the stand-in wrote its pid file early");

    let stop = fetch_post("/voice/listen/stop", "");
    assert!(stop.status.is_success(), "{} {}", stop.status, stop.body);
    wait_for(
        "SIGINT reaching the loading loop",
        Duration::from_secs(30),
        || read(&marker).contains("INT"),
    );
    // the loading would end now: a loop the Stop missed would write its pid file
    std::fs::write(&release, "").unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(!pid.exists(), "the loop went on and listens");
    assert_eq!(json(&get("/voice/now"))["listening"], false);
    // stopped, a new start starts again
    let again = fetch_post("/voice/listen/start", "");
    assert!(again.status.is_success(), "{} {}", again.status, again.body);
    wait_for("a second loop", Duration::from_secs(30), || {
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

// ---- task 351, R8: activity and waiting --------------------------------------------------------

/// R8: at rest (no loop, no typed turn) `/voice/now` says `activity: "idle"` and
/// `waiting: 0`. Fails today: neither field is there.
#[test]
fn now_says_idle_and_nobody_waiting_at_rest() {
    if isolated_in(
        module_path!(),
        "now_says_idle_and_nobody_waiting_at_rest",
        None,
    ) {
        return;
    }
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "idle", "{now}");
    assert_eq!(now["waiting"], 0, "{now}");
}

/// R8: while the loop runs (its pid file names a live process: this one) the activity is what its
/// `<transcripts>/listen.state` says (`listening`, `thinking`, `talking`), and `listening` with no
/// state file; a state file left by a loop that is gone is not believed (`idle`). Fails today: no
/// `activity`.
#[cfg(unix)]
#[test]
fn now_reads_the_activity_from_the_loops_state_file() {
    if isolated_in(
        module_path!(),
        "now_reads_the_activity_from_the_loops_state_file",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "listening", "no state file yet: {now}");
    for state in ["listening", "thinking", "talking"] {
        std::fs::write(dir.join("listen.state"), format!("{state}\n")).unwrap();
        let now = json(&get("/voice/now"));
        assert_eq!(now["activity"], state, "listen.state says {state}: {now}");
    }
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    std::fs::write(dir.join("listen.pid"), dead.to_string()).unwrap();
    std::fs::write(dir.join("listen.state"), "talking\n").unwrap();
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "idle", "the loop is gone: {now}");
}

/// R8: a typed turn in flight (the loop off) is `activity: "thinking"` until the reply is
/// written, then `idle`. Fails today: no `activity`.
#[cfg(unix)]
#[test]
fn now_says_thinking_while_a_typed_turn_is_in_flight() {
    if isolated_in(
        module_path!(),
        "now_says_thinking_while_a_typed_turn_is_in_flight",
        None,
    ) {
        return;
    }
    fake_claude("2");
    let answer = fetch_post("/voice/send", "text=Anything+new%3F");
    assert!(
        answer.status.is_success(),
        "{} {}",
        answer.status,
        answer.body
    );
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "thinking", "{now}");
    wait_for("the reply", Duration::from_secs(15), || {
        json(&get("/voice/now"))["thinking"] == false
    });
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "idle", "answered: {now}");
}

/// R8: `waiting` counts the Awaiting tasks only: tasks whose folders hold the `awaiting` marker
/// but that have no tmux session (no session row, so tmux is never asked) are not waiting, and the
/// count is 0, a number. The count of real Awaiting tasks is checked in iter-core with a fake
/// tmux (`agent::state::awaiting_count`). Fails today: no `waiting`.
#[test]
fn now_counts_no_agent_waiting_without_a_tmux_session() {
    if isolated_in(
        module_path!(),
        "now_counts_no_agent_waiting_without_a_tmux_session",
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
    let project_id = iter_core::fixtures::add_project(&db, "app");
    let project = db
        .get::<iter_core::models::Project>(project_id)
        .expect("reads")
        .expect("the project");
    for name in ["One", "Two"] {
        let id = iter_core::fixtures::add_task(&db, project_id, name);
        let task = db
            .get::<iter_core::models::Task>(id)
            .expect("reads")
            .expect("the task");
        let dir = iter_core::agent::taskdir::of(&db, &project, &task).expect("the folder");
        let home = PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
        assert!(
            dir.root().starts_with(&home),
            "the task folder {} is outside the scratch home",
            dir.root().display()
        );
        dir.ensure().expect("made");
        std::fs::write(dir.root().join("awaiting"), "").expect("the marker");
    }
    drop(db);
    let now = json(&get("/voice/now"));
    assert_eq!(now["waiting"], 0, "{now}");
}

// ---- round 3, second part: icons by role, one composer, maximize, pause (R27-R30, R32) ---------

/// The icons' source: the role constants (`ICON_IDLE`, ...) are read from it as text, so a test
/// names a role, never an SVG path, and the crate's tests compile before the constants exist. The
/// icon review (sketch `icons`) may change which Lucide icon a role is; it changes a constant.
const ICONS: &str = include_str!("ui/icons.rs");

/// The SVG of the constant `name` of `ui/icons.rs`: a raw string, or an alias of another constant
/// (`pub const ICON_TALKING: &str = AUDIO_LINES;`), followed.
fn icon_const(name: &str) -> String {
    fn find(name: &str, depth: usize) -> Option<String> {
        if depth > 8 {
            return None;
        }
        let head = format!("pub const {name}: &str =");
        let at = ICONS.find(&head)? + head.len();
        let rest = ICONS[at..].trim_start();
        if let Some(raw) = rest.strip_prefix("r#\"") {
            return Some(raw[..raw.find("\"#")?].to_string());
        }
        let alias: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        (!alias.is_empty())
            .then(|| find(&alias, depth + 1))
            .flatten()
    }
    find(name, 0).unwrap_or_else(|| {
        panic!("ui/icons.rs has no constant {name} (a raw SVG string or an alias of one)")
    })
}

/// The AI button's icons and their role constants, as `data-voice-icon` names them. Task 403 (R4;
/// replaces 351's seven, one per state: idle, thinking, talking, pause, play, listening, send):
/// one per mode, what a click does: `ai` at rest in the bar, `mic` in text mode with an empty
/// composer, `send` with a draft, `stop` in mic mode.
const BUTTON_ICONS: [(&str, &str); 4] = [
    ("ai", "ICON_AI"),
    ("mic", "ICON_MIC"),
    ("send", "ICON_SEND"),
    ("stop", "ICON_STOP"),
];

/// R27, R28, R32 (round 3): `ui/icons.rs` has a constant per role: the button's icons, the
/// maximize and close controls, the nav's Agents and the pie's three dots, each an SVG. The
/// button's icons are different icons. The Agents icon is no longer `BOT` (a single person).
///
/// Task 403 (R3, R4) adapted it: the button's icons are four (`ICON_AI`, `ICON_MIC`, `ICON_SEND`,
/// `ICON_STOP`), and none moves, so none carries 351's moving lines (`class="wave ..."`, `stub`,
/// R39's right-to-left wave, asked here before). The AI's icon is Lucide's `message-circle`
/// (`MESSAGE_CIRCLE`, the idle icon it was); send is an arrow pointing up (Lucide `arrow-up`, its
/// shaft `M12 19V5`), no longer the paper plane (`SEND`). Fails today: there is no `ICON_AI`,
/// `ICON_MIC` or `ICON_STOP`, and `ICON_SEND` is the paper plane.
#[test]
fn every_icon_role_has_its_constant() {
    let roles = [
        "ICON_AI",
        "ICON_MIC",
        "ICON_SEND",
        "ICON_STOP",
        "ICON_MAXIMIZE",
        "ICON_CLOSE",
        "ICON_AGENTS",
        "ICON_DOT_CHAT",
        "ICON_DOT_TALK",
        "ICON_DOT_OPEN",
    ];
    for role in roles {
        let svg = icon_const(role);
        assert!(
            svg.starts_with("<svg") && svg.ends_with("</svg>"),
            "{role} is not an SVG: {svg}"
        );
    }
    let button: Vec<String> = BUTTON_ICONS.iter().map(|(_, c)| icon_const(c)).collect();
    for (i, a) in button.iter().enumerate() {
        for (j, b) in button.iter().enumerate().skip(i + 1) {
            assert_ne!(
                a, b,
                "{} and {} are the same icon: the button would not show the change",
                BUTTON_ICONS[i].1, BUTTON_ICONS[j].1
            );
        }
    }
    for (state, role) in BUTTON_ICONS {
        let svg = icon_const(role);
        assert!(
            !svg.contains("class=\"wave") && !svg.contains("stub"),
            "{role} ({state}) still has 351's moving lines: {svg}"
        );
    }
    assert_eq!(
        icon_const("ICON_AI"),
        icon_const("MESSAGE_CIRCLE"),
        "the AI's icon is not Lucide's message-circle"
    );
    let send = icon_const("ICON_SEND");
    assert_ne!(
        send,
        icon_const("SEND"),
        "ICON_SEND is still the paper plane"
    );
    assert!(
        send.contains(r#"d="M12 19V5""#),
        "ICON_SEND is not Lucide's arrow-up (no shaft `M12 19V5`): {send}"
    );
    assert_ne!(
        icon_const("ICON_AGENTS"),
        icon_const("BOT"),
        "the Agents icon is still the single person of BOT"
    );
}

/// The numeric attribute `name` of an SVG tag, e.g. `width="2.5"`.
fn svg_number(tag: &str, name: &str) -> Option<f64> {
    let head = format!(" {name}=\"");
    let at = tag.find(&head)? + head.len();
    tag[at..at + tag[at..].find('"')?].parse().ok()
}

/// Task 403 (R4; replaces round 4's `the_pause_icon_is_two_small_bars`, R38: the button no longer
/// shows pause, mic mode shows stop): the stop icon is a square, one `<rect>` as wide as tall,
/// centred in the 24-unit box (its middle at 12,12), and nothing else drawn (no `<path>`). Fails
/// today: there is no `ICON_STOP`.
#[test]
fn the_stop_icon_is_a_square() {
    let stop = icon_const("ICON_STOP");
    let rects: Vec<&str> = stop
        .match_indices("<rect")
        .map(|(i, _)| &stop[i..=i + stop[i..].find('>').expect("a closed tag")])
        .collect();
    assert_eq!(rects.len(), 1, "ICON_STOP is not one square: {stop}");
    assert!(
        !stop.contains("<path"),
        "ICON_STOP draws more than a square: {stop}"
    );
    let r = rects[0];
    let get = |n: &str| svg_number(r, n).unwrap_or_else(|| panic!("no {n} in {r}"));
    let (x, y, w, h) = (get("x"), get("y"), get("width"), get("height"));
    assert!(
        (w - h).abs() < 0.01,
        "the stop icon is {w} x {h}, not a square: {r}"
    );
    assert!(
        (x + w / 2.0 - 12.0).abs() < 0.01 && (y + h / 2.0 - 12.0).abs() < 0.01,
        "the stop square is not centred in the box: {r}"
    );
}

/// R36 (round 4): `/voice` has no Send button: the AI button (bottom right, on the composer's row)
/// sends. Inside the page's composer form there is no `<button>` (or `<input type="submit">`)
/// labelled Send, except one inside `<noscript>`, which may keep the page usable without script
/// (R7). Fails today: the composer has a visible Send button.
#[test]
fn the_voice_page_has_no_send_button() {
    if isolated_in(module_path!(), "the_voice_page_has_no_send_button", None) {
        return;
    }
    // task 358 (R11): the chat page is `/`
    let page = get("/");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let mut form = element_with(&page.body, "data-voice-page-send").to_string();
    while let Some(start) = form.find("<noscript") {
        let end = form[start..]
            .find("</noscript>")
            .map_or(form.len(), |i| start + i + "</noscript>".len());
        form.replace_range(start..end, "");
    }
    for (i, _) in form.match_indices('<') {
        let rest = &form[i..];
        let submit = rest.starts_with("<button")
            || (rest.starts_with("<input")
                && rest[..rest.find('>').unwrap_or(rest.len())].contains(r#"type="submit""#));
        if !submit {
            continue;
        }
        let end = rest
            .find("</button>")
            .unwrap_or_else(|| rest.find('>').unwrap_or(rest.len()));
        assert!(
            !rest[..end].contains("Send"),
            "/voice still has a Send button (the AI button sends): {}",
            &rest[..end]
        );
    }
}

/// R28 (round 3): the AI button holds its icons, each in a `data-voice-icon="<name>"` wrapper
/// holding its role constant verbatim (the sheet shows the one that applies); 347's `SPARKLES` is
/// gone; every icon in the button keeps `draggable="false"` (a native drag of it would take the
/// press that picks a dot). The pie's dots show their role icons. Fails today: one sparkles icon.
///
/// Task 403 (R4; was `the_ai_button_holds_an_icon_for_each_state`, seven): the button holds
/// exactly four icons, one per mode, `ai`, `mic`, `send` and `stop`, and no other
/// `data-voice-icon`. Fails today: it holds 351's seven.
#[test]
fn the_ai_button_holds_one_icon_per_mode() {
    if isolated_in(
        module_path!(),
        "the_ai_button_holds_one_icon_per_mode",
        None,
    ) {
        return;
    }
    let page = get("/settings");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let button = element_with(&page.body, r#"id="voice-button""#);
    let mut names: Vec<&str> = button
        .match_indices(r#"data-voice-icon=""#)
        .map(|(i, m)| {
            let rest = &button[i + m.len()..];
            &rest[..rest.find('"').expect("a closed attribute")]
        })
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["ai", "mic", "send", "stop"],
        "the button's icons are not one per mode: {button}"
    );
    for (state, role) in BUTTON_ICONS {
        let marker = format!(r#"data-voice-icon="{state}""#);
        assert!(
            button.contains(&marker),
            "the button has no {marker}: {button}"
        );
        let wrapper = element_with(button, &marker);
        assert!(
            wrapper.contains(&icon_const(role)),
            "{marker} does not hold {role}: {wrapper}"
        );
    }
    assert!(
        !button.contains(&icon_const("SPARKLES")),
        "the button still shows sparkles"
    );
    for (i, _) in button.match_indices("<svg") {
        let tag = &button[i..=i + button[i..].find('>').expect("a closed tag")];
        assert!(
            tag.contains(r#"draggable="false""#),
            "an icon of the button drags: {tag}"
        );
    }
    for (feature, role) in [
        ("chat", "ICON_DOT_CHAT"),
        ("talk", "ICON_DOT_TALK"),
        ("open", "ICON_DOT_OPEN"),
    ] {
        let dot = element_with(&page.body, &format!(r#"data-voice-feature="{feature}""#));
        assert!(
            dot.contains(&icon_const(role)),
            "the {feature} dot does not show {role}: {dot}"
        );
    }
}

/// R27 (round 3): the nav's Agents link shows several people (`ICON_AGENTS`, Lucide `users`).
/// Fails today: it shows `BOT`, one person, and there is no `ICON_AGENTS`.
#[test]
fn the_agents_link_shows_several_people() {
    if isolated_in(module_path!(), "the_agents_link_shows_several_people", None) {
        return;
    }
    let page = get("/settings");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let frame = page.outside_main();
    let link = element_with(&frame, r#"href="/agents""#);
    assert!(
        link.contains(&icon_const("ICON_AGENTS")),
        "the nav's Agents link does not show ICON_AGENTS: {link}"
    );
}

/// The opening tags of the controls (`<button`, `<a `) in `html`, in order.
fn controls(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (i, _) in html.match_indices('<') {
        let rest = &html[i..];
        if rest.starts_with("<button") || rest.starts_with("<a ") {
            out.push(&rest[..=rest.find('>').expect("a closed tag")]);
        }
    }
    out
}

/// R29, R32 (round 3): the chat's first control is the close (×, `ICON_CLOSE`), placed top left by
/// the sheet; beside it (the next control) the maximize link to the full chat page,
/// `a[href="/"][data-voice-maximize]` (task 358, R13: the chat page is `/`; fails at fe77535) with
/// `ICON_MAXIMIZE` and a label, a plain link without script. The chat has no other button: the composer has no send button of its own (the AI
/// button sends), so close and the button are its only click actions, with maximize. Fails today:
/// no maximize link, and the composer has a send button.
#[test]
fn the_chat_opens_with_close_then_maximize() {
    if isolated_in(
        module_path!(),
        "the_chat_opens_with_close_then_maximize",
        None,
    ) {
        return;
    }
    let page = get("/settings");
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let chat = element_with(&page.body, r#"id="voice-chat""#);
    let found = controls(chat);
    assert!(
        found
            .first()
            .is_some_and(|t| t.contains("data-voice-close")),
        "the close (×) is not the chat's first control: {found:?}"
    );
    let close = element_with(chat, "data-voice-close");
    assert!(
        close.contains(&icon_const("ICON_CLOSE")),
        "the close does not show ICON_CLOSE: {close}"
    );
    let maximize = found.get(1).copied().unwrap_or_default();
    assert!(
        maximize.starts_with("<a ")
            && maximize.contains(r#"href="/""#)
            && maximize.contains("data-voice-maximize"),
        "the control beside the close is not the maximize link a[href=\"/\"][data-voice-maximize]: {found:?}"
    );
    assert!(
        maximize.contains("aria-label=") || maximize.contains("title="),
        "the maximize link has no label: {maximize}"
    );
    let link = element_with(chat, "data-voice-maximize");
    assert!(
        link.contains(&icon_const("ICON_MAXIMIZE")),
        "the maximize link does not show ICON_MAXIMIZE: {link}"
    );
    let buttons: Vec<&&str> = found.iter().filter(|t| t.starts_with("<button")).collect();
    assert_eq!(
        buttons.len(),
        1,
        "the chat has buttons besides the close (the composer's send is the AI button now): {buttons:?}"
    );
}

/// The pause flag the server writes for the loop (R30).
fn paused_flag() -> PathBuf {
    transcripts().join("listen.paused")
}

/// R30 (round 3): while the loop runs (its pid file names a live process: this one),
/// `POST /voice/listen/pause` creates `<transcripts>/listen.paused` and `/voice/now` says
/// `activity: "paused"` at once (before the loop wrote it in `listen.state`); `POST
/// /voice/listen/resume` removes the flag and the activity is `listening` again. A `listen.state`
/// that says `paused` is `paused` too. Fails today: no such routes.
#[cfg(unix)]
#[test]
fn pause_and_resume_hold_the_loop_by_a_flag() {
    if isolated_in(
        module_path!(),
        "pause_and_resume_hold_the_loop_by_a_flag",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    let pause = fetch_post("/voice/listen/pause", "");
    assert!(pause.status.is_success(), "{} {}", pause.status, pause.body);
    assert!(paused_flag().exists(), "the pause wrote no listen.paused");
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "paused", "paused: {now}");
    let resume = fetch_post("/voice/listen/resume", "");
    assert!(
        resume.status.is_success(),
        "{} {}",
        resume.status,
        resume.body
    );
    assert!(!paused_flag().exists(), "the resume left listen.paused");
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "listening", "resumed: {now}");
    std::fs::write(dir.join("listen.state"), "paused\n").unwrap();
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "paused", "listen.state says paused: {now}");
}

/// R30 (round 3): a pause with the loop off is refused with 409 (the chat says it in a toast) and
/// writes no flag. Fails today: no route (404/405, not 409).
#[test]
fn a_pause_with_the_loop_off_is_a_conflict() {
    if isolated_in(
        module_path!(),
        "a_pause_with_the_loop_off_is_a_conflict",
        None,
    ) {
        return;
    }
    let pause = fetch_post("/voice/listen/pause", "");
    assert_eq!(pause.status, StatusCode::CONFLICT, "{}", pause.body);
    assert!(!pause.body.trim().is_empty(), "the 409 says nothing");
    assert!(
        !paused_flag().exists(),
        "a refused pause wrote listen.paused"
    );
}

/// R30 (round 3): a pause comes from this site only, as start and stop: a cross-site POST is
/// refused and writes no flag. Fails today: no route (404/405, not 403).
#[test]
fn a_cross_site_pause_is_refused() {
    if isolated_in(module_path!(), "a_cross_site_pause_is_refused", None) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    let answer = send(
        Method::POST,
        "/voice/listen/pause",
        &[
            ("host", "127.0.0.1:3000"),
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "cross-site"),
            ("sec-fetch-mode", "cors"),
            ("content-type", "application/x-www-form-urlencoded"),
        ],
        "",
    );
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert!(
        !paused_flag().exists(),
        "a cross-site pause wrote listen.paused"
    );
}

/// R30 (round 3): stopping the loop takes the pause away: after a pause, `POST /voice/listen/stop`
/// leaves no `listen.paused` behind, so the next loop does not start paused (the stand-in loop
/// does not remove it: the server must). Fails today: no pause route.
#[cfg(unix)]
#[test]
fn a_stop_takes_the_pause_away() {
    if isolated_in(module_path!(), "a_stop_takes_the_pause_away", None) {
        return;
    }
    let dir = transcripts();
    let (marker, pid) = fake_loop(&dir);
    let start = fetch_post("/voice/listen/start", "");
    assert!(start.status.is_success(), "{} {}", start.status, start.body);
    wait_for("the loop's pid file", Duration::from_secs(10), || {
        pid.exists()
    });
    let pause = fetch_post("/voice/listen/pause", "");
    assert!(pause.status.is_success(), "{} {}", pause.status, pause.body);
    assert!(paused_flag().exists(), "the pause wrote no listen.paused");
    let stop = fetch_post("/voice/listen/stop", "");
    assert!(stop.status.is_success(), "{} {}", stop.status, stop.body);
    wait_for("SIGINT reaching the loop", Duration::from_secs(10), || {
        read(&marker).contains("INT")
    });
    wait_for("the pause flag gone", Duration::from_secs(10), || {
        !paused_flag().exists()
    });
}

// ---- task 351, round 6 -------------------------------------------------------------------------

/// The `<script ...>` opening tags of a page, with where each starts.
fn script_tags(html: &str) -> Vec<(usize, &str)> {
    html.match_indices("<script")
        .map(|(at, _)| {
            (
                at,
                &html[at..=at + html[at..].find('>').expect("a closed tag")],
            )
        })
        .collect()
}

/// R53 (round 6): every page restores an open chat before its first paint. The CSP forbids inline
/// scripts (`layers/guard.rs`), so no page has one: every `<script>` has a `src`. Before
/// `id="voice"` the page loads, synchronously (no `defer`, `async` or `type="module"`), a script
/// that is served and reads sessionStorage `iter.voice` (voice_js_tests'
/// `the_early_restore_marks_the_page_before_voice_js` runs it). Fails today: only `search.js`
/// loads before `#voice`, and it does not read `iter.voice`.
#[test]
fn every_page_restores_the_open_chat_before_voice() {
    if isolated_in(
        module_path!(),
        "every_page_restores_the_open_chat_before_voice",
        None,
    ) {
        return;
    }
    // task 358: `/` is the chat page (351's `/voice`), the old home is /projects
    for path in ["/", "/settings", "/agents", "/boards", "/projects"] {
        let page = get(path);
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
        let voice = page.body.find(r#"id="voice""#).expect("the AI button");
        let tags = script_tags(&page.body);
        for (_, tag) in &tags {
            assert!(
                tag.contains("src="),
                "{path}: an inline script, which the CSP refuses: {tag}"
            );
        }
        let early: Vec<&str> = tags
            .iter()
            .filter(|(at, tag)| {
                *at < voice
                    && !tag.contains("defer")
                    && !tag.contains("async")
                    && !tag.contains("module")
            })
            .filter_map(|(_, tag)| {
                let at = tag.find(r#"src=""#)? + 5;
                Some(&tag[at..at + tag[at..].find('"')?])
            })
            .filter(|src| {
                let script = get(src);
                script.status == StatusCode::OK
                    && script.body.contains("iter.voice")
                    && script.body.contains("sessionStorage")
            })
            .collect();
        assert!(
            !early.is_empty(),
            "{path}: no synchronous script before #voice reads sessionStorage iter.voice: {tags:?}"
        );
    }
}

/// R58 (round 6): at rest the AI button is an element of the bar's own row: `header.bar` holds,
/// after the search button (`data-palette-open`), the button's slot (`data-voice-slot`) or the
/// button itself (`id="voice-button"`), on every page. Fails today: the bar ends at Search; the
/// button is fixed over its corner.
#[test]
fn the_resting_button_has_its_slot_in_the_bar_after_search() {
    if isolated_in(
        module_path!(),
        "the_resting_button_has_its_slot_in_the_bar_after_search",
        None,
    ) {
        return;
    }
    // task 358: `/` is the chat page (351's `/voice`), the old home is /projects
    for path in ["/", "/settings", "/agents", "/boards", "/projects"] {
        let page = get(path);
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
        let bar = element_with(&page.body, r#"class="bar""#);
        let search = bar
            .find("data-palette-open")
            .expect("the search button in the bar");
        let slot = bar
            .find("data-voice-slot")
            .or_else(|| bar.find(r#"id="voice-button""#));
        assert!(
            slot.is_some_and(|s| s > search),
            "{path}: the bar has no slot for the AI button after Search: {bar}"
        );
    }
}

/// R56, revised (round 6): the input and the button sit in one band at the bottom of the message
/// area: an element of class `voice-dock` holds the composer, in the bottom chat
/// (`data-voice-compose`, on /settings) and on /voice (`data-voice-page-send`). The sheet's side
/// is `voice_style_tests`' `the_band_is_the_bottom_of_the_message_area`. Fails today: no band.
#[test]
fn the_composer_row_sits_in_a_band() {
    if isolated_in(module_path!(), "the_composer_row_sits_in_a_band", None) {
        return;
    }
    for (path, composer) in [
        ("/settings", "data-voice-compose"),
        // task 358 (R11): the chat page is `/`
        ("/", "data-voice-page-send"),
    ] {
        let page = get(path);
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
        let held = page.body.match_indices("voice-dock").any(|(at, _)| {
            page.body[..at].rfind('<').is_some_and(|open| {
                element_with(&page.body[open..], "voice-dock").contains(composer)
            })
        });
        assert!(
            held,
            "{path}: no `.voice-dock` holds the composer ({composer})"
        );
    }
}

/// The round 6 reader reads right (passes today).
#[test]
fn the_round_6_page_reader_reads_right() {
    let tags =
        script_tags(r#"<script src="/a.js"></script><script src="/b.js" defer=""></script>"#);
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].0, 0);
    assert!(tags[1].1.contains("defer"));
}

// ---- task 358, round 3 (R27): the mic mode's state word --------------------------------------------

/// R27 (task 358, round 3): while the loop runs its closing wiki ingest it writes `ingesting` in
/// `<transcripts>/listen.state`, and `/voice/now` says `activity: "ingesting"` (the mic mode shows
/// "Ingesting"). Fails today: the word is unknown, so the activity is `listening`.
#[cfg(unix)]
#[test]
fn now_says_ingesting_while_the_closing_ingest_runs() {
    if isolated_in(
        module_path!(),
        "now_says_ingesting_while_the_closing_ingest_runs",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    std::fs::write(dir.join("listen.state"), "ingesting\n").unwrap();
    let now = json(&get("/voice/now"));
    assert_eq!(
        now["activity"], "ingesting",
        "listen.state says ingesting: {now}"
    );
    assert_eq!(now["listening"], true, "the loop still runs: {now}");
}

/// R32 (task 358, round 4): "Ingesting" lasts until the wiki ingest has finished. The detached
/// ingest holds `<transcripts>/ingest.pid` (its process id, one per line) while it runs, so
/// `/voice/now` says `activity: "ingesting"` while a live line is there, even once `iter listen`
/// has stopped (`listening` false, no loop); a stale marker (its process gone) is no ingest
/// (`idle`). Fails today: with no loop the activity is `idle`.
#[cfg(unix)]
#[test]
fn now_says_ingesting_until_the_detached_ingest_ends() {
    if isolated_in(
        module_path!(),
        "now_says_ingesting_until_the_detached_ingest_ends",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ingest.pid"), format!("{}\n", std::process::id())).unwrap();
    let now = json(&get("/voice/now"));
    assert_eq!(now["listening"], false, "no loop runs: {now}");
    assert_eq!(
        now["activity"], "ingesting",
        "the ingest's marker names a live process: {now}"
    );
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    std::fs::write(dir.join("ingest.pid"), format!("{dead}\n")).unwrap();
    let now = json(&get("/voice/now"));
    assert_eq!(now["activity"], "idle", "the ingest is gone: {now}");
}

/// R27 (task 358, round 3): each composer holds the mic mode's state word, hidden until voice.js
/// shows it in mic mode (in place of the text field): `[data-voice-state]`,
/// `Listening…`/`Thinking…`/`Speaking…`/`Ingesting…` since task 403 (R7). In the bottom chat's
/// composer (`[data-voice-compose]`, on any page but the chat) and in the chat page's band
/// (`[data-voice-page-send]`, on `/`). R34 (round 5): no level meter (`[data-voice-level]`)
/// beside it; R28's meter was withdrawn. Task 403 (R6): the state word is a status, not an input:
/// a `<span>`, with no `tabindex`, `contenteditable` or `role="textbox"`. Passes today on that
/// part; it guards it.
#[test]
fn each_composer_holds_the_state_word_and_no_meter() {
    if isolated_in(
        module_path!(),
        "each_composer_holds_the_state_word_and_no_meter",
        None,
    ) {
        return;
    }
    for (path, marker) in [
        ("/projects", "data-voice-compose"),
        ("/", "data-voice-page-send"),
    ] {
        let page = get(path);
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
        let form = element_with(&page.body, marker);
        assert!(
            form.contains("data-voice-state"),
            "{path}: no [data-voice-state] in the composer: {form}"
        );
        assert!(
            !page.body.contains("data-voice-level"),
            "{path}: a level meter is left (R34): {form}"
        );
        let tag = tag_with(form, "data-voice-state");
        assert!(
            tag.contains(" hidden"),
            "{path}: data-voice-state shows before voice.js puts the chat in mic mode: {tag}"
        );
        assert!(
            tag.starts_with("<span")
                && !tag.contains("tabindex")
                && !tag.contains("contenteditable")
                && !tag.contains("textbox"),
            "{path}: the state word reads as an input, not a status: {tag}"
        );
    }
}

// ---- Task 357, R5: the words heard so far -----------------------------------------------------

/// R5: `GET /voice/heard` is `{"text": ...}`: what the running loop wrote to
/// `<transcripts>/listen.heard` (its draft of what the user is saying), `""` with no loop, no
/// draft, a paused loop, or a draft left by a loop that is gone. Fails today: 404.
#[cfg(unix)]
#[test]
fn heard_serves_the_draft_of_a_running_loop_only() {
    if isolated_in(
        module_path!(),
        "heard_serves_the_draft_of_a_running_loop_only",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    let text = |answer: &Answer| json(answer)["text"].clone();
    assert_eq!(text(&get("/voice/heard")), "", "no loop, no draft");
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    assert_eq!(text(&get("/voice/heard")), "", "a loop, no draft yet");
    std::fs::write(dir.join("listen.heard"), "what are my ta\n").unwrap();
    assert_eq!(text(&get("/voice/heard")), "what are my ta");
    std::fs::write(dir.join("listen.paused"), "").unwrap();
    assert_eq!(text(&get("/voice/heard")), "", "paused: nothing is heard");
    std::fs::remove_file(dir.join("listen.paused")).unwrap();
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    std::fs::write(dir.join("listen.pid"), dead.to_string()).unwrap();
    assert_eq!(text(&get("/voice/heard")), "", "the loop is gone");
}
