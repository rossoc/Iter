//! The chat (task 358), the home page: the voice conversations one day at a time. A sidebar of
//! the days that have any (newest first, each with its count), the day's sessions stacked oldest
//! first (one `<section id="s-HHMM[-n]">` per transcript file, its turns as bubbles: the user's
//! right, iter's left), a column of ticks along the right edge to jump between the sessions, and
//! a composer posting to `/voice/send`. `chat.js` marks the tick of the session in view, sends
//! the composer without leaving and refreshes `<main>` when a reply lands; without it the ticks
//! are anchors and the composer a plain form.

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

/// The anchor of a session: `s-` and its file's name, `2026-11-30/1430-2` is `s-1430-2`.
pub fn session_anchor(c: &Conversation) -> String {
    let file = c.id.rsplit('/').next().unwrap_or(&c.id);
    format!("s-{file}")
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
/// oldest first; `thinking` adds iter's "thinking" bubble after the last one; `hint` is the
/// composer's placeholder.
#[component]
pub async fn chat_view(
    title: &str,
    days: &[ChatDay],
    sessions: &[Conversation],
    thinking: bool,
    hint: &str,
) -> Result<impl View> {
    let last = sessions.len().saturating_sub(1);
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
            <div class="chat-day">
                <h1 class="chat-title">(title)</h1>
                if sessions.is_empty() {
                    empty_state(svg: MESSAGE, "No conversations on this day yet. Type below, or press the voice button, to start one.")
                }
                for (i, c) in sessions.iter().enumerate() {
                    <section id=(session_anchor(c)) class="chat-session" aria-labelledby=(format!("{}-h", session_anchor(c)))>
                        <h2 class="chat-time" id=(format!("{}-h", session_anchor(c)))>
                            <time datetime=(c.started.format("%Y-%m-%dT%H:%M").to_string())>(c.started.format("%H:%M").to_string())</time>
                        </h2>
                        <ol class="chat-turns">
                            for l in c.lines.iter() {
                                <li class=(match l.who { Who::User => "bubble user", Who::Iter => "bubble iter" })>
                                    <span class="sr">(match l.who { Who::User => "You: ", Who::Iter => "iter: " })</span>
                                    <p class="bubble-text">(l.text.as_str())</p>
                                    <time class="bubble-at">(l.at.format("%H:%M").to_string())</time>
                                </li>
                            }
                            if thinking && i == last {
                                <li class="bubble iter thinking" aria-live="polite">
                                    <p class="bubble-text">"iter is thinking…"</p>
                                </li>
                            }
                        </ol>
                    </section>
                }
            </div>
            if !sessions.is_empty() {
                <nav class="chat-index" aria-label="Sessions" data-chat-index="">
                    for c in sessions.iter() {
                        <a href=(format!("#{}", session_anchor(c))) aria-label=(tick_label(c))></a>
                    }
                </nav>
            }
            <form class="chat-composer" data-chat-composer="" method="post" action="/voice/send">
                <label class="sr" for="chat-text">"Message"</label>
                <textarea class="control" id="chat-text" name="text" rows="1" required="" placeholder=(hint)></textarea>
                <button type="submit" class="button primary" aria-label="Send">(icon(SEND))</button>
            </form>
            <script src="/chat.js" defer=""></script>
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
