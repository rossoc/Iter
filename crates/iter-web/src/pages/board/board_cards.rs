//! Maps [`Card`]s and the board's priority colors to `ui::task_card::CardView` (`ui/` takes no models).

use crate::prelude::*;
use iter_core::{
    db::{Db, Table},
    error::Result,
    models::{Card, TaskState, TaskStatus, is_hex_color},
};
use std::collections::HashMap;

pub const BOARD_EMPTY: &str =
    "No unfinished tasks yet. Add some to the board's projects, and they show up here.";

pub struct Colors {
    urgent: String,
    important: String,
}

impl Colors {
    pub fn load(db: &Db) -> Result<Colors> {
        let (urgent, important) = db.priority_colors()?;
        Ok(Colors { urgent, important })
    }

    /// Custom properties for the cards' edges; a color that is not `#rrggbb` is left out.
    pub fn style(&self) -> String {
        // the database accepts any text as a color, and it ends up in a `style` attribute
        [("urgent", &self.urgent), ("important", &self.important)]
            .into_iter()
            .filter(|(_, color)| is_hex_color(color))
            .map(|(name, color)| format!("--{name}:{color}"))
            .collect::<Vec<_>>()
            .join(";")
    }
}

pub const CLOCK_FMT: &str = "%H:%M";

#[derive(Clone, Copy)]
pub struct CardCtx<'s> {
    pub picked: Option<i64>,
    /// What each task is doing now (`agent::state::task_states`); a task left out shows its
    /// stored status.
    pub states: &'s HashMap<i64, TaskState>,
}

impl CardCtx<'_> {
    /// A done card (task 152: the agenda keeps it in its hour) is history: it says Done
    /// whatever runs on its task now, and has no action.
    pub fn view<'a>(&self, card: &'a Card, label: &'static str, href: String) -> CardView<'a> {
        let Card {
            label: title,
            task,
            priority,
        } = card;
        if task.status == TaskStatus::Done {
            return CardView {
                id: task.id(),
                href: task_url(task.id()),
                title,
                time: String::new(),
                edge: Edge::of(*priority),
                status: Some(TaskState::Done),
                action: None,
                picked: false,
                done: true,
            };
        }
        CardView {
            id: task.id(),
            href: task_url(task.id()),
            title,
            time: String::new(),
            edge: Edge::of(*priority),
            status: Some(
                self.states
                    .get(&task.id())
                    .copied()
                    .unwrap_or(task.status.into()),
            )
            .filter(|s| *s != TaskState::Queue),
            action: Some(CardAction { label, href }),
            picked: self.picked == Some(task.id()),
            done: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::models::{Duration, Priority, Task, parse_start_time};

    fn task(start: Option<&str>, minutes: Option<i64>) -> Task {
        Task {
            id: Some(1),
            start_time: start.and_then(parse_start_time),
            duration: minutes.map(Duration),
            ..iter_core::fixtures::task(1, "")
        }
    }

    /// The joining only: which colours count as hex is `ui/ink.rs`'s test (R13 of task 181).
    #[test]
    fn the_style_joins_the_colors_it_keeps() {
        let colors = |urgent: &str, important: &str| Colors {
            urgent: urgent.into(),
            important: important.into(),
        };
        assert_eq!(
            colors("#facc15", "#3b82f6").style(),
            "--urgent:#facc15;--important:#3b82f6"
        );
        assert_eq!(colors("red;x:y", "#3b82f6").style(), "--important:#3b82f6");
    }

    #[test]
    fn a_card_has_its_edge_shows_no_time_and_only_wip() {
        let states = std::collections::HashMap::new();
        let ctx = CardCtx {
            picked: Some(1),
            states: &states,
        };
        let card = Card {
            label: "p/t".into(),
            task: task(Some("2026-09-29 09:00"), Some(30)),
            priority: Priority {
                urgent: true,
                important: true,
            },
        };
        let view = ctx.view(&card, "Move", "/x".into());
        assert_eq!(view.edge, Edge::Both);
        assert_eq!(view.time, "", "a card says no time: its hour row does");
        assert_eq!(view.status, None);
        assert!(view.picked);
    }

    /// R6 of task 340: a card's chip is the state its task is in now (the board hands the
    /// states in as `CardCtx::states`): one for Wip, Live, Running and Awaiting, none for Queue;
    /// a task the map leaves out shows its stored status. The edge stays whatever the state.
    /// Fails today: `CardCtx` has no `states`, and `CardView::status` is a `TaskStatus`.
    #[test]
    fn a_card_shows_the_state_now_for_all_but_queue() {
        use iter_core::models::{TaskState, TaskStatus};
        let card = Card {
            label: "p/t".into(),
            task: task(None, None),
            priority: Priority {
                urgent: true,
                important: false,
            },
        };
        for (state, shown) in [
            (TaskState::Queue, None),
            (TaskState::Wip, Some(TaskState::Wip)),
            (TaskState::Live, Some(TaskState::Live)),
            (TaskState::Running, Some(TaskState::Running)),
            (TaskState::Awaiting, Some(TaskState::Awaiting)),
        ] {
            let states = std::collections::HashMap::from([(1, state)]);
            let ctx = CardCtx {
                picked: None,
                states: &states,
            };
            let view = ctx.view(&card, "Move", "/x".into());
            assert_eq!(view.status, shown, "{state:?}");
            assert_eq!(view.edge, Edge::Urgent, "{state:?}");
        }
        let none = std::collections::HashMap::new();
        let ctx = CardCtx {
            picked: None,
            states: &none,
        };
        assert_eq!(ctx.view(&card, "Move", "/x".into()).status, None);
        let wip = Card {
            task: Task {
                status: TaskStatus::Wip,
                ..card.task.clone()
            },
            ..card.clone()
        };
        assert_eq!(
            ctx.view(&wip, "Move", "/x".into()).status,
            Some(TaskState::Wip)
        );
    }
}
