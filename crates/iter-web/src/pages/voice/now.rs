//! `GET /voice/now`: what the panel's Send and Talk show while open, polled about every 1.5 s.
//! `listening` (an `iter listen` holds its pid file), the open conversation (the newest, its last
//! line within `CLOSE_AFTER`), `thinking` (a reply is due: a typed turn is asked, or the loop runs
//! and the user spoke last), the last line of `listen.log` (why a loop the web started stopped)
//! and the error of the last typed turn, if it failed. Also `starting` (the loop this server
//! started is loading, Stop stops it) and `exited` ("listen exited" when a loop died leaving its
//! pid file, which is removed, until the next start).
//!
//! Task 351 adds what the AI button shows, polled every 5 s even with the chat closed:
//! `activity` (`idle`, `listening`, `thinking`, `talking`, `paused` or, task 358, `ingesting`: the
//! closing wiki ingest of a conversation runs; a typed turn in flight is
//! thinking, a running loop with the pause flag is paused, else what the running loop wrote in
//! `listen.state`, `listening` when it wrote nothing; with no loop, `ingesting` while a detached closing ingest
//! holds `ingest.pid` (R32), else `idle`) and `waiting` (how many agents wait for an answer).
//!
//! Task 358 (R28): `GET /voice/level`, the microphone's level the running loop writes to
//! `listen.level` (0 to 1, 0 with no file), polled every 150 ms while the chat's mic mode shows.

use super::{conversation_json, send, talk, transcripts};
use crate::{assets::json, prelude::*};
use iter_core::agent::state::awaiting_count;
use iter_core::tmux::TmuxClient;
use iter_core::voice::transcript::{Conversation, Who, latest};
use iter_core::voice::{CLOSE_AFTER, listen_state};
use std::path::Path;

/// The newest conversation, if its last line is recent enough for a turn to join it.
pub(super) fn open_conversation(dir: &Path) -> Result<Option<Conversation>> {
    let close_after = chrono::Duration::from_std(CLOSE_AFTER).expect("ten minutes");
    let now = now();
    Ok(latest(dir)?.filter(|c| now - c.last_at() < close_after))
}

/// Whether a reply is due: a typed turn is asked, or the loop runs and the user spoke last in
/// the `open` conversation.
fn thinking(dir: &Path, open: Option<&Conversation>) -> bool {
    let user_last = open
        .and_then(|c| c.lines.last())
        .is_some_and(|l| l.who == Who::User);
    send::in_flight() || (listen_state::running(dir).is_some() && user_last)
}

/// The last line of `listen.log` with words in it.
fn last_log_line(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(listen_state::log_file(dir)).ok()?;
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(String::from)
}

/// What the AI button animates (R8).
fn activity(dir: &Path, listening: bool) -> &'static str {
    if send::in_flight() {
        return "thinking";
    }
    if listening && listen_state::is_paused(dir) {
        // asked to pause: paused at once, before the loop's next item writes it
        return listen_state::Activity::Paused.word();
    }
    match listen_state::activity(dir) {
        Some(a) => a.word(),
        None if listening => "listening",
        // R32: the closing ingest outlives the loop that handed it the conversation
        None if listen_state::ingesting(dir) => listen_state::Activity::Ingesting.word(),
        None => "idle",
    }
}

#[route(GET "/voice/now")]
pub(super) async fn now_json(cx: &Cx) -> Result<Response> {
    let dir = transcripts()?;
    let exited = talk::exited(&dir);
    let listening = listen_state::running(&dir).is_some();
    let starting = talk::starting(&dir);
    let open = open_conversation(&dir)?;
    let thinking = thinking(&dir, open.as_ref());
    let waiting = awaiting_count(&fresh_db()?, &TmuxClient::system());
    let body = serde_json::json!({
        "activity": activity(&dir, listening),
        "waiting": waiting,
        "listening": listening,
        "starting": starting,
        "exited": (exited && !listening && !starting).then_some("listen exited"),
        "thinking": thinking,
        "conversation": open.as_ref().map(conversation_json),
        "log": last_log_line(&dir),
        "error": send::last_error(),
    });
    json(cx, body.to_string(), true)
}

#[route(GET "/voice/level")]
pub(super) async fn level_json(cx: &Cx) -> Result<Response> {
    let level = listen_state::level(&transcripts()?);
    let body = serde_json::json!({ "level": (f64::from(level) * 1000.0).round() / 1000.0 });
    json(cx, body.to_string(), true)
}
