//! `GET /voice`: the voice panel without script: a Send form, then the past conversations
//! newest first with a link to the older page.

use super::{PAGE, history::HistoryQuery, now::open_conversation, transcripts};
use crate::prelude::*;
use iter_core::voice::{listen_state, transcript::history};

#[page("/voice")]
pub(super) async fn voice_page(cx: &Cx) -> Result<impl View> {
    let query = query_params::<HistoryQuery>(cx)?;
    let dir = transcripts()?;
    let page = history(&dir, query.before.as_deref(), PAGE)?;
    let listening = listen_state::running(&dir).is_some();
    let open = open_conversation(&dir)?.is_some();
    let older = page
        .before
        .as_deref()
        .map(|c| page_url("/voice", &[("before", Some(c))]));
    let newer = query.before.is_some();
    Ok(view! {
        frame(
            title: &["Voice"],
            page_header(title: "Voice", kicker: Kicker::Eyebrow("Conversations"))
            lede(
                if listening { "iter listen is running." } else { "iter listen is not running." }
                if open { " A conversation is open: a message joins it." } else { " A message starts a new conversation." }
            )
            <form class="form voice-page-send" method="post" action="/voice/send">
                textarea(name: "text", label: "Message", value: "", required: true)
                <div class="actions"><button type="submit" class="button primary">"Send"</button></div>
            </form>
            <h2>"History"</h2>
            if page.conversations.is_empty() {
                empty_line("No conversations yet.")
            } else {
                voice_history(conversations: &page.conversations)
            }
            <nav class="voice-pages" aria-label="Pages">
                if newer {
                    <a class="u" href="/voice">"Newest"</a>
                }
                if let Some(older) = older.as_deref() {
                    <a class="u" href=(older) rel="next">"Older"</a>
                }
            </nav>
        )
    })
}
