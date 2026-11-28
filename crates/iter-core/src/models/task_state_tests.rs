//! R1 of task 340: [`TaskState`], what a task is doing now, on top of the stored [`TaskStatus`]:
//! `Queue`, `Wip`, `Live` (its tmux session is open), `Running` (an agent run works on it),
//! `Awaiting` (the claude in its session waits for the user) and `Done`.
//!
//! The API these tests assume: `models::TaskState` with `ALL`, `as_str`, `label` and `parse`,
//! and the pure precedence function `TaskState::derive(stored, live, running, awaiting)`.
//! Fails today: there is no `TaskState`.

use crate::models::{TaskState, TaskStatus};

/// The precedence, written out on its own: a stored `Done` wins, then `Awaiting` (only while
/// the session is live), then `Running`, then `Live`, then the stored `Wip`/`Queue`.
fn expected(stored: TaskStatus, live: bool, running: bool, awaiting: bool) -> TaskState {
    if stored == TaskStatus::Done {
        TaskState::Done
    } else if awaiting && live {
        TaskState::Awaiting
    } else if running {
        TaskState::Running
    } else if live {
        TaskState::Live
    } else if stored == TaskStatus::Wip {
        TaskState::Wip
    } else {
        TaskState::Queue
    }
}

/// Every combination of the stored status and the three facts.
#[test]
fn the_state_follows_the_precedence_for_every_combination() {
    for stored in TaskStatus::ALL {
        for live in [false, true] {
            for running in [false, true] {
                for awaiting in [false, true] {
                    assert_eq!(
                        TaskState::derive(stored, live, running, awaiting),
                        expected(stored, live, running, awaiting),
                        "stored {stored:?}, live {live}, running {running}, awaiting {awaiting}"
                    );
                }
            }
        }
    }
}

/// The cases the precedence turns on, named.
#[test]
fn the_cases_that_decide_it() {
    use TaskState::*;
    let (q, w, d) = (TaskStatus::Queue, TaskStatus::Wip, TaskStatus::Done);
    // nothing going on: the stored status
    assert_eq!(TaskState::derive(q, false, false, false), Queue);
    assert_eq!(TaskState::derive(w, false, false, false), Wip);
    assert_eq!(TaskState::derive(d, false, false, false), Done);
    // done stays done, whatever is still open
    assert_eq!(TaskState::derive(d, true, true, true), Done);
    // claude waits in a live session: that is what the user must know, even with a run working
    assert_eq!(TaskState::derive(w, true, false, true), Awaiting);
    assert_eq!(TaskState::derive(w, true, true, true), Awaiting);
    // an agent works on it: running, open session or not
    assert_eq!(TaskState::derive(q, false, true, false), Running);
    assert_eq!(TaskState::derive(w, true, true, false), Running);
    // a session is open and nothing else
    assert_eq!(TaskState::derive(w, true, false, false), Live);
    assert_eq!(TaskState::derive(q, true, false, false), Live);
}

/// The hard edge: a marker left behind with no session (claude killed, the session closed
/// before its hook ran) is not Awaiting; the task is Running, Live or its stored status.
#[test]
fn a_stale_marker_without_a_live_session_is_ignored() {
    let (q, w) = (TaskStatus::Queue, TaskStatus::Wip);
    assert_eq!(TaskState::derive(w, false, false, true), TaskState::Wip);
    assert_eq!(TaskState::derive(q, false, false, true), TaskState::Queue);
    assert_eq!(TaskState::derive(w, false, true, true), TaskState::Running);
}

/// The words: `as_str` is what `--status` takes and the graph's `iter:status` says, and
/// `parse` reads it back; the stored statuses keep their words.
#[test]
fn every_state_round_trips_through_its_word() {
    assert_eq!(TaskState::ALL.len(), 6);
    let words: Vec<&str> = TaskState::ALL.iter().map(|s| s.as_str()).collect();
    assert_eq!(
        words,
        ["queue", "wip", "live", "running", "awaiting", "done"]
    );
    for state in TaskState::ALL {
        assert_eq!(TaskState::parse(state.as_str()), Some(state), "{state:?}");
    }
    for stored in TaskStatus::ALL {
        let state = TaskState::parse(stored.as_str()).expect("a stored status is a state");
        assert_eq!(state.as_str(), stored.as_str());
    }
    for bad in ["", "Running", "await", "queued", "lost"] {
        assert_eq!(TaskState::parse(bad), None, "{bad:?}");
    }
}

/// Each state has a label of its own to show (the web chip, a report); the stored ones keep
/// the labels they had.
#[test]
fn every_state_has_a_label_of_its_own() {
    let labels: Vec<&str> = TaskState::ALL.iter().map(|s| s.label()).collect();
    assert!(labels.iter().all(|l| !l.is_empty()), "{labels:?}");
    let mut unique = labels.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), labels.len(), "labels repeat: {labels:?}");
    for stored in TaskStatus::ALL {
        let state = TaskState::parse(stored.as_str()).expect("a state");
        assert_eq!(state.label(), stored.label(), "{stored:?}");
    }
}
