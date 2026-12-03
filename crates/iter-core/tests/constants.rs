//! Task 176 R3, R4: the values the web repeats are iter-core's constants.

use iter_core::{
    front::{
        day::{Day, HOURS},
        matrix::{BACKLOG_TARGET, QUADRANTS},
    },
    models::{DEFAULT_DURATION, Duration},
};

/// R3: the matrix's "not placed" list is the drop target `left`, next to `QUADRANTS` and none of
/// theirs.
#[test]
fn the_backlog_target_is_none_of_the_quadrants() {
    assert_eq!(BACKLOG_TARGET, "left");
    assert!(QUADRANTS.iter().all(|q| q.target != BACKLOG_TARGET));
}

/// R4: a day has `HOURS` hours, and a task dropped on one lasts `DEFAULT_DURATION`.
#[test]
fn a_day_has_hours_and_a_task_a_default_duration() {
    assert_eq!(HOURS, 24);
    assert_eq!(Day::default().hours.len(), HOURS);
    assert_eq!(DEFAULT_DURATION, Duration(60));
}
