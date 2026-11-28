//! A task's state as a glyph pill: icon (decorative) plus the word.

use super::{all::*, kit::*};
use iter_core::models::TaskState;

fn glyph(state: TaskState) -> &'static str {
    match state {
        TaskState::Queue => CIRCLE,
        TaskState::Wip => HALF,
        TaskState::Live => TERMINAL,
        TaskState::Running => BOT,
        TaskState::Awaiting => MESSAGE,
        TaskState::Done => CIRCLE_CHECK,
    }
}

fn class(state: TaskState) -> &'static str {
    match state {
        TaskState::Queue => "status queue",
        TaskState::Wip => "status wip",
        TaskState::Live => "status live",
        TaskState::Running => "status running",
        TaskState::Awaiting => "status awaiting",
        TaskState::Done => "status done",
    }
}

#[component]
pub async fn status_icon(state: TaskState) -> Result<impl View> {
    Ok(view! {
        <span class=(class(state))>
            (icon(glyph(state)))
            (state.label())
        </span>
    })
}
