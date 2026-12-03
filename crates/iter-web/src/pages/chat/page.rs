//! `GET /` (the newest day with conversations; an empty chat when there is none) and
//! `GET /chat/{day}` (that day; 404 when nobody spoke on it, a malformed date too).

use super::chat_day_url;
use crate::pages::voice::transcripts;
use crate::{parts::site_frame::site_frame, prelude::*};
use chrono::NaiveDate;
use iter_core::voice::transcript::{day, days};
use std::path::Path;

path_param!(day: String, error = bad_request);

/// The date of `/chat/{day}`: `YYYY-MM-DD` exactly (chrono would also take `2026-11-3`).
fn date_of(cx: &Cx) -> Result<Option<NaiveDate>> {
    let text = path_param::<Day>(cx)?;
    Ok(NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m-%d").to_string() == **text))
}

#[page("/")]
pub(super) async fn home() -> Result<impl View> {
    let dir = transcripts()?;
    let all = days(&dir)?;
    let newest = all.first().map(|(d, _)| *d);
    let page = Chat::read(&dir, all, newest)?;
    Ok(view! { chat_screen(page: &page) })
}

#[page("/chat/{day}")]
pub(super) async fn chat_day(cx: &Cx) -> Result<impl View> {
    let dir = transcripts()?;
    let all = days(&dir)?;
    let shown = date_of(cx)?
        .filter(|date| all.iter().any(|(d, _)| d == date))
        .ok_or_not_found()?;
    let page = Chat::read(&dir, all, Some(shown))?;
    Ok(view! { chat_screen(page: &page) })
}

/// What the chat on a day shows.
pub(super) struct Chat {
    /// The document title: "Today", "Yesterday", "Fri 28 Nov", "Chat" with no day.
    title: String,
    /// The day's heading, the date in full.
    heading: String,
    days: Vec<ChatDay>,
    sessions: Vec<iter_core::voice::transcript::Conversation>,
    /// The day shown is the newest one with conversations (or there is none): it goes on live.
    newest: bool,
    /// The day shown; none when there are no conversations at all.
    shown: Option<NaiveDate>,
}

impl Chat {
    /// The chat on `shown` (none: no conversations at all), `all` the days with conversations.
    fn read(dir: &Path, all: Vec<(NaiveDate, usize)>, shown: Option<NaiveDate>) -> Result<Chat> {
        let today = now().date();
        let newest = all.first().map(|(d, _)| *d) == shown;
        let days = all
            .into_iter()
            .map(|(d, count)| ChatDay {
                href: chat_day_url(d),
                label: day_label(d, today),
                count,
                current: Some(d) == shown,
            })
            .collect();
        let sessions = match shown {
            Some(d) => day(dir, d)?,
            None => Vec::new(),
        };
        let title = shown.map_or("Chat".to_string(), |d| day_label(d, today));
        let heading = match shown {
            None => "Chat".to_string(),
            Some(d) => {
                let full = d.format("%A %-d %B %Y").to_string();
                match (today - d).num_days() {
                    0 | 1 => format!("{title}, {full}"),
                    _ => full,
                }
            }
        };
        Ok(Chat {
            title,
            heading,
            days,
            sessions,
            newest,
            shown,
        })
    }
}

#[component]
async fn chat_screen(page: &Chat) -> Result<impl View> {
    let title = [page.title.as_str()];
    Ok(view! {
        site_frame(
            title: &title,
            chat_page: true,
            chat_view(
                title: &page.heading,
                days: &page.days,
                sessions: &page.sessions,
                newest: page.newest,
                day: page.shown
            )
        )
    })
}
