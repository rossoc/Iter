//! Task 358: the chat is the home page. `/` shows the voice conversations of the newest day that
//! has any (`/chat/{YYYY-MM-DD}` any other day): a sidebar of days, the day's sessions stacked
//! oldest first, a column of ticks to jump between them, and a composer posting to
//! `/voice/send`. The projects grouped by organization (the old home) move to `/projects`, a nav
//! entry; `/voice` sends to `/`.
//!
//! Like `voice_tests`, each test runs again in a child process whose config folder (and so the
//! transcripts folder and the database) is a scratch one; transcripts are written with
//! `voice_tests::transcript`.
//!
//! The markup `chat.js` works on (and `tests/chat_js/harness.js` builds) is pinned here too: the
//! index is a `[data-chat-index]` of `<a href="#s-…">`, each session a
//! `<section id="s-…" class="chat-session">`, the
//! composer a `form[data-chat-composer]`.

use super::toast_tests::{Answer, get, isolated_in, post};
use super::voice_tests::{tag_with, transcript, transcripts};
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

/// The section `<section … id="<id>" …>…</section>`.
fn section<'a>(html: &'a str, id: &str) -> &'a str {
    let marker = format!(r#"id="{id}""#);
    let at = html
        .find(&marker)
        .unwrap_or_else(|| panic!("a section {marker}"));
    let open = html[..at].rfind('<').expect("inside a tag");
    assert!(
        html[open..].starts_with("<section"),
        "{id} is a <section>: {}",
        &html[open..=at + marker.len()]
    );
    let close = at + html[at..].find("</section>").expect("a closed section");
    &html[open..close]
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
/// composer posts to `/voice/send` (field `text`), marked `data-chat-composer` for `chat.js`. The
/// old home's heading is gone. Fails today: `/` is the grid of organizations.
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
    let form = tag_with(main, r#"action="/voice/send""#);
    assert!(form.starts_with("<form"), "{form}");
    assert!(form.contains(r#"method="post""#), "{form}");
    assert!(form.contains("data-chat-composer"), "{form}");
    assert!(main.contains(r#"name="text""#), "the composer's field");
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

/// R1: no transcripts at all: an empty state, and still the composer to start one.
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
    let form = tag_with(main, r#"action="/voice/send""#);
    assert!(form.contains("data-chat-composer"), "{form}");
    assert!(!main.contains(r#"<section id="s-"#), "no session");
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

/// R4: every session of the day, oldest first, is a `<section id="s-HHMM[-n]">` with its time as
/// heading; its turns are bubbles, each with the class `user` or `iter`, in the order said.
/// Fails today: no such page.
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
    let ids = ["s-0905", "s-1430", "s-1430-2"];
    let places: Vec<usize> = ids
        .iter()
        .map(|id| {
            main.find(&format!(r#"id="{id}""#))
                .unwrap_or_else(|| panic!("a section {id}: {main}"))
        })
        .collect();
    assert!(
        places[0] < places[1] && places[1] < places[2],
        "oldest first: {places:?}"
    );
    assert_eq!(
        all_at(main, "<section").len(),
        3,
        "one section per session: {main}"
    );

    let first = section(main, "s-0905");
    assert!(
        first[..first.find('>').unwrap()].contains("chat-session"),
        "a session is a section.chat-session (chat.js watches those): {first}"
    );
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

    let second = section(main, "s-1430-2");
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

/// R6: without JavaScript the composer's post is a navigation that ends back on the chat (`/`),
/// following at most a couple of redirects.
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
    let answer = post(
        "/voice/send",
        "text=Hello.",
        "navigate",
        Some(&format!("{ORIGIN}/")),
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
    assert_eq!(location, "/", "the send ends back on the chat");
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

// ---- R8: /voice goes to the chat ------------------------------------------------------------------

/// R8: `/voice` (the old no-JS voice page) is a 303 to `/`; the floating voice button is still on
/// every page, the chat included, and its no-JS link still leads somewhere.
#[test]
fn the_voice_page_sends_to_the_chat() {
    if isolated_in(module_path!(), "the_voice_page_sends_to_the_chat", None) {
        return;
    }
    three_days();
    let voice = get("/voice");
    assert_eq!(voice.status, StatusCode::SEE_OTHER, "{}", voice.body);
    assert_eq!(voice.header("location"), Some("/"));
    for path in ["/".to_string(), format!("/chat/{}", ymd(today()))] {
        let body = page(&path).body;
        assert!(body.contains(r#"id="voice""#), "{path}: the voice button");
        assert!(body.contains(r#"id="voice-panel""#), "{path}: its panel");
    }
    let history = get("/voice/history");
    assert_eq!(history.status, StatusCode::OK, "the panel's history stays");
}
