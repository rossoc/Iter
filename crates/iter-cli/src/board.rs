//! `iter board` -- calendars that hold projects.

use crate::Run;
use crate::args::BoardCommand;
use crate::entity::{create, delete_group, update_group};
use crate::output::list_names;
use iter_core::agent::state::task_states;
use iter_core::app::App;
use iter_core::db::Table;
use iter_core::error::Result;
use iter_core::locate::group_or_current;
use iter_core::models::{
    Board, Card, Project, START_TIME_FMT, Task, TaskState, TaskStatus, end_text,
};
use iter_core::reporting::non_empty;
use iter_core::tmux::TmuxClient;
use std::collections::HashMap;
use std::fmt::Write as _;

impl Run for BoardCommand {
    fn run(&self, app: &App) -> Result<()> {
        match self {
            Self::New => create(&app.db, &Board::template()),
            Self::Edit { name } => update_group(&app.db, board(app, name)?),
            Self::Delete { name } => delete_group(&app.db, &board(app, name)?),
            Self::Info { name } => board_info(app, &board(app, name)?),
            Self::List => list_names::<Board>(&app.db),
        }
    }
}

/// An explicit board name, else the board of the tmux session's project.
fn board(app: &App, name: &Option<String>) -> Result<Board> {
    group_or_current(&app.db, name.as_deref())
}

fn board_info(app: &App, board: &Board) -> Result<()> {
    let projects = app.db.projects_in::<Board>(board.id())?;
    // flattened across projects and named `<project>/<task>`: an agenda is about when, not projects
    let cards = app.db.cards(board.id())?;
    // derived like the web cards and `iter task list` (task 341): one tmux ask for all of them
    let tasks: Vec<Task> = cards.iter().map(|c| c.task.clone()).collect();
    let states = task_states(&app.db, &TmuxClient::system(), &tasks)?;
    print!("{}", render_info(board, &projects, &cards, &states));
    Ok(())
}

fn render_info(
    board: &Board,
    projects: &[Project],
    cards: &[Card],
    states: &HashMap<i64, TaskState>,
) -> String {
    let mut out = format!("{}\n", board.name);
    if let Some(description) = non_empty(&board.description) {
        let _ = write!(out, "\n{description}\n");
    }
    out.push_str("\nprojects:\n");
    if projects.is_empty() {
        out.push_str("  (none)\n");
    }
    for project in projects {
        let _ = writeln!(out, "  {}", project.name);
    }
    out.push_str(&render_agenda(cards, states));
    out
}

/// Open tasks with a `start_time`, soonest first, then those without; finished work is left off.
/// Each line ends with the task's derived state from `states` (its stored status when missing).
fn render_agenda(cards: &[Card], states: &HashMap<i64, TaskState>) -> String {
    let open = cards.iter().filter(|c| c.task.status != TaskStatus::Done);
    let (mut scheduled, mut unscheduled): (Vec<_>, Vec<_>) =
        open.partition(|c| c.task.start_time.is_some());
    scheduled.sort_by(|a, b| (a.task.start_time, &a.label).cmp(&(b.task.start_time, &b.label)));
    unscheduled.sort_by(|a, b| a.label.cmp(&b.label));

    let mut out = String::from("\nagenda:\n");
    if scheduled.is_empty() {
        out.push_str("  (none)\n");
    }
    for card in scheduled {
        let start = card.task.start_time.expect("partitioned on start_time");
        let mut slot = start.format(START_TIME_FMT).to_string();
        if let Some(end) = card.task.end_time() {
            let _ = write!(slot, "-{}", end_text(start, end));
        }
        let _ = writeln!(
            out,
            "  {slot}  {}{}",
            card.label,
            state_marker(card, states)
        );
    }
    if !unscheduled.is_empty() {
        out.push_str("\nunscheduled:\n");
        for card in unscheduled {
            let _ = writeln!(out, "  {}{}", card.label, state_marker(card, states));
        }
    }
    out
}

/// ` [<state>]` for every state but Queue, else empty: the spelling `iter task list` prints.
fn state_marker(card: &Card, states: &HashMap<i64, TaskState>) -> String {
    let state = card
        .task
        .id
        .and_then(|id| states.get(&id).copied())
        .unwrap_or_else(|| TaskState::from(card.task.status));
    if state == TaskState::Queue {
        String::new()
    } else {
        format!(" [{state}]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;
    use iter_core::models::{Duration, Priority, Task, TaskState, TaskStatus};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicI64, Ordering};

    static NEXT_ID: AtomicI64 = AtomicI64::new(1);

    /// A queue card with a fresh id, so a state map can name it.
    fn task(name: &str, start: Option<&str>, minutes: Option<i64>) -> Card {
        let mut t = Task::template(1, String::new(), TaskStatus::Queue);
        t.id = Some(NEXT_ID.fetch_add(1, Ordering::Relaxed));
        t.name = name.to_string();
        t.start_time =
            start.map(|s| NaiveDateTime::parse_from_str(s, START_TIME_FMT).expect("valid"));
        t.duration = minutes.map(Duration);
        Card {
            label: format!("p/{name}"),
            task: t,
            priority: Priority::default(),
        }
    }

    fn with_status(mut card: Card, status: TaskStatus) -> Card {
        card.task.status = status;
        card
    }

    fn urgent_important(mut card: Card) -> Card {
        card.priority = Priority {
            urgent: true,
            important: true,
        };
        card
    }

    /// The derived state of every card, as `board_info` computes it with `task_states`.
    fn states_of(cards: &[(&Card, TaskState)]) -> HashMap<i64, TaskState> {
        cards.iter().map(|(c, s)| (c.task.id(), *s)).collect()
    }

    // R1, R2, R3: order kept, queue prints no suffix even urgent+important, done absent
    #[test]
    fn agenda_orders_by_start_and_lists_unscheduled_last() {
        let late = urgent_important(task("late", Some("2026-09-29 10:00"), Some(90)));
        let early = task("early", Some("2026-09-28 23:30"), Some(60));
        let floating = task("floating", None, None);
        let done = with_status(
            task("done", Some("2026-09-27 08:00"), None),
            TaskStatus::Done,
        );
        let states = states_of(&[
            (&late, TaskState::Queue),
            (&early, TaskState::Queue),
            (&floating, TaskState::Queue),
            (&done, TaskState::Done),
        ]);
        let out = render_agenda(&[late, early, floating, done], &states);
        assert_eq!(
            out,
            "\nagenda:\n  2026-09-28 23:30-2026-09-29 00:30  p/early\n  \
             2026-09-29 10:00-11:30  p/late\n\nunscheduled:\n  p/floating\n"
        );
    }

    // R2: the urgent/important flags never print as [U], [I] or [UI]
    #[test]
    fn agenda_prints_no_priority_markers() {
        let mut urgent = task("urgent", None, None);
        urgent.priority.urgent = true;
        let mut important = task("important", None, None);
        important.priority.important = true;
        let both = urgent_important(with_status(task("both", None, None), TaskStatus::Wip));
        let states = states_of(&[
            (&urgent, TaskState::Queue),
            (&important, TaskState::Queue),
            (&both, TaskState::Wip),
        ]);
        let out = render_agenda(&[urgent, important, both], &states);
        for marker in ["[U]", "[I]", "[UI]"] {
            assert!(!out.contains(marker), "{marker} in {out:?}");
        }
        assert_eq!(
            out,
            "\nagenda:\n  (none)\n\nunscheduled:\n  p/both [wip]\n  p/important\n  p/urgent\n"
        );
    }

    // R1: every derived state but Queue is appended as ` [<state>]`, on both sections
    #[test]
    fn agenda_appends_every_state_but_queue() {
        let wip = with_status(
            task("a-wip", Some("2026-09-28 09:00"), None),
            TaskStatus::Wip,
        );
        let live = task("b-live", None, None);
        let running = task("c-running", None, None);
        let awaiting = with_status(task("d-awaiting", None, None), TaskStatus::Wip);
        let queue = task("e-queue", None, None);
        let states = states_of(&[
            (&wip, TaskState::Wip),
            (&live, TaskState::Live),
            (&running, TaskState::Running),
            (&awaiting, TaskState::Awaiting),
            (&queue, TaskState::Queue),
        ]);
        let out = render_agenda(&[wip, live, running, awaiting, queue], &states);
        assert_eq!(
            out,
            "\nagenda:\n  2026-09-28 09:00  p/a-wip [wip]\n\nunscheduled:\n  \
             p/b-live [live]\n  p/c-running [running]\n  p/d-awaiting [awaiting]\n  p/e-queue\n"
        );
    }

    // R4: the derived state wins over the stored status: a stored queue task with a working
    // run prints ` [running]`
    #[test]
    fn agenda_prints_the_derived_state_not_the_stored_status() {
        let running = urgent_important(task("busy", Some("2026-09-28 09:00"), Some(30)));
        let states = states_of(&[(&running, TaskState::Running)]);
        let out = render_agenda(&[running], &states);
        assert_eq!(
            out,
            "\nagenda:\n  2026-09-28 09:00-09:30  p/busy [running]\n"
        );
    }

    // R4 fallback: a card missing from the map prints its stored status
    #[test]
    fn agenda_falls_back_to_the_stored_status() {
        let wip = with_status(task("stored-wip", None, None), TaskStatus::Wip);
        let queue = urgent_important(task("stored-queue", None, None));
        let out = render_agenda(&[wip, queue], &HashMap::new());
        assert_eq!(
            out,
            "\nagenda:\n  (none)\n\nunscheduled:\n  p/stored-queue\n  p/stored-wip [wip]\n"
        );
    }

    // R3: a done task is absent whatever the map says, and even with no entry
    #[test]
    fn agenda_leaves_done_tasks_out() {
        let done = urgent_important(with_status(
            task("finished", Some("2026-09-28 09:00"), None),
            TaskStatus::Done,
        ));
        let unmapped = with_status(task("unmapped", None, None), TaskStatus::Done);
        let states = states_of(&[(&done, TaskState::Done)]);
        let out = render_agenda(&[done, unmapped], &states);
        assert_eq!(out, "\nagenda:\n  (none)\n");
    }
}
