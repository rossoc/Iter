//! `POST /voice/send` (field `text`): a typed turn of the same conversation as the voice. While
//! `iter listen` runs it goes to the loop's inbox (the loop writes, answers and speaks it); else
//! the server asks the voice agent itself on a thread of its own (`iter_core::voice::ask`) and
//! the request returns at once. A form's navigation comes back to the chat, `/` (303), where the
//! turn shows in the newest day; a script's
//! `fetch` gets `{"ok": true}`. Same-origin only, as every POST (`layers/guard.rs`).

use super::{navigation, transcripts};
use crate::{assets::json, layers::errors::refused, prelude::*};
use iter_core::voice::{ask::Ask, inbox, listen_state};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The model of the voice agent, as `iter listen`'s default.
const MODEL: &str = "haiku";

/// The typed turns asked and not answered yet.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
/// One typed turn at a time: a second waits, then joins the conversation the first opened.
static TURN: Mutex<()> = Mutex::new(());
/// Why the last typed turn failed; cleared by the next one.
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Whether a typed turn waits for its reply.
pub(crate) fn in_flight() -> bool {
    IN_FLIGHT.load(Ordering::SeqCst) > 0
}

/// Resolves once no typed turn waits for its reply (its reply then in the transcript): `iter
/// serve` waits on it after Ctrl-C (task 353). Polls, so it never blocks a runtime thread.
pub(crate) async fn answered() {
    while in_flight() {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

pub(super) fn last_error() -> Option<String> {
    LAST_ERROR.lock().map(|e| e.clone()).unwrap_or_default()
}

#[derive(Deserialize)]
pub(super) struct SendForm {
    #[serde(default)]
    text: String,
}

#[route(POST "/voice/send")]
pub(super) async fn send(cx: &Cx, Form(form): Form<SendForm>) -> Result<Response> {
    let text = form.text.trim();
    if text.is_empty() {
        return Err(bad_request("Type something to send.").into());
    }
    let dir = transcripts()?;
    if listen_state::running(&dir).is_some() {
        inbox::put(&dir, text)?;
    } else {
        // the instruction now: a missing one is said to the user, not lost on a thread
        let instruction = iter_core::voice::instruction(&*fresh_db()?).map_err(refused)?;
        ask_in_background(dir, instruction, text.to_string());
    }
    if navigation(cx) {
        return Err(see_other("/").into());
    }
    json(cx, serde_json::json!({ "ok": true }).to_string(), false)
}

/// Asks the voice agent `said` on a thread; its failure is kept for `/voice/now`.
fn ask_in_background(dir: PathBuf, instruction: String, said: String) {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    let at = now();
    std::thread::spawn(move || {
        let result = {
            let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
            Ask {
                transcripts: &dir,
                program: Path::new("claude"),
                model: MODEL,
                instruction: &instruction,
            }
            .turn(at, &said)
        };
        if let Ok(mut last) = LAST_ERROR.lock() {
            *last = result.err().map(|e| e.to_string());
        }
        IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    });
}
