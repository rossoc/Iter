//! The AI button (tasks 347, 351): outside `<main>` on every page, so a live swap never replaces
//! it. It rests at the top right; without script it is a link to the chat, `/`. `voice.js` makes a
//! click (or Q held at the mouse) fan out three dots: Chat, Talk and Open chat. Chat and Talk
//! open the chat, a layer fixed at the bottom of the page that lets the pointer through but on
//! its messages, its one composer and its two tools (close, then maximize to the chat, top left);
//! the button then moves to its bottom right and does what its icon says (send, pause, resume).
//! Open chat goes to `/`, the full chat page (task 358: a day at a time), which carries the button
//! (`data-page="voice"`) but not the bottom chat (it is the chat). The badge counts the agents waiting for an answer
//! while the chat is closed; `#voice`'s `data-activity` follows what `iter listen` does, and the
//! button holds one icon per state.

use super::{all::*, kit::*};
use iter_core::voice::transcript::{Conversation, Said, Who};

/// The pie's features: `(data-voice-feature, label, icon)`, in the order the dots fan out and the
/// arrow keys walk them.
pub const FEATURES: [(&str, &str, &str); 3] = [
    ("chat", "Chat", ICON_DOT_CHAT),
    ("talk", "Talk", ICON_DOT_TALK),
    ("open", "Open chat", ICON_DOT_OPEN),
];

/// The button's icons, one per state (`data-voice-icon`); `voice.css` shows the one `#voice`'s
/// `data-activity`, `data-draft` and a hover name (R28).
pub const BUTTON_ICONS: [(&str, &str); 7] = [
    ("idle", ICON_IDLE),
    ("thinking", ICON_THINKING),
    ("talking", ICON_TALKING),
    ("pause", ICON_PAUSE),
    ("play", ICON_PLAY),
    ("listening", ICON_LISTENING),
    ("send", ICON_SEND),
];

/// The button, its pie and (unless `chat` is false: the chat page) the bottom chat;
/// `covered` when a pop-up makes the rest of the page inert. The chat's textarea has no `name`:
/// `voice.js` posts its text itself, and a page's own form field `text` (a note's editor) stays
/// the only one on the page.
#[component]
pub async fn voice(covered: bool, chat: bool) -> Result<impl View> {
    Ok(view! {
        <div id="voice" class="voice" data-activity="idle" if !chat { data-page="voice" } if covered { inert="" }>
            <a id="voice-button" class="voice-button" href="/" aria-label="AI" title="AI (hold Q)" draggable="false"
                aria-haspopup="menu" aria-expanded="false" aria-controls="voice-pie">
                for (state, svg) in BUTTON_ICONS.iter() {
                    <span class="voice-icon" data-voice-icon=(*state)>(icon(svg))</span>
                }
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
                        <button type="button" class="voice-tool voice-close" data-voice-close=""
                            aria-label="Close the chat" title="Close">(icon(ICON_CLOSE))</button>
                        <a class="voice-tool voice-maximize" href="/" data-voice-maximize=""
                            aria-label="Open the full chat" title="Open the full chat">(icon(ICON_MAXIMIZE))</a>
                    </div>
                    <div class="voice-core">
                        <ol class="voice-list" data-voice-list="" aria-label="Conversation"></ol>
                        <div class="voice-dock">
                            <form class="voice-compose" data-voice-compose="" method="post" action="/voice/send">
                                <label class="sr" for="voice-text">"Message"</label>
                                <textarea class="control" id="voice-text" rows="1"
                                    placeholder="Message the agent…"></textarea>
                                mic_parts()
                            </form>
                        </div>
                    </div>
                </section>
            }
        </div>
        <script src="/voice.js" defer=""></script>
    })
}

/// What a composer shows in mic mode in place of its field (task 358, R27, R28): the agent's
/// state in one word, then the microphone's level, both hidden until `voice.js` puts the chat in
/// mic mode. The word is announced as it changes; the meter is only a picture of it.
#[component]
pub async fn mic_parts() -> Result<impl View> {
    Ok(view! {
        <span class="voice-state" data-voice-state="" aria-live="polite" hidden=""></span>
        <span class="voice-level" data-voice-level="" aria-hidden="true" hidden="">
            <i></i><i></i><i></i><i></i><i></i>
        </span>
    })
}

/// When a conversation began, as its heading on the chat page says it: the time alone, the page
/// being one day (task 358, R23).
fn started(c: &Conversation) -> String {
    c.started.format("%H:%M").to_string()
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

/// The anchor of a conversation on the chat page: `s-` and its file's name, `2026-11-30/1430-2` is
/// `s-1430-2` (task 358: the index's ticks link to it).
pub fn session_anchor(c: &Conversation) -> String {
    let file = c.id.rsplit('/').next().unwrap_or(&c.id);
    format!("s-{file}")
}

/// Conversations as one chat, oldest first (`conversations` is oldest first), each read oldest to
/// newest under the time it began, anchored by [`session_anchor`] (the chat page's day;
/// `voice.js` builds the same from `/voice/history`). The heading is the session's anchor
/// (`chat-session`) and its bubbles follow it.
#[component]
pub async fn voice_log(conversations: &[Conversation]) -> Result<impl View> {
    Ok(view! {
        <ol class="voice-list voice-log" data-voice-log="" aria-label="Conversations">
            for c in conversations.iter() {
                <li class="voice-started chat-session" id=(session_anchor(c)) data-voice-conversation=(c.id.as_str())>
                    <time datetime=(c.started.format("%Y-%m-%dT%H:%M").to_string())>(started(c))</time>
                </li>
                for l in c.lines.iter() {
                    voice_bubble(line: l)
                }
            }
        </ol>
    })
}
