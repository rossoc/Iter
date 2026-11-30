//! The chat (task 358), the home page: `/` is the newest day that has conversations,
//! `/chat/{YYYY-MM-DD}` any other. The view is `ui/chat.rs`; the transcripts are read by
//! `iter_core::voice::transcript::{days, day}`, a turn is sent through `/voice/send`.

use crate::prelude::*;

pub mod page;

pub fn routes(builder: RouterBuilder) -> RouterBuilder {
    builder.page(page::home).page(page::chat_day)
}

/// The URL of a day of the chat.
pub fn chat_day_url(day: chrono::NaiveDate) -> String {
    format!("/chat/{}", day.format("%Y-%m-%d"))
}
