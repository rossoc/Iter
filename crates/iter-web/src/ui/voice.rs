//! The AI button (tasks 347, 351): outside `<main>` on every page, so a live swap never replaces
//! it. It rests at the top right; without script it is a link to `/voice`. `voice.js` makes a
//! click (or Q held at the mouse) fan out three dots: Chat, Talk and Open chat. Chat and Talk
//! open the chat, a layer fixed at the bottom of the page: an opaque core (`.voice-core`: the
//! list, the composer, the status) that takes the pointer, in a rim that fades out and lets it
//! through; the button then moves to its bottom right. Open chat goes to
//! `/voice`, the full chat page, which carries the button but not the bottom chat (it is the
//! chat). The badge counts the agents waiting for an answer while the chat is closed; `#voice`'s
//! `data-activity` follows what `iter listen` does.

use super::{all::*, kit::*};
use iter_core::voice::transcript::{Conversation, Said, Who};

/// The pie's features: `(data-voice-feature, label, icon)`, in the order the dots fan out and the
/// arrow keys walk them.
pub const FEATURES: [(&str, &str, &str); 3] = [
    ("chat", "Chat", MESSAGE),
    ("talk", "Talk", MIC),
    ("open", "Open chat", ARROW),
];

/// The button, its pie and (unless `chat` is false: the `/voice` page) the bottom chat;
/// `covered` when a pop-up makes the rest of the page inert. The chat's textarea has no `name`:
/// `voice.js` posts its text itself, and a page's own form field `text` (a note's editor) stays
/// the only one on the page.
#[component]
pub async fn voice(covered: bool, chat: bool) -> Result<impl View> {
    Ok(view! {
        <div id="voice" class="voice" data-activity="idle" if !chat { data-page="voice" } if covered { inert="" }>
            <a id="voice-button" class="voice-button" href="/voice" aria-label="AI" title="AI (hold Q)" draggable="false"
                aria-haspopup="menu" aria-expanded="false" aria-controls="voice-pie">
                (icon(SPARKLES))
                <span class="voice-badge" hidden=""></span>
            </a>
            <div id="voice-pie" class="voice-pie" role="menu" aria-label="AI" hidden="">
                for (feature, label, svg) in FEATURES.iter() {
                    <button type="button" class="voice-dot" role="menuitem" data-voice-feature=(*feature)
                        aria-label=(*label) title=(*label)>(icon(svg))</button>
                }
            </div>
            if chat {
                <section id="voice-chat" class="voice-chat" aria-label="Chat with the agent" hidden="">
                    <div class="voice-tools">
                        <button type="button" class="voice-tool voice-collapse" data-voice-collapse=""
                            aria-label="Collapse" title="Collapse" hidden="">(icon(MINUS))</button>
                        <button type="button" class="voice-tool voice-close" data-voice-close=""
                            aria-label="Close the chat" title="Close">(icon(X))</button>
                    </div>
                    <div class="voice-core">
                        <ol class="voice-list" data-voice-list="" aria-label="Conversation"></ol>
                        <form class="voice-compose" data-voice-compose="" method="post" action="/voice/send">
                            <label class="sr" for="voice-text">"Message"</label>
                            <textarea class="control" id="voice-text" rows="1"
                                placeholder="Message the agent…"></textarea>
                            <button type="submit" class="voice-send" aria-label="Send" title="Send">(icon(SEND))</button>
                        </form>
                        <p class="voice-status" data-voice-status="" role="status" hidden=""></p>
                    </div>
                </section>
            }
        </div>
        <script src="/voice.js" defer=""></script>
    })
}

/// When a conversation began, as its heading says it.
fn started(c: &Conversation) -> String {
    c.started.format("%Y-%m-%d %H:%M").to_string()
}

/// One line as a chat bubble: the agent's on the left (`iter`), the user's on the right (`user`).
/// The text comes first in the bubble; who said it is for screen readers, then the time.
#[component]
pub async fn voice_bubble(line: &Said) -> Result<impl View> {
    let (class, who) = match line.who {
        Who::User => ("voice-bubble user", "you"),
        Who::Iter => ("voice-bubble iter", "iter"),
    };
    Ok(view! {
        <li class=(class)>(line.text.as_str())<span class="voice-meta"><span class="sr">(format!(", {who} at "))</span><time>(line.at.format("%H:%M").to_string())</time></span></li>
    })
}

/// Conversations as one chat, oldest first, each read oldest to newest under the time it began
/// (the `/voice` page; `voice.js` builds the same from `/voice/history`).
#[component]
pub async fn voice_log(conversations: &[Conversation]) -> Result<impl View> {
    Ok(view! {
        <ol class="voice-list voice-log" data-voice-log="" aria-label="Conversations">
            for c in conversations.iter().rev() {
                <li class="voice-started" data-voice-conversation=(c.id.as_str())>
                    <time datetime=(c.started.format("%Y-%m-%dT%H:%M").to_string())>(started(c))</time>
                </li>
                for l in c.lines.iter() {
                    voice_bubble(line: l)
                }
            }
        </ol>
    })
}
