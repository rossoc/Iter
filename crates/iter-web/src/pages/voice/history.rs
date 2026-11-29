//! `GET /voice/history[?before=<cursor>]`: the past conversations, newest first, both sides of
//! each, [`PAGE`] at a time; `before` is the cursor of the next, older page (`null` on the last).

use super::{PAGE, conversation_json, transcripts};
use crate::{assets::json, prelude::*};
use iter_core::voice::transcript::history;

#[query_params(error = bad_request)]
pub(super) struct HistoryQuery {
    pub before: Option<String>,
}

#[route(GET "/voice/history")]
pub(super) async fn history_json(cx: &Cx) -> Result<Response> {
    let query = query_params::<HistoryQuery>(cx)?;
    let page = history(&transcripts()?, query.before.as_deref(), PAGE)?;
    let conversations: Vec<serde_json::Value> =
        page.conversations.iter().map(conversation_json).collect();
    let body = serde_json::json!({
        "conversations": conversations,
        "before": page.before,
    });
    json(cx, body.to_string(), true)
}
