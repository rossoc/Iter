//! `GET /voice[?before=<cursor>]`: the full chat with the agent (task 351, R7), what the AI
//! button's Open chat opens. A page of conversations as one chat, oldest at the top and the
//! newest at the bottom, each read oldest to newest, the agent's lines on the left and the user's
//! on the right; then the composer. Without script: an Older link above, a Newer one below, and
//! the composer's Send (inside `<noscript>`) posts and comes back here. With `voice.js`
//! (`data-voice-page`): the AI button, on the composer's row, sends without leaving (R36), the
//! open conversation goes on live, and older conversations load when the page is scrolled to the
//! top. The page carries the AI button but not the bottom chat: it is the chat.

use super::{PAGE, history::HistoryQuery, now::open_conversation, transcripts};
use crate::prelude::*;
use iter_core::voice::{
    listen_state,
    transcript::{history, newer},
};

#[page("/voice")]
pub(super) async fn voice_page(cx: &Cx) -> Result<impl View> {
    let query = query_params::<HistoryQuery>(cx)?;
    let dir = transcripts()?;
    let page = history(&dir, query.before.as_deref(), PAGE)?;
    let listening = listen_state::running(&dir).is_some();
    let open = open_conversation(&dir)?.is_some();
    let older_cursor = page.before.clone();
    let older = older_cursor
        .as_deref()
        .map(|c| page_url("/voice", &[("before", Some(c))]));
    let newer = match query.before.as_deref() {
        Some(before) => Some(match newer(&dir, before, PAGE)? {
            Some(c) => page_url("/voice", &[("before", Some(c.as_str()))]),
            None => "/voice".to_string(),
        }),
        None => None,
    };
    let empty = page.conversations.is_empty();
    Ok(view! {
        frame(
            title: &["Chat"],
            chat_page: true,
            <section class="voice-page" data-voice-page="" if query.before.is_some() { data-voice-before="" }>
                page_header(title: "Chat", kicker: Kicker::Eyebrow("AI"))
                <p class="voice-page-status" data-voice-page-status="" role="status">
                    if listening { "iter listen is running." } else { "iter listen is not running." }
                    if open { " A conversation is open: a message joins it." } else { " A message starts a new conversation." }
                </p>
                if let Some(older) = older.as_deref() {
                    <nav class="voice-pages" aria-label="Older conversations">
                        <a class="u" href=(older) rel="prev" data-voice-older=(older_cursor.as_deref().unwrap_or_default())>"Older"</a>
                    </nav>
                }
                if empty {
                    empty_line("No conversations yet.")
                }
                voice_log(conversations: &page.conversations)
                if let Some(newer) = newer.as_deref() {
                    <nav class="voice-pages" aria-label="Newer conversations">
                        <a class="u" href=(newer) rel="next">"Newer"</a>
                    </nav>
                }
                // the composer is the page's band (voice-dock, R56) and the section's last element
                <form class="voice-page-send voice-dock" data-voice-page-send="" method="post" action="/voice/send">
                    textarea(name: "text", label: "Message", value: "", required: true, hide_label: true)
                    <noscript><button type="submit" class="button primary">(icon(SEND)) "Send"</button></noscript>
                </form>
            </section>
        )
    })
}
