//! The voice panel's routes (task 347): `/voice` (a 303 to the chat at `/`, which is the page
//! without script since task 358), `/voice/history` (the past conversations as JSON, newest
//! first, a page at a time), `/voice/now` (whether `iter listen` runs, the open conversation, a
//! reply being thought), `/voice/heard` (the words heard so far, task 357), `/voice/send` (a typed
//! turn) and `/voice/listen/start|stop|pause|resume`. The panel itself is in `ui/voice.rs` and
//! `ui/voice.js`; the transcripts, the inbox and the pid file in `iter_core::voice`.

use crate::prelude::*;
use iter_core::voice::transcript::{Conversation, Who};
use std::path::PathBuf;

pub mod heard;
pub mod history;
pub mod now;
pub mod page;
pub mod send;
pub mod talk;

pub fn routes(builder: RouterBuilder) -> RouterBuilder {
    builder
        .route(page::voice_page)
        .route(history::history_json)
        .route(now::now_json)
        .route(heard::heard_json)
        .route(send::send)
        .route(talk::start)
        .route(talk::stop)
        .route(talk::pause)
        .route(talk::resume)
}

/// The conversations of a history page.
pub const PAGE: usize = 20;

/// The transcripts folder (`transcripts_dir` in `iter.yaml`).
pub(crate) fn transcripts() -> Result<PathBuf> {
    Ok(iter_core::config::config().transcripts_dir()?)
}

/// A conversation as the panel reads it: `{id, started, session, lines: [{at, who, text}]}`.
fn conversation_json(c: &Conversation) -> serde_json::Value {
    let lines: Vec<serde_json::Value> = c
        .lines
        .iter()
        .map(|l| {
            serde_json::json!({
                "at": l.at.format("%H:%M:%S").to_string(),
                "who": match l.who {
                    Who::User => "user",
                    Who::Iter => "iter",
                },
                "text": l.text,
            })
        })
        .collect();
    serde_json::json!({
        "id": c.id,
        "started": c.started.format("%Y-%m-%d %H:%M").to_string(),
        "session": c.session,
        "lines": lines,
    })
}

/// Whether the request is a form's navigation (a page without script), not a script's `fetch`.
fn navigation(cx: &Cx) -> bool {
    topcoat::router::request::headers(cx)
        .get("sec-fetch-mode")
        .and_then(|v| v.to_str().ok())
        == Some("navigate")
}
