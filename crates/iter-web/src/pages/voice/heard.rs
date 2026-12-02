//! `GET /voice/heard` (task 357): `{"text": ...}`, the running loop's draft of what the user is
//! saying (`<transcripts>/listen.heard`), `""` with no loop, no draft, or the loop paused. Only
//! files are read (no tmux, no database), so voice.js can poll it every 400 ms while it listens.

use super::transcripts;
use crate::{assets::json, prelude::*};
use iter_core::voice::listen_state;

#[route(GET "/voice/heard")]
pub(super) async fn heard_json(cx: &Cx) -> Result<Response> {
    let body = serde_json::json!({ "text": listen_state::heard(&transcripts()?) });
    json(cx, body.to_string(), true)
}
