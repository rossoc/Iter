//! A board's retrospective (task 152), as data: two-week [`Period`]s, the [`Grace`] a board
//! allows, the [`Verdict`] of a task scheduled or done in a period, and the period's
//! [`Summary`]. The rows are read by `Db::retro_rows`.

use crate::models::TaskStatus;
pub use crate::models::retro::{Grace, PERIOD_DAYS, Period, Row, parse_done_at};
use chrono::NaiveDateTime;

/// What became of a task the period scheduled or saw done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    OnTime,
    Late,
    /// Still open, and its end plus the grace is past.
    NotDone,
    /// Still open, its end plus the grace not yet past.
    Pending,
    /// Done with no schedule.
    Unplanned,
    /// Done, but when is not known (done before iter recorded it, with no session).
    Done,
}

impl Verdict {
    pub const ALL: [Verdict; 6] = [
        Verdict::OnTime,
        Verdict::Late,
        Verdict::NotDone,
        Verdict::Pending,
        Verdict::Unplanned,
        Verdict::Done,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Verdict::OnTime => "On time",
            Verdict::Late => "Late",
            Verdict::NotDone => "Not done",
            Verdict::Pending => "Pending",
            Verdict::Unplanned => "Unplanned",
            Verdict::Done => "Done, time unknown",
        }
    }

    fn index(self) -> usize {
        Verdict::ALL
            .iter()
            .position(|v| *v == self)
            .expect("listed")
    }
}

/// The verdict of a task scheduled to end at `end` (none: unscheduled) and done at `done_at`
/// (none: still open), seen at `now`. The bound is `end` plus `grace`, inclusive.
pub fn verdict(
    end: Option<NaiveDateTime>,
    done_at: Option<NaiveDateTime>,
    grace: Grace,
    now: NaiveDateTime,
) -> Verdict {
    match (end, done_at) {
        (None, Some(_)) => Verdict::Unplanned,
        (Some(end), Some(done)) if done <= grace.bound(end) => Verdict::OnTime,
        (Some(_), Some(_)) => Verdict::Late,
        (Some(end), None) if now <= grace.bound(end) => Verdict::Pending,
        (Some(_), None) => Verdict::NotDone,
        (None, None) => Verdict::Pending,
    }
}

/// Minutes as "2h 10m", "1h", "35m".
pub fn hours_minutes(minutes: i64) -> String {
    let (h, m) = (minutes / 60, minutes % 60);
    match (h, m) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// How far `done_at` is from the scheduled `end`: "2h 10m late", "35m early".
pub fn offset(end: NaiveDateTime, done_at: NaiveDateTime) -> String {
    let minutes = (done_at - end).num_minutes();
    match minutes {
        0 => "At the end".to_string(),
        m if m > 0 => format!("{} late", hours_minutes(m)),
        m => format!("{} early", hours_minutes(-m)),
    }
}

/// A row's meaning: its verdict and its offset (the row itself is `models::retro`'s).
impl Row {
    pub fn verdict(&self, grace: Grace, now: NaiveDateTime) -> Verdict {
        if self.task.status == TaskStatus::Done && self.done_at.is_none() {
            return Verdict::Done;
        }
        verdict(self.end(), self.done_at, grace, now)
    }

    /// The offset of the completion from the scheduled end, when both are known.
    pub fn offset(&self) -> Option<String> {
        Some(offset(self.end()?, self.done_at?))
    }
}

/// A period at a glance: how many rows got each verdict, the planned and recorded minutes.
#[derive(Debug, Clone, Default)]
pub struct Summary {
    counts: [usize; Verdict::ALL.len()],
    /// The minutes the period scheduled: a row scheduled in an earlier period and done in this
    /// one is not counted (its earlier period planned it).
    pub planned: i64,
    pub recorded: i64,
}

impl Summary {
    pub fn of(rows: &[Row], period: Period, grace: Grace, now: NaiveDateTime) -> Summary {
        let mut out = Summary::default();
        for row in rows {
            out.counts[row.verdict(grace, now).index()] += 1;
            if row.task.start_time.is_some_and(|s| period.holds(s.date())) {
                out.planned += row.planned();
            }
            out.recorded += row.recorded;
        }
        out
    }

    pub fn count(&self, verdict: Verdict) -> usize {
        self.counts[verdict.index()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_read_as_hours_and_minutes() {
        assert_eq!(hours_minutes(0), "0m");
        assert_eq!(hours_minutes(35), "35m");
        assert_eq!(hours_minutes(60), "1h");
        assert_eq!(hours_minutes(130), "2h 10m");
    }
}
