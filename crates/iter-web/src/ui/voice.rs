//! The voice button (task 347): fixed at the bottom right of every page, outside `<main>` so a
//! live swap never replaces it. Without script it is a link to `/voice`; `voice.js` makes a click
//! fan out three dots (History, Send, Talk: a pie, see the note `pie-menu-for-the-voice-button`)
//! and a dot open its feature in a panel anchored above the button, not modal (not a
//! `<dialog>`). The history list here is the `/voice` page's; the panel's is built by the script
//! from `/voice/history` with the same classes.

use super::{all::*, kit::*};
use iter_core::voice::transcript::{Conversation, Who};

/// The pie's features: `(data-voice-feature, label, icon)`, in the order the dots fan out
/// (left of the button, up-left, above).
pub const FEATURES: [(&str, &str, &str); 3] = [
    ("history", "History", HISTORY),
    ("send", "Send", SEND),
    ("talk", "Talk", MIC),
];

/// The button, its pie and its panel; `covered` when a pop-up makes the rest of the page inert.
/// The panel's textarea has no `name`: `voice.js` posts its text itself, and a page's own form
/// field `text` (a note's editor) stays the only one on the page.
#[component]
pub async fn voice(covered: bool) -> Result<impl View> {
    Ok(view! {
        <div id="voice" class="voice" if covered { inert="" }>
            <a id="voice-button" class="voice-button" href="/voice" aria-label="Voice" draggable="false"
                aria-haspopup="menu" aria-expanded="false" aria-controls="voice-pie">(icon(MIC))</a>
            <div id="voice-pie" class="voice-pie" role="menu" aria-label="Voice" hidden="">
                for (feature, label, svg) in FEATURES.iter() {
                    <button type="button" class="voice-dot" role="menuitem" data-voice-feature=(*feature)
                        aria-label=(*label) title=(*label)>(icon(svg))</button>
                }
            </div>
            <section id="voice-panel" class="voice-panel" aria-label="Voice" hidden="">
                <nav class="voice-tabs" aria-label="Voice features">
                    for (feature, label, svg) in FEATURES.iter() {
                        <button type="button" class="voice-tab" data-voice-show=(*feature)>(icon(svg)) (*label)</button>
                    }
                    <button type="button" class="voice-close" data-voice-close="" aria-label="Close">(icon(X))</button>
                </nav>
                <div class="voice-view voice-scroll" data-voice-view="history">
                    <ol class="voice-history" data-voice-list=""></ol>
                    <p class="voice-quiet" data-voice-empty="" hidden="">"No conversations yet."</p>
                </div>
                <form class="voice-view voice-send" data-voice-view="send" method="post" action="/voice/send">
                    <div class="voice-now voice-scroll" data-voice-now=""></div>
                    <label class="sr" for="voice-text">"Message"</label>
                    <textarea class="control" id="voice-text" rows="3"
                        placeholder="Type to the voice agent…"></textarea>
                    <button type="submit" class="button primary">(icon(SEND)) "Send"</button>
                </form>
                <div class="voice-view voice-talk" data-voice-view="talk">
                    <button type="button" class="button" data-voice-listen="">"Start talking"</button>
                    <div class="voice-now voice-scroll" data-voice-now=""></div>
                </div>
            </section>
        </div>
        <script src="/voice.js" defer=""></script>
    })
}

/// When a conversation began, as its heading says it.
fn started(c: &Conversation) -> String {
    c.started.format("%Y-%m-%d %H:%M").to_string()
}

/// Conversations, both sides of each, in the order given (newest first).
#[component]
pub async fn voice_history(conversations: &[Conversation]) -> Result<impl View> {
    Ok(view! {
        <ol class="voice-history">
            for c in conversations.iter() {
                <li class="voice-conversation">
                    <p class="voice-started"><time datetime=(c.started.format("%Y-%m-%dT%H:%M").to_string())>(started(c))</time></p>
                    <ol class="voice-lines">
                        for l in c.lines.iter() {
                            <li class=(match l.who { Who::User => "voice-line user", Who::Iter => "voice-line iter" })>
                                <span class="voice-who">(match l.who { Who::User => "You", Who::Iter => "iter" })</span>
                                " "
                                <span class="voice-text">(l.text.as_str())</span>
                                " "
                                <time class="voice-at">(l.at.format("%H:%M:%S").to_string())</time>
                            </li>
                        }
                    </ol>
                </li>
            }
        </ol>
    })
}
