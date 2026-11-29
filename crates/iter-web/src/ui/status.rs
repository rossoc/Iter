//! A task's state as a glyph pill: icon (decorative) plus the word; Live has the breathing
//! `.live` dot of `sessions_table.css` in place of an icon (its time is being recorded).

use super::{all::*, kit::*};
use iter_core::models::TaskState;

fn glyph(state: TaskState) -> &'static str {
    match state {
        TaskState::Queue => CIRCLE,
        TaskState::Wip => HALF,
        TaskState::Live => r#"<span class="live" aria-hidden="true"></span>"#,
        TaskState::Running => BOT,
        TaskState::Awaiting => MESSAGE,
        TaskState::Done => CIRCLE_CHECK,
    }
}

/// Each state's class; not `live` for Live, which is the dot's own class (one stylesheet: the
/// pill would take the dot's 7px box and its word spill out).
pub fn status_class(state: TaskState) -> &'static str {
    match state {
        TaskState::Queue => "status queue",
        TaskState::Wip => "status wip",
        TaskState::Live => "status recording",
        TaskState::Running => "status running",
        TaskState::Awaiting => "status awaiting",
        TaskState::Done => "status done",
    }
}

#[component]
pub async fn status_icon(state: TaskState) -> Result<impl View> {
    Ok(view! {
        <span class=(status_class(state))>
            (icon(glyph(state)))
            <span class="status-word">(state.label())</span>
        </span>
    })
}
