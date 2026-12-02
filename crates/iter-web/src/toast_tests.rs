//! Tests of the notification toasts: the flash cookie a POST sets, the
//! refused navigational POST sent back with an error flash, the toast region and its assets.
//!
//! They go through the real router in a scratch config folder (`testutil`): a POST to
//! `/settings` writes the config file.

use super::testutil::{Answer, ORIGIN, get, isolated_in, post};
use topcoat::router::StatusCode;

/// A valid settings form, toasts on for `seconds`.
fn settings_form(notifications: bool, seconds: &str) -> String {
    let mut body = String::from(
        "editor=nvim&pause_gap_minutes=17&status=queue&branch_template=feat%2F%7Btask%7D\
         &default_branch=main&github_project=&tmux=on&auto_branch=on",
    );
    if notifications {
        body.push_str("&notifications=on");
    }
    body.push_str("&notification_seconds=");
    body.push_str(seconds);
    body
}

/// [`isolated_in`] for a test of this file.
fn isolated(name: &str, yaml: Option<&str>) -> bool {
    isolated_in(module_path!(), name, yaml)
}

/// The one cookie set (the flash): its decoded value and its attributes, lowercased.
fn flash(answer: &Answer) -> (String, String) {
    let cookies = answer.cookies();
    assert_eq!(
        cookies.len(),
        1,
        "one flash cookie is set ({} {:?})",
        answer.status,
        answer.headers
    );
    let (pair, attributes) = cookies[0].split_once(';').unwrap_or((cookies[0], ""));
    let value = pair.split_once('=').map_or("", |(_, v)| v);
    (percent_decode(value), attributes.to_ascii_lowercase())
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = text.get(i + 1..i + 3);
        if bytes[i] == b'%'
            && let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The settings form posted from the settings page, as a tab does.
fn post_settings(form: &str) -> Answer {
    post(
        "/settings",
        form,
        "navigate",
        Some("http://127.0.0.1:3000/settings"),
    )
}

/// The inline error box stays in `<main>` and the toast, outside it, carries `message`.
fn assert_inline_and_toast(page: &Answer, message: &str) {
    let (start, end) = (page.body.find("<main"), page.body.find("</main>"));
    let main = &page.body[start.expect("main")..end.expect("main")];
    assert!(main.contains(message), "the inline error box: {main}");
    assert!(
        page.outside_main().contains(message),
        "the toast carries the message"
    );
}

/// The flash of a saved form: cookie attributes right and a message that is no error.
fn assert_success_flash(saved: &Answer) {
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    let (value, attributes) = flash(saved);
    assert_flash_cookie_attributes(&attributes);
    assert!(
        !value.trim().is_empty() && !value.to_lowercase().contains("error"),
        "a success message: {value:?}"
    );
}

fn assert_flash_cookie_attributes(attributes: &str) {
    for wanted in ["path=/", "samesite=strict", "max-age=60"] {
        assert!(attributes.contains(wanted), "{wanted} in {attributes:?}");
    }
    assert!(
        !attributes.contains("httponly"),
        "toast.js reads it: {attributes:?}"
    );
}

/// A refused POST that touches nothing: `x` is not a task id, so the answer is a 400.
const REFUSED: &str = "/task/x/edit";

/// a saved form redirects (303) and the answer sets the short-lived, script-readable
/// flash cookie with a success message. It goes back to the bare `/settings`: the toast says
/// the save, so no `?saved=1` query is left in the address bar.
#[test]
fn a_saved_form_redirects_with_a_success_flash() {
    if isolated("a_saved_form_redirects_with_a_success_flash", None) {
        return;
    }
    let saved = post_settings(&settings_form(true, "5"));
    assert_success_flash(&saved);
    assert_eq!(saved.header("location"), Some("/settings"));
}

/// a POST refused with a 400 from a form goes back (303) to the same-origin page it came
/// from, with an error flash carrying the refusal's own message; a script's `fetch` still
/// gets the 400 and its message, and no cookie.
#[test]
fn a_refused_form_goes_back_with_an_error_flash() {
    if isolated("a_refused_form_goes_back_with_an_error_flash", None) {
        return;
    }
    let from = "http://127.0.0.1:3000/task/1/edit";

    let fetched = post(REFUSED, "name=x", "cors", Some(from));
    assert_eq!(fetched.status, StatusCode::BAD_REQUEST, "{}", fetched.body);
    assert!(fetched.cookies().is_empty(), "{:?}", fetched.headers);
    let message = fetched.body.trim().to_string();
    assert!(!message.is_empty(), "the refusal says why");

    let navigated = post(REFUSED, "name=x", "navigate", Some(from));
    assert_eq!(
        navigated.status,
        StatusCode::SEE_OTHER,
        "{}",
        navigated.body
    );
    let location = navigated.header("location").unwrap_or_default();
    assert!(
        location == from || location == "/task/1/edit",
        "back to the page it came from: {location:?}"
    );
    let (value, attributes) = flash(&navigated);
    assert_flash_cookie_attributes(&attributes);
    assert!(value.contains("error"), "an error flash: {value:?}");
    let said = message.strip_prefix("bad request: ").unwrap_or(&message);
    assert!(
        value.contains(said),
        "the flash carries the refusal {said:?}: {value:?}"
    );
}

/// without a `Referer`, or with one from another site, there is nowhere safe to
/// go back to, and the refusal stays the bare 400 page (no open redirect).
#[test]
fn a_refused_form_without_a_same_origin_referer_is_not_redirected() {
    if isolated(
        "a_refused_form_without_a_same_origin_referer_is_not_redirected",
        None,
    ) {
        return;
    }
    for referer in [
        None,
        Some("http://evil.example/task/1/edit"),
        Some("https://127.0.0.1:3000/task/1/edit"),
        Some("http://127.0.0.1:9999/task/1/edit"),
    ] {
        let answer = post(REFUSED, "name=x", "navigate", referer);
        assert_eq!(
            answer.status,
            StatusCode::BAD_REQUEST,
            "referer {referer:?}"
        );
        assert!(answer.header("location").is_none(), "referer {referer:?}");
    }
}

const OFF: &str = "notifications:\n  enabled: false\n  seconds: 5\n";

/// Task 333, R4 (replaces "turned off there is no cookie and no toast"): with `enabled: false`
/// a saved form still sets the success cookie (toast.js decides: said to a screen reader, not
/// shown), and a refused form still echoes its error in the toast region (errors always show).
/// Fails today: the layer returns early when off, and the frame has no region.
#[test]
fn turned_off_a_save_still_sets_the_success_cookie() {
    if isolated("turned_off_a_save_still_sets_the_success_cookie", Some(OFF)) {
        return;
    }
    assert_success_flash(&post_settings(&settings_form(false, "5")));

    let refused = post_settings(&settings_form(false, "5").replace("editor=nvim", "editor="));
    assert_eq!(refused.status, StatusCode::OK);
    assert_inline_and_toast(&refused, "Editor cannot be empty.");
}

/// Task 333, R4: with `enabled: false` a refused navigational POST is not sent back with an
/// error flash: it keeps its 400 (the form's error box is the feedback). Passes today (a guard).
#[test]
fn turned_off_a_refused_form_is_not_redirected() {
    if isolated("turned_off_a_refused_form_is_not_redirected", Some(OFF)) {
        return;
    }
    let refused = post(
        REFUSED,
        "name=x",
        "navigate",
        Some("http://127.0.0.1:3000/task/1/edit"),
    );
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    assert!(refused.header("location").is_none());
    assert!(refused.cookies().is_empty(), "{:?}", refused.headers);
}

/// Task 333, R4: with `enabled: false` every framed page still has the live toast region, marked
/// `data-enabled="false"`, and loads `/toast.js` (errors always show; a success is still said).
/// Fails today: the frame leaves both out when off.
#[test]
fn turned_off_every_page_still_has_the_region_and_its_script() {
    if isolated(
        "turned_off_every_page_still_has_the_region_and_its_script",
        Some(OFF),
    ) {
        return;
    }
    for path in ["/settings", "/agents", "/boards"] {
        let page = get(path);
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
        let frame = page.outside_main();
        let at = frame
            .find("id=\"toasts\"")
            .unwrap_or_else(|| panic!("{path}: the toast region is there when off"));
        let open = frame[..at].rfind('<').expect("inside a tag");
        let close = at + frame[at..].find('>').expect("a closed tag");
        let tag = &frame[open..=close];
        assert!(
            tag.contains("aria-live"),
            "{path}: the region is live: {tag}"
        );
        assert!(
            tag.contains("data-enabled=\"false\""),
            "{path}: the region says the toasts are off: {tag}"
        );
        assert!(
            page.body.contains("<script src=\"/toast.js\""),
            "{path}: loads toast.js when off"
        );
    }
}

/// Task 333, R4: with the toasts off the settings page has no "Saved." notice either (a save is
/// said by the toast region), and the checkbox's hint says errors still show.
#[test]
fn turned_off_the_settings_page_has_no_saved_notice() {
    if isolated(
        "turned_off_the_settings_page_has_no_saved_notice",
        Some(OFF),
    ) {
        return;
    }
    let page = get("/settings");
    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.body.contains("id=\"saved\""), "no inline notice");
    assert!(
        page.body.to_lowercase().contains("errors still show"),
        "the notifications hint says errors still show when off"
    );
}

/// every framed page has the top-right toast region, announced
/// (`aria-live`), with the configured seconds as a `data-` attribute, and loads `/toast.js`,
/// which is served and defines `window.iterToast`; the stylesheet has the two kinds.
#[test]
fn every_page_has_the_toast_region_and_its_script() {
    if isolated(
        "every_page_has_the_toast_region_and_its_script",
        Some("notifications:\n  enabled: true\n  seconds: 7\n"),
    ) {
        return;
    }
    let pages = ["/settings", "/agents", "/boards"].map(|path| (path, get(path)));
    for (path, page) in &pages {
        assert_eq!(page.status, StatusCode::OK, "{path}: {}", page.body);
    }
    for (path, page) in &pages {
        let frame = page.outside_main();
        // the search palette has a live region already: the toasts' is the one with the seconds
        let at = frame
            .find("data-seconds=\"7\"")
            .unwrap_or_else(|| panic!("{path}: the configured seconds on the region"));
        let open = frame[..at].rfind('<').expect("inside a tag");
        let close = at + frame[at..].find('>').expect("a closed tag");
        assert!(
            frame[open..close].contains("aria-live"),
            "{path}: the region is live: {}",
            &frame[open..=close]
        );
        // task 333: the region says the toasts are on (toast.js shows a success)
        assert!(
            frame[open..close].contains("data-enabled=\"true\""),
            "{path}: the region says the toasts are on: {}",
            &frame[open..=close]
        );
        assert!(
            page.body.contains("<script src=\"/toast.js\""),
            "{path}: loads toast.js"
        );
    }

    let settings = get("/settings");
    assert!(settings.body.contains("name=\"notifications\""));
    assert!(settings.body.contains("name=\"notification_seconds\""));

    let script = get("/toast.js");
    assert_eq!(script.status, StatusCode::OK);
    assert!(
        script
            .header("content-type")
            .is_some_and(|t| t.starts_with("text/javascript"))
    );
    assert!(script.body.contains("iterToast"));

    let css = get("/style.css").body;
    assert!(css.contains(".toast.ok") && css.contains(".toast.error"));
}

/// a form sent back with an error also raises a red toast with the same message, beside
/// the inline error box (which stays, in `<main>`).
#[test]
fn a_form_error_also_raises_a_toast() {
    if isolated("a_form_error_also_raises_a_toast", None) {
        return;
    }
    let refused = post_settings(&settings_form(true, "5").replace("editor=nvim", "editor="));
    assert_eq!(refused.status, StatusCode::OK);
    assert_inline_and_toast(&refused, "Editor cannot be empty.");
}

/// the save that turns the toasts on is told so with a blue toast: the layer reads
/// `notifications.enabled` after the handler has saved the new config.
#[test]
fn the_save_that_turns_toasts_on_shows_one() {
    if isolated(
        "the_save_that_turns_toasts_on_shows_one",
        Some("notifications:\n  enabled: false\n  seconds: 5\n"),
    ) {
        return;
    }
    assert_success_flash(&post_settings(&settings_form(true, "5")));
}

/// Task 333, R4 (replaces "the save that turns toasts off sets no cookie"): the save that turns
/// the toasts off still sets the success cookie; the next page's toast.js, now off, says it to a
/// screen reader without showing it. Fails today: no cookie when off.
#[test]
fn the_save_that_turns_toasts_off_still_sets_the_cookie() {
    if isolated(
        "the_save_that_turns_toasts_off_still_sets_the_cookie",
        Some("notifications:\n  enabled: true\n  seconds: 5\n"),
    ) {
        return;
    }
    assert_success_flash(&post_settings(&settings_form(false, "5")));
}

/// a refused daily-note edit raises the red toast like every other form: the message is
/// in the inline box (in `<main>`) and in the frame's toast region (outside it).
#[test]
fn a_refused_daily_note_raises_a_toast() {
    if isolated("a_refused_daily_note_raises_a_toast", None) {
        return;
    }
    // in the child: `$HOME` is the scratch folder, and the database is the scratch config's
    let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("a scratch home"));
    let notes = home.join("notes");
    let id = iter_core::app::App::open()
        .expect("opens")
        .db
        .insert(&iter_core::models::Project {
            notes_path: notes.display().to_string(),
            ..iter_core::fixtures::project("app")
        })
        .expect("project inserts");
    let day = iter_core::fixtures::day("2026-01-05");
    iter_core::notes::create(&notes, day).expect("the note exists");

    let path = format!("/project/{id}/notes/2026-01-05");
    let referer = format!("{ORIGIN}{path}?tab=edit");
    // front matter opened and never closed: `notes::check` refuses it
    let refused = post(
        &path,
        "text=---%0Atitle%3A+x%0A",
        "navigate",
        Some(&referer),
    );
    assert_eq!(refused.status, StatusCode::OK, "{}", refused.body);
    assert_inline_and_toast(&refused, "front matter is not closed");
}
