//! Task 358: the chat is the home page. `/` shows the voice conversations of the newest day that
//! has any (`/chat/{YYYY-MM-DD}` any other day): a sidebar of days, the day's sessions stacked
//! oldest first, a column of ticks to jump between them. The projects grouped by organization (the
//! old home) move to `/projects`, a nav entry; `/voice` sends to `/`.
//!
//! Round 2 (after main brought task 351, R11-R13): the day page is 351's chat page: the frame's
//! `chat_page` (the AI button says `data-page="voice"`, no bottom chat), a `[data-voice-page]`
//! section holding the `voice_log` (`[data-voice-log]`, `.voice-bubble.user`/`.iter`) and, last,
//! the composer band (`form.voice-dock[data-voice-page-send]`, `POST /voice/send`, field `text`).
//! The day pages replace 351's Older/Newer paging. This branch's own composer
//! (`form[data-chat-composer]`) is gone.
//!
//! Like `voice_tests`, each test runs again in a child process whose config folder (and so the
//! transcripts folder and the database) is a scratch one; transcripts are written with
//! `voice_tests::transcript`.
//!
//! The markup `chat.js` works on (and `tests/chat_js/harness.js` builds) is pinned here too: the
//! index is a `[data-chat-index]` of `<a href="#s-…">`, each session anchored by an element with
//! `id="s-HHMM[-n]"` and the class `chat-session`, inside the log; the session's bubbles come
//! after its anchor and before the next one's (inside it or as its following siblings).

use super::toast_tests::{Answer, get, isolated_in, post};
use super::voice_tests::{element_with, tag_with, transcript, transcripts};
use chrono::{Duration as Span, Local, NaiveDate, NaiveDateTime};
use topcoat::router::StatusCode;

const ORIGIN: &str = "http://127.0.0.1:3000";

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn at(day: NaiveDate, h: u32, m: u32) -> NaiveDateTime {
    day.and_hms_opt(h, m, 0).unwrap()
}

fn ymd(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

/// Three days of conversations: today three (09:05, 14:30 and a second one at 14:30, `1430-2`),
/// yesterday two, three days ago one. Returns the three days, newest first.
fn three_days() -> [NaiveDate; 3] {
    let dir = transcripts();
    let today = today();
    let yesterday = today - Span::days(1);
    let older = today - Span::days(3);
    transcript(
        &dir,
        at(today, 9, 5),
        "0905",
        Some("a"),
        &[
            (0, "user", "Plan the morning"),
            (4, "iter", "Three tasks wait"),
            (30, "user", "Start the first"),
            (33, "iter", "Started"),
        ],
    );
    transcript(
        &dir,
        at(today, 14, 30),
        "1430",
        Some("b"),
        &[(0, "user", "What is left"), (3, "iter", "Only the docs")],
    );
    transcript(
        &dir,
        at(today, 14, 30),
        "1430-2",
        Some("c"),
        &[(40, "user", "One more thing"), (43, "iter", "Noted")],
    );
    transcript(
        &dir,
        at(yesterday, 18, 0),
        "1800",
        None,
        &[(0, "user", "Evening review"), (5, "iter", "All done")],
    );
    transcript(
        &dir,
        at(yesterday, 20, 10),
        "2010",
        None,
        &[(0, "user", "Good night")],
    );
    transcript(
        &dir,
        at(older, 8, 15),
        "0815",
        None,
        &[(0, "user", "Old words")],
    );
    std::fs::write(dir.join("listen.log"), "not a transcript").unwrap();
    [today, yesterday, older]
}

fn page(path: &str) -> Answer {
    let answer = get(path);
    assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.body);
    answer
}

/// The inside of `<main>`.
fn main_of(body: &str) -> &str {
    let open = body.find("<main").expect("a <main>");
    let close = body.find("</main>").expect("a </main>");
    &body[open..close]
}

/// The element `<a … marker …>…</a>` whose opening tag holds `marker`, whole.
fn link_with<'a>(html: &'a str, marker: &str) -> &'a str {
    let at = html
        .find(marker)
        .unwrap_or_else(|| panic!("{marker} in the page"));
    let open = html[..at].rfind("<a").expect("inside a link");
    let close = at + html[at..].find("</a>").expect("a closed link") + "</a>".len();
    &html[open..close]
}

/// The text of some markup: its tags dropped, its whitespace collapsed.
fn text(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => {
                inside = true;
                out.push(' ');
            }
            '>' => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The whole numbers in `text`, as words.
fn numbers(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// The session anchors of `html`, in order: every `id="s-HHMM"` or `id="s-HHMM-n"` (not, say, a
/// heading's `id="s-0905-h"`).
fn session_ids(html: &str) -> Vec<String> {
    html.match_indices(r#"id="s-"#)
        .filter_map(|(at, _)| {
            let rest = &html[at + 4..];
            let id = &rest[..rest.find('"')?];
            let file = id.strip_prefix("s-")?;
            let (time, n) = file.split_once('-').unwrap_or((file, "1"));
            (time.len() == 4
                && time.chars().all(|c| c.is_ascii_digit())
                && !n.is_empty()
                && n.chars().all(|c| c.is_ascii_digit()))
            .then(|| id.to_string())
        })
        .collect()
}

/// A session of the log `log`: from the opening tag of its anchor (`id="<id>"`, which has the
/// class `chat-session`) to the next session's anchor, or the end of the log. Its bubbles are
/// there whether the anchor holds them or they follow it.
fn session<'a>(log: &'a str, id: &str) -> &'a str {
    let marker = format!(r#"id="{id}""#);
    let at = log
        .find(&marker)
        .unwrap_or_else(|| panic!("a session {marker}: {log}"));
    let open = log[..at].rfind('<').expect("inside a tag");
    let tag = &log[open..=at + log[at..].find('>').expect("a closed tag")];
    assert!(
        class_words(tag).iter().any(|c| c == "chat-session"),
        "{id} is a .chat-session (chat.js watches those): {tag}"
    );
    let ids = session_ids(log);
    let next = ids
        .iter()
        .skip_while(|i| i.as_str() != id)
        .nth(1)
        .map(|n| {
            let at = log.find(&format!(r#"id="{n}""#)).expect("the next session");
            log[..at].rfind('<').expect("inside a tag")
        })
        .unwrap_or(log.len());
    &log[open..next]
}

/// The class words of an opening tag.
fn class_words(tag: &str) -> Vec<String> {
    tag.split("class=\"")
        .nth(1)
        .and_then(|c| c.split('"').next())
        .unwrap_or("")
        .split_whitespace()
        .map(String::from)
        .collect()
}

/// The positions of every `marker` in `html`.
fn all_at(html: &str, marker: &str) -> Vec<usize> {
    html.match_indices(marker).map(|(i, _)| i).collect()
}

/// Who says the words `words` in a session: the class of the nearest opening tag before them that
/// has a class word `user` or `iter` (a bubble).
fn who_says(section: &str, words: &str) -> &'static str {
    let at = section
        .find(words)
        .unwrap_or_else(|| panic!("{words:?} in {section}"));
    let mut best: Option<(usize, &'static str)> = None;
    for (start, _) in section[..at].match_indices("class=\"") {
        let rest = &section[start + 7..];
        let classes = &rest[..rest.find('"').unwrap_or(0)];
        for who in ["user", "iter"] {
            if classes.split_whitespace().any(|c| c == who) {
                best = Some((start, who));
            }
        }
    }
    best.map(|(_, who)| who)
        .unwrap_or_else(|| panic!("no bubble (class user or iter) holds {words:?}: {section}"))
}

// ---- R1: the home is the chat ---------------------------------------------------------------------

/// R1: `/` is the chat of the newest day: its sessions are there, older days' are not, and the
/// composer posts to `/voice/send` (field `text`). The old home's heading is gone. Round 2 (R11,
/// R12): the composer is 351's band (`form.voice-dock[data-voice-page-send]`), not this branch's
/// `data-chat-composer`. Fails at fe77535: the composer is `data-chat-composer`.
#[test]
fn the_home_is_the_chat_of_the_newest_day() {
    if isolated_in(
        module_path!(),
        "the_home_is_the_chat_of_the_newest_day",
        None,
    ) {
        return;
    }
    three_days();
    let home = page("/");
    let main = main_of(&home.body);
    for words in ["Plan the morning", "Only the docs", "One more thing"] {
        assert!(main.contains(words), "today's {words:?} on /: {main}");
    }
    for words in ["Evening review", "Old words"] {
        assert!(!main.contains(words), "an older day's {words:?} on /");
    }
    assert!(
        !home.body.contains("Where to next?"),
        "the old home's heading is gone from /"
    );
    composer_is_the_band(main);
}

/// R11, R12: the one composer of `main`: a `form` posting to `/voice/send` (method post), 351's
/// band (`voice-dock`, `data-voice-page-send`) with its `text` field; no `data-chat-composer`.
fn composer_is_the_band(main: &str) {
    let forms = all_at(main, r#"action="/voice/send""#);
    assert_eq!(forms.len(), 1, "one composer in <main>: {main}");
    let form = tag_with(main, r#"action="/voice/send""#);
    assert!(form.starts_with("<form"), "{form}");
    assert!(form.contains(r#"method="post""#), "{form}");
    assert!(
        form.contains("data-voice-page-send"),
        "the composer is 351's page composer (data-voice-page-send): {form}"
    );
    assert!(
        form.contains("voice-dock"),
        "the composer is the band (voice-dock): {form}"
    );
    assert!(
        !main.contains("data-chat-composer"),
        "this branch's own composer is gone (R12): {main}"
    );
    let at = main.find(form).expect("the form");
    assert!(
        main[at..].contains(r#"name="text""#),
        "the composer's field `text`"
    );
}

/// R1: the newest day is the newest that has transcripts, not the calendar's today: with none
/// today, `/` shows yesterday's.
#[test]
fn the_home_shows_the_newest_day_with_transcripts() {
    if isolated_in(
        module_path!(),
        "the_home_shows_the_newest_day_with_transcripts",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    let yesterday = today() - Span::days(1);
    transcript(
        &dir,
        at(yesterday, 18, 0),
        "1800",
        None,
        &[(0, "user", "Evening review"), (5, "iter", "All done")],
    );
    let main = page("/").body;
    let main = main_of(&main);
    assert!(main.contains("Evening review"), "{main}");
    assert!(main.contains("All done"), "{main}");
}

/// R1: no transcripts at all: an empty state, and still the composer to start one (round 2: the
/// band, R11).
#[test]
fn the_home_without_conversations_has_an_empty_state_and_the_composer() {
    if isolated_in(
        module_path!(),
        "the_home_without_conversations_has_an_empty_state_and_the_composer",
        None,
    ) {
        return;
    }
    let home = page("/");
    let main = main_of(&home.body);
    assert!(main.contains(r#"class="empty"#), "an empty state: {main}");
    assert!(
        main.contains("No conversations"),
        "the empty state says there are no conversations: {main}"
    );
    composer_is_the_band(main);
    assert!(!main.contains(r#"id="s-"#), "no session");
}

// ---- R2: a day by its URL -------------------------------------------------------------------------

/// R2: `/chat/<day>` shows that day's sessions and no other day's. Fails today: no route.
#[test]
fn a_day_has_a_page_of_its_own() {
    if isolated_in(module_path!(), "a_day_has_a_page_of_its_own", None) {
        return;
    }
    let [_, yesterday, older] = three_days();
    let body = page(&format!("/chat/{}", ymd(yesterday))).body;
    let main = main_of(&body);
    assert!(main.contains("Evening review"), "{main}");
    assert!(main.contains("Good night"), "{main}");
    assert!(!main.contains("Plan the morning"), "today's is not there");
    let body = page(&format!("/chat/{}", ymd(older))).body;
    assert!(main_of(&body).contains("Old words"));
}

/// R2: a day nobody spoke on is 404; a malformed date is 400 or 404, never a server error.
#[test]
fn an_unknown_or_malformed_day_is_not_found() {
    if isolated_in(
        module_path!(),
        "an_unknown_or_malformed_day_is_not_found",
        None,
    ) {
        return;
    }
    three_days();
    let unknown = get("/chat/2001-01-01");
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{}", unknown.body);
    for path in ["/chat/nope", "/chat/2026-13-45", "/chat/2026-11-3"] {
        let answer = get(path);
        assert!(
            answer.status == StatusCode::NOT_FOUND || answer.status == StatusCode::BAD_REQUEST,
            "{path}: {} {}",
            answer.status,
            answer.body
        );
    }
}

// ---- R3: the sidebar of days ----------------------------------------------------------------------

/// R3: one link per day (`/chat/<day>`), newest first, labelled Today, Yesterday and then like
/// `Thu 27 Nov`, each with its count of sessions; the day shown has `aria-current`, the others
/// not. Fails today: no sidebar.
#[test]
fn the_sidebar_lists_the_days_newest_first_with_their_counts() {
    if isolated_in(
        module_path!(),
        "the_sidebar_lists_the_days_newest_first_with_their_counts",
        None,
    ) {
        return;
    }
    let days = three_days();
    let [today, yesterday, older] = days;
    let body = page("/").body;
    let hrefs: Vec<String> = days
        .iter()
        .map(|d| format!(r#"href="/chat/{}""#, ymd(*d)))
        .collect();
    let places: Vec<usize> = hrefs
        .iter()
        .map(|h| {
            body.find(h.as_str())
                .unwrap_or_else(|| panic!("{h}: {body}"))
        })
        .collect();
    assert!(
        places[0] < places[1] && places[1] < places[2],
        "newest first: {places:?}"
    );
    for (href, label, count) in [
        (&hrefs[0], "Today".to_string(), "3"),
        (&hrefs[1], "Yesterday".to_string(), "2"),
        (&hrefs[2], older.format("%a %-d %b").to_string(), "1"),
    ] {
        let link = link_with(&body, href);
        let words = text(link);
        assert!(words.contains(&label), "{href} says {label:?}: {link}");
        assert!(
            numbers(&words.replace(&label, "")).contains(&count.to_string()),
            "{href} says its {count} sessions: {link}"
        );
    }
    assert!(
        tag_with(&body, &hrefs[0]).contains("aria-current"),
        "the day shown is current"
    );
    assert!(!tag_with(&body, &hrefs[1]).contains("aria-current"));
    assert!(!tag_with(&body, &hrefs[2]).contains("aria-current"));

    let body = page(&format!("/chat/{}", ymd(yesterday))).body;
    assert!(
        tag_with(&body, &hrefs[1]).contains("aria-current"),
        "on yesterday's page, yesterday is current"
    );
    assert!(!tag_with(&body, &hrefs[0]).contains("aria-current"));
    assert!(body.contains(&format!(r#"href="/chat/{}""#, ymd(today))));
}

// ---- R4: the sessions -----------------------------------------------------------------------------

/// R4: every session of the day, oldest first, is anchored by `id="s-HHMM[-n]"` (class
/// `chat-session`) with its time; its turns are bubbles, each with the class `user` or `iter`, in
/// the order said. Round 2 (R11): the sessions are 351's log (`[data-voice-log]`, its bubbles
/// `.voice-bubble`), one anchor per transcript file. Fails at fe77535: the sessions are this
/// branch's `<section>`s, outside any `[data-voice-log]`.
#[test]
fn the_days_sessions_are_sections_oldest_first_with_both_sides() {
    if isolated_in(
        module_path!(),
        "the_days_sessions_are_sections_oldest_first_with_both_sides",
        None,
    ) {
        return;
    }
    three_days();
    let body = page("/").body;
    let main = main_of(&body);
    assert!(
        main.contains("data-voice-log"),
        "the day is 351's log ([data-voice-log]): {main}"
    );
    let log = element_with(main, "data-voice-log");
    assert_eq!(
        session_ids(log),
        ["s-0905", "s-1430", "s-1430-2"],
        "one anchor per session, oldest first, in the log: {log}"
    );
    assert_eq!(
        session_ids(main).len(),
        3,
        "no other session anchor in <main>: {main}"
    );

    let first = session(log, "s-0905");
    assert!(text(first).contains("09:05"), "its time: {first}");
    let order: Vec<usize> = [
        "Plan the morning",
        "Three tasks wait",
        "Start the first",
        "Started",
    ]
    .iter()
    .map(|w| first.find(w).unwrap_or_else(|| panic!("{w:?}: {first}")))
    .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "in order: {order:?}");
    assert_eq!(who_says(first, "Plan the morning"), "user");
    assert_eq!(who_says(first, "Three tasks wait"), "iter");
    assert_eq!(who_says(first, "Start the first"), "user");
    assert_eq!(who_says(first, "Started"), "iter");
    for words in ["Plan the morning", "Three tasks wait"] {
        let at = first.find(words).unwrap();
        let open = first[..at].rfind('<').unwrap();
        assert!(
            class_words(&first[open..at])
                .iter()
                .any(|c| c == "voice-bubble"),
            "{words:?} is a 351 bubble (.voice-bubble): {}",
            &first[open..at]
        );
    }

    let second = session(log, "s-1430-2");
    assert!(text(second).contains("14:30"), "its time: {second}");
    assert_eq!(who_says(second, "One more thing"), "user");
    assert_eq!(who_says(second, "Noted"), "iter");
    assert!(!second.contains("What is left"), "each session its own");
}

// ---- R5: the index of sessions --------------------------------------------------------------------

/// R5: the index (`[data-chat-index]`) has one tick per session, `<a href="#s-…">` in the order of
/// the sections, each labelled (title or aria-label) with the session's time and first line of the
/// user's; the page loads `/chat.js`, which is served, and the stylesheet has the chat's rules.
/// Fails today: none of it.
#[test]
fn the_index_has_one_tick_per_session() {
    if isolated_in(module_path!(), "the_index_has_one_tick_per_session", None) {
        return;
    }
    three_days();
    let body = page("/").body;
    let index_at = body.find("data-chat-index").expect("the index");
    let index_open = body[..index_at].rfind('<').expect("a tag");
    let tag = &body[index_open..];
    let name: String = tag[1..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    let index_close = index_open + tag.find(&format!("</{name}>")).expect("the index closes");
    let index = &body[index_open..index_close];
    let ticks = all_at(index, r##"href="#s-"##);
    assert_eq!(ticks.len(), 3, "a tick per session: {index}");
    for (id, time, first) in [
        ("s-0905", "09:05", "Plan the morning"),
        ("s-1430", "14:30", "What is left"),
        ("s-1430-2", "14:30", "One more thing"),
    ] {
        let tick = tag_with(index, &format!(r##"href="#{id}""##));
        assert!(tick.starts_with("<a"), "{tick}");
        let labels: String = ["title=\"", "aria-label=\""]
            .iter()
            .filter_map(|attr| {
                let at = tick.find(attr)? + attr.len();
                Some(tick[at..at + tick[at..].find('"')?].to_string())
            })
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(
            labels.contains(time) && labels.contains(first),
            "{id} is labelled with {time} and {first:?}: {tick}"
        );
    }
    let order: Vec<usize> = ["s-0905\"", "s-1430\"", "s-1430-2\""]
        .iter()
        .map(|id| index.find(id).expect("a tick"))
        .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "in order: {order:?}");

    assert!(
        body.contains(r#"<script src="/chat.js""#),
        "the page loads chat.js"
    );
    let script = get("/chat.js");
    assert_eq!(script.status, StatusCode::OK);
    assert!(
        script
            .header("content-type")
            .is_some_and(|t| t.starts_with("text/javascript"))
    );
    let css = get("/style.css").body;
    assert!(css.contains(".chat"), "the stylesheet has the chat");
}

// ---- R6: the composer without script --------------------------------------------------------------

/// R6, R12: without JavaScript the composer's post is a navigation that ends back on the chat
/// (`/`), following at most a couple of redirects, from `/` or from a day's page.
#[test]
fn a_send_from_the_chat_without_script_comes_back_to_it() {
    if isolated_in(
        module_path!(),
        "a_send_from_the_chat_without_script_comes_back_to_it",
        None,
    ) {
        return;
    }
    let dir = transcripts();
    std::fs::create_dir_all(&dir).unwrap();
    // `iter listen` runs (this process): the turn goes to the inbox, nothing is asked
    std::fs::write(dir.join("listen.pid"), std::process::id().to_string()).unwrap();
    let yesterday = format!("/chat/{}", ymd(today() - Span::days(1)));
    for from in ["/", yesterday.as_str()] {
        let answer = post(
            "/voice/send",
            "text=Hello.",
            "navigate",
            Some(&format!("{ORIGIN}{from}")),
        );
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
        let mut location = answer.header("location").expect("a location").to_string();
        for _ in 0..2 {
            if location == "/" {
                break;
            }
            let next = get(&location);
            assert_eq!(
                next.status,
                StatusCode::SEE_OTHER,
                "{location}: {}",
                next.body
            );
            location = next.header("location").expect("a location").to_string();
        }
        assert_eq!(location, "/", "a send from {from} ends back on the chat");
    }
}

// ---- R7: the projects -----------------------------------------------------------------------------

/// R7: `/projects` is the old home: a card per organization with its projects, and a "No
/// organization" card for the others; the main nav starts with Projects (`/projects`), current
/// there. Fails today: no route, no nav entry.
#[test]
fn the_projects_page_groups_the_projects_by_organization() {
    if isolated_in(
        module_path!(),
        "the_projects_page_groups_the_projects_by_organization",
        None,
    ) {
        return;
    }
    use iter_core::models::{Organization, Project, Settings};
    let db = iter_core::db::Db::open(
        iter_core::config::config()
            .db_path()
            .expect("a scratch database path"),
    )
    .expect("opens");
    let org = db
        .insert(&Organization {
            name: "acme".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("organization inserts");
    let app = db
        .insert(&Project {
            organization_id: Some(org),
            ..iter_core::fixtures::project("app")
        })
        .expect("project inserts");
    let solo = iter_core::fixtures::add_project(&db, "solo");
    drop(db);

    let body = page("/projects").body;
    let main = main_of(&body);
    for marker in [
        "acme".to_string(),
        format!(r#"href="/org/{org}""#),
        format!(r#"href="/project/{app}""#),
        format!(r#"href="/project/{solo}""#),
        "No organization".to_string(),
    ] {
        assert!(main.contains(&marker), "{marker} on /projects: {main}");
    }
    let acme = main.find("acme").unwrap();
    let loose = main.find("No organization").unwrap();
    let app_at = main.find(&format!(r#"href="/project/{app}""#)).unwrap();
    let solo_at = main.find(&format!(r#"href="/project/{solo}""#)).unwrap();
    assert!(
        acme < app_at && app_at < loose && loose < solo_at,
        "app under acme, solo under No organization"
    );

    let nav_at = body.find(r#"aria-label="Main""#).expect("the main nav");
    let nav = &body[nav_at..nav_at + body[nav_at..].find("</nav>").expect("the nav closes")];
    let first = nav.find("<a ").map(|i| &nav[i..]).expect("a nav link");
    let first = &first[..first.find('>').unwrap()];
    assert!(
        first.contains(r#"href="/projects""#),
        "the nav starts with Projects: {nav}"
    );
    assert!(
        first.contains("aria-current"),
        "current on /projects: {first}"
    );
    assert!(
        text(&nav[..nav.find("</a>").unwrap()]).contains("Projects"),
        "labelled Projects: {nav}"
    );

    let home = page("/").body;
    let nav_at = home.find(r#"aria-label="Main""#).expect("the main nav");
    let link = tag_with(&home[nav_at..], r#"href="/projects""#);
    assert!(!link.contains("aria-current"), "not current on /: {link}");
}

// ---- R8, R13: /voice goes to the chat -----------------------------------------------------------

/// R8, R13: `/voice` (351's chat page, its Older pages too) is a 303 to `/`; the AI button is on
/// the chat (`id="voice"`, outside `<main>`), and its no-script link and the bottom chat's
/// maximize (on any other page) lead to `/`, not through `/voice`. `/voice/history` stays (the
/// bottom chat's scroll-back reads it). Fails at fe77535: `/voice` is 351's page (200), the
/// button and the maximize link to `/voice`. (Round 1 asked for 347's `id="voice-panel"` on `/`,
/// which 351 removed.)
#[test]
fn the_voice_page_sends_to_the_chat() {
    if isolated_in(module_path!(), "the_voice_page_sends_to_the_chat", None) {
        return;
    }
    three_days();
    for path in ["/voice", "/voice?before=2026-11-29%2F1130"] {
        let voice = get(path);
        assert_eq!(
            voice.status,
            StatusCode::SEE_OTHER,
            "{path}: {}",
            voice.body
        );
        assert_eq!(voice.header("location"), Some("/"), "{path}");
    }
    for path in ["/".to_string(), format!("/chat/{}", ymd(today()))] {
        let body = page(&path).body;
        assert!(body.contains(r#"id="voice""#), "{path}: the AI button");
        let button = tag_with(&body, r#"id="voice-button""#);
        assert!(
            button.contains(r#"href="/""#),
            "{path}: the AI button's no-script link goes to the chat, /: {button}"
        );
    }
    let other = page("/settings").body;
    let maximize = tag_with(&other, "data-voice-maximize");
    assert!(
        maximize.contains(r#"href="/""#),
        "the bottom chat's maximize opens the chat, /: {maximize}"
    );
    let button = tag_with(&other, r#"id="voice-button""#);
    assert!(button.contains(r#"href="/""#), "{button}");
    let history = get("/voice/history");
    assert_eq!(
        history.status,
        StatusCode::OK,
        "the bottom chat's history stays"
    );
}

// ---- R11: the day page is 351's chat page ---------------------------------------------------------

/// R11: `/` and `/chat/<day>` are 351's chat page: the frame's chat page (`#voice` says
/// `data-page="voice"`, no bottom chat `#voice-chat`, no site footer), a `[data-voice-page]`
/// element holding the `[data-voice-log]` with the day's sessions and, last, the band; the days
/// sidebar and the ticks are on the page too. No Older/Newer paging: the day pages replace it.
/// Fails at fe77535: the day page is this branch's own (`.chat`), without `data-voice-page`.
#[test]
fn the_day_page_is_the_chat_page_of_351() {
    if isolated_in(module_path!(), "the_day_page_is_the_chat_page_of_351", None) {
        return;
    }
    let [today, yesterday, _] = three_days();
    for path in [
        "/".to_string(),
        format!("/chat/{}", ymd(today)),
        format!("/chat/{}", ymd(yesterday)),
    ] {
        let body = page(&path).body;
        let main = main_of(&body);
        assert!(
            main.contains("data-voice-page"),
            "{path}: no [data-voice-page] (voice.js's page): {main}"
        );
        let chat = element_with(main, "data-voice-page");
        assert!(
            chat.contains("data-voice-log"),
            "{path}: the log is inside [data-voice-page]: {chat}"
        );
        assert!(
            !session_ids(element_with(chat, "data-voice-log")).is_empty(),
            "{path}: the day's sessions are in the log"
        );
        let form = element_with(chat, "data-voice-page-send");
        let after = chat[chat.find(form).expect("the band") + form.len()..].trim();
        assert!(
            after.starts_with("</") && !after[2..].contains('<'),
            "{path}: the band is the last thing of [data-voice-page]: {after}"
        );
        composer_is_the_band(main);
        let voice = tag_with(&body, r#"id="voice""#);
        assert!(
            voice.contains(r#"data-page="voice""#),
            "{path}: #voice does not say it is on the chat page: {voice}"
        );
        assert!(
            !body.contains(r#"id="voice-chat""#),
            "{path}: the chat page carries the bottom chat too"
        );
        assert!(
            !body.contains(r#"class="site-foot""#),
            "{path}: the chat page shows the site footer"
        );
        assert!(body.contains("data-chat-index"), "{path}: the ticks");
        assert!(body.contains(r#"aria-label="Days""#), "{path}: the days");
        for paging in [
            "data-voice-older",
            "/voice?before=",
            r#"rel="prev""#,
            r#"rel="next""#,
            "voice-pages",
        ] {
            assert!(
                !main.contains(paging),
                "{path}: 351's Older/Newer paging ({paging}) is still there: {main}"
            );
        }
    }
}

/// R11: on the newest day the open conversation goes on live (voice.js's page renders it), on an
/// older day it does not: the older day's `[data-voice-page]` carries `data-voice-before` (what
/// voice.js reads as "not the newest page"), the newest day's (`/` and its own URL) does not.
/// Fails at fe77535: no `[data-voice-page]` at all.
#[test]
fn only_the_newest_day_goes_on_live() {
    if isolated_in(module_path!(), "only_the_newest_day_goes_on_live", None) {
        return;
    }
    let [today, yesterday, older] = three_days();
    for (path, newest) in [
        ("/".to_string(), true),
        (format!("/chat/{}", ymd(today)), true),
        (format!("/chat/{}", ymd(yesterday)), false),
        (format!("/chat/{}", ymd(older)), false),
    ] {
        let body = page(&path).body;
        let tag = tag_with(main_of(&body), "data-voice-page");
        assert_eq!(
            !tag.contains("data-voice-before"),
            newest,
            "{path}: the newest day ({newest}) goes on live, an older one not: {tag}"
        );
    }
}

/// R11: a day shows all its sessions, however many (no page of ten as `/voice` had): forty
/// conversations on one day are all on its page, oldest first.
#[test]
fn a_long_day_shows_every_session() {
    if isolated_in(module_path!(), "a_long_day_shows_every_session", None) {
        return;
    }
    let dir = transcripts();
    let day = today() - Span::days(2);
    for n in 0..40u32 {
        let start = day.and_hms_opt(n / 4, (n % 4) * 15, 0).unwrap();
        transcript(
            &dir,
            start,
            &start.format("%H%M").to_string(),
            None,
            &[
                (0, "user", &format!("words {n:02}")),
                (2, "iter", &format!("reply {n:02}")),
            ],
        );
    }
    let body = page("/").body;
    let main = main_of(&body);
    let places: Vec<usize> = (0..40)
        .map(|n| {
            main.find(&format!("words {n:02}"))
                .unwrap_or_else(|| panic!("words {n:02} on the day's page"))
        })
        .collect();
    assert!(places.windows(2).all(|w| w[0] < w[1]), "oldest first");
    assert_eq!(session_ids(main).len(), 40, "an anchor per session");
}

// ---- round 3 (R23): a session's divider is its time -----------------------------------------------

/// R23 (round 3): each session of the day begins with its time only, `09:05` (the day is the
/// page's): the anchor's text is exactly `HH:MM`, no date. Fails today: it says `2026-11-30 09:05`.
#[test]
fn a_session_divider_shows_only_its_time() {
    if isolated_in(
        module_path!(),
        "a_session_divider_shows_only_its_time",
        None,
    ) {
        return;
    }
    three_days();
    let body = page("/").body;
    let log = element_with(main_of(&body), "data-voice-log");
    for (id, time) in [
        ("s-0905", "09:05"),
        ("s-1430", "14:30"),
        ("s-1430-2", "14:30"),
    ] {
        let anchor = element_with(log, &format!(r#"id="{id}""#));
        assert_eq!(
            text(anchor),
            time,
            "the divider of {id} says only its time: {anchor}"
        );
    }
}

// ---- task 372 (R1): the day page says its day ------------------------------------------------------

/// Task 372, R1: the chat page's `[data-voice-page]` says the day it shows in
/// `data-voice-day="YYYY-MM-DD"`, so voice.js can tell a conversation of a later day (started
/// today while `/` still shows yesterday) from one of the page's own: on `/` (the newest day, also
/// when that is yesterday) and on every `/chat/<day>`; the empty `/` (no conversations at all)
/// shows no day and has none. Fails today: the attribute does not exist.
#[test]
fn the_day_page_says_its_day() {
    if isolated_in(module_path!(), "the_day_page_says_its_day", None) {
        return;
    }
    let day_of = |path: &str| -> Option<String> {
        let body = page(path).body;
        let tag = tag_with(main_of(&body), "data-voice-page").to_string();
        tag.split(r#"data-voice-day=""#)
            .nth(1)
            .map(|rest| rest[..rest.find('"').expect("a closed value")].to_string())
    };
    assert_eq!(day_of("/"), None, "the empty / shows no day");
    // the bug's morning: yesterday is the newest day with transcripts, so / shows it
    let yesterday = today() - Span::days(1);
    transcript(
        &transcripts(),
        at(yesterday, 7, 0),
        "0700",
        None,
        &[(0, "user", "Early words")],
    );
    assert_eq!(day_of("/"), Some(ymd(yesterday)), "/ shows yesterday");
    let [today, yesterday, older] = three_days();
    for (path, day) in [
        ("/".to_string(), today),
        (format!("/chat/{}", ymd(today)), today),
        (format!("/chat/{}", ymd(yesterday)), yesterday),
        (format!("/chat/{}", ymd(older)), older),
    ] {
        assert_eq!(
            day_of(&path),
            Some(ymd(day)),
            "{path} says the day it shows"
        );
    }
}
