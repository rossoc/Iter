//! The chat (task 358), the home page: the voice conversations one day at a time, on task 351's
//! chat page. A sidebar of the days that have any (newest first, each with its count); the day's
//! conversations as 351's log (`voice_log`, oldest first, each anchored `id="s-HHMM[-n]"`) and,
//! last, 351's composer band (`voice-dock`, sent by `voice.js`, the AI button on its row); a column
//! of ticks along the right edge to jump between the sessions. `chat.js` marks the tick of the
//! session in view; without it the ticks are anchors and the band a plain form. On the newest day
//! `voice.js` puts the open conversation on live; an older day says `data-voice-before`, so it
//! does not (and, with no Older link, nothing older is loaded into a day). The section says its day
//! in `data-voice-day` (task 372), so `voice.js` draws there only a conversation of that day.

use super::{all::*, kit::*};
use chrono::NaiveDate;
use iter_core::voice::transcript::{Conversation, Who};

/// A day of the sidebar.
pub struct ChatDay {
    pub href: String,
    pub label: String,
    pub count: usize,
    pub current: bool,
}

/// "Today", "Yesterday", else like "Fri 28 Nov".
pub fn day_label(day: NaiveDate, today: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => day.format("%a %-d %b").to_string(),
    }
}

/// The longest first line a tick says.
const TICK_WORDS: usize = 80;

/// What a tick says: the session's time and its first line of the user's (else its first line),
/// cut at [`TICK_WORDS`] characters.
pub fn tick_label(c: &Conversation) -> String {
    let time = c.started.format("%H:%M").to_string();
    let first = c
        .lines
        .iter()
        .find(|l| l.who == Who::User)
        .or(c.lines.first())
        .map(|l| l.text.as_str())
        .unwrap_or_default();
    let mut words: String = first.chars().take(TICK_WORDS).collect();
    if first.chars().count() > TICK_WORDS {
        words.push('…');
    }
    match words.is_empty() {
        true => time,
        false => format!("{time} {words}"),
    }
}

fn sessions_word(n: usize) -> &'static str {
    if n == 1 { " session" } else { " sessions" }
}

/// The chat: `title` heads the day, `days` is the sidebar, `sessions` the day's conversations
/// oldest first; `newest` when the day is the newest one (it goes on live); `day` the day shown
/// (none on the empty home), said in `data-voice-day`.
#[component]
pub async fn chat_view(
    title: &str,
    days: &[ChatDay],
    sessions: &[Conversation],
    newest: bool,
    day: Option<NaiveDate>,
) -> Result<impl View> {
    let day_text = day
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    Ok(view! {
        <div class="chat">
            <nav class="chat-days" aria-label="Days">
                <h2 class="label">"History"</h2>
                if days.is_empty() {
                    <p class="chat-quiet">"No days yet."</p>
                } else {
                    <ol>
                        for d in days.iter() {
                            <li>
                                <a href=(d.href.as_str()) if d.current { aria-current="page" }>
                                    <span class="chat-day-name">(d.label.as_str())</span>
                                    " "
                                    <span class="chat-count">(d.count.to_string())<span class="sr">(sessions_word(d.count))</span></span>
                                </a>
                            </li>
                        }
                    </ol>
                }
            </nav>
            <section class="voice-page chat-day" data-voice-page="" if !newest { data-voice-before="" } if day.is_some() { data-voice-day=(day_text.as_str()) }>
                <h1 class="chat-title">(title)</h1>
                if sessions.is_empty() {
                    empty_state(svg: MESSAGE, "No conversations on this day yet. Type below, or press the AI button, to start one.")
                }
                voice_log(conversations: sessions)
                // the composer is the page's band (voice-dock, task 351's R56) and the section's last
                // element; voice.js sends it, the AI button on its row
                <form class="voice-page-send voice-dock" data-voice-page-send="" method="post" action="/voice/send">
                    textarea(name: "text", label: "Message", value: "", required: true, hide_label: true)
                    mic_parts()
                    <noscript><button type="submit" class="button primary">(icon(SEND)) "Send"</button></noscript>
                </form>
            </section>
            if !sessions.is_empty() {
                <nav class="chat-index" aria-label="Sessions" data-chat-index="">
                    for c in sessions.iter() {
                        <a href=(format!("#{}", session_anchor(c))) aria-label=(tick_label(c))></a>
                    }
                </nav>
            }
            <script src=(asset::CHAT_JS) defer=""></script>
        </div>
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::voice::transcript::Said;

    fn conversation(id: &str, lines: &[(Who, &str)]) -> Conversation {
        let (day, file) = id.split_once('/').unwrap();
        let started = chrono::NaiveDateTime::parse_from_str(
            &format!("{day} {}", &file[..4]),
            "%Y-%m-%d %H%M",
        )
        .unwrap();
        Conversation {
            id: id.into(),
            path: id.into(),
            started,
            session: None,
            lines: lines
                .iter()
                .map(|(who, text)| Said {
                    at: started.time(),
                    who: *who,
                    text: (*text).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn a_day_is_today_yesterday_or_its_name() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        assert_eq!(day_label(today, today), "Today");
        assert_eq!(day_label(today.pred_opt().unwrap(), today), "Yesterday");
        let older = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        assert_eq!(day_label(older, today), "Fri 27 Nov");
    }

    #[test]
    fn a_session_is_anchored_by_its_file() {
        assert_eq!(
            session_anchor(&conversation("2026-11-30/1430-2", &[])),
            "s-1430-2"
        );
        assert_eq!(
            session_anchor(&conversation("2026-11-30/0905", &[])),
            "s-0905"
        );
    }

    #[test]
    fn a_tick_says_the_time_and_the_first_words_of_the_user() {
        let c = conversation(
            "2026-11-30/0905",
            &[(Who::Iter, "Hello"), (Who::User, "Plan the morning")],
        );
        assert_eq!(tick_label(&c), "09:05 Plan the morning");
        assert_eq!(tick_label(&conversation("2026-11-30/0905", &[])), "09:05");
        let long = "a".repeat(TICK_WORDS + 5);
        let label = tick_label(&conversation("2026-11-30/0905", &[(Who::User, &long)]));
        assert!(label.ends_with('…'));
        assert_eq!(label.chars().count(), "09:05 ".len() + TICK_WORDS + 1);
    }
}
