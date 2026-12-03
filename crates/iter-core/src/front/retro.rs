//! A board's retrospective (task 152), as data: two-week [`Period`]s, the [`Grace`] a board
//! allows, the [`Verdict`] of a task scheduled or done in a period, and the period's
//! [`Summary`]. The rows are read by `Db::retro_rows`.

use crate::models::{START_TIME_FMT, Task, TaskStatus};
use crate::reporting::parse_day;
use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

/// How long a period is, in days.
pub const PERIOD_DAYS: u64 = 14;

/// Fourteen days from a Monday, counted from Monday 2024-01-01: the retrospective's unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub start: NaiveDate,
}

impl Period {
    fn anchor() -> NaiveDate {
        NaiveDate::from_ymd_opt(2024, 1, 1).expect("a date")
    }

    /// The period holding `day` (floor division: a day before the anchor works too).
    pub fn of(day: NaiveDate) -> Period {
        let anchor = Self::anchor();
        let k = (day - anchor).num_days().div_euclid(PERIOD_DAYS as i64);
        Period {
            start: anchor + TimeDelta::days(k * PERIOD_DAYS as i64),
        }
    }

    /// The period a page's `from` names, snapped; none, or not a date, is the one of `today`.
    pub fn parse(from: Option<&str>, today: NaiveDate) -> Period {
        Period::of(from.and_then(|d| parse_day(d.trim()).ok()).unwrap_or(today))
    }

    /// The day after the period (exclusive).
    pub fn end(self) -> NaiveDate {
        self.start + Days::new(PERIOD_DAYS)
    }

    /// The period's last day.
    pub fn last_day(self) -> NaiveDate {
        self.start + Days::new(PERIOD_DAYS - 1)
    }

    pub fn previous(self) -> Period {
        Period {
            start: self.start - Days::new(PERIOD_DAYS),
        }
    }

    pub fn next(self) -> Period {
        Period { start: self.end() }
    }

    pub fn holds(self, day: NaiveDate) -> bool {
        self.start <= day && day < self.end()
    }
}

/// How long after its scheduled end a task may be done and still be on time: the board's
/// irrelevance bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grace {
    /// Done by the scheduled end.
    Exact,
    Quarter,
    Hour,
    /// Done by the end of the day the schedule ends.
    #[default]
    Day,
}

impl Grace {
    pub const ALL: [Grace; 4] = [Grace::Exact, Grace::Quarter, Grace::Hour, Grace::Day];

    pub fn parse(text: &str) -> Option<Grace> {
        Grace::ALL.into_iter().find(|g| g.as_str() == text.trim())
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Grace::Exact => "none",
            Grace::Quarter => "15m",
            Grace::Hour => "1h",
            Grace::Day => "day",
        }
    }

    /// The choice as a form offers it.
    pub fn label(self) -> &'static str {
        match self {
            Grace::Exact => "By the scheduled end",
            Grace::Quarter => "Up to 15 minutes after the end",
            Grace::Hour => "Up to 1 hour after the end",
            Grace::Day => "By the end of the scheduled day",
        }
    }

    /// The last moment (inclusive) a task ending at `end` is on time.
    pub fn bound(self, end: NaiveDateTime) -> NaiveDateTime {
        match self {
            Grace::Exact => end,
            Grace::Quarter => end + TimeDelta::minutes(15),
            Grace::Hour => end + TimeDelta::hours(1),
            Grace::Day => end
                .date()
                .and_time(NaiveTime::from_hms_opt(23, 59, 59).expect("a time")),
        }
    }
}

impl ToSql for Grace {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.as_str().to_sql()
    }
}

impl FromSql for Grace {
    /// An unknown value reads as the default, so a row written by a newer build stays loadable.
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(Grace::parse(value.as_str()?).unwrap_or_default())
    }
}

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

/// A task of the period: scheduled in it, done in it, or both.
#[derive(Debug, Clone)]
pub struct Row {
    /// `<project>/<task> #id`.
    pub label: String,
    pub task: Task,
    pub done_at: Option<NaiveDateTime>,
    /// Minutes of its sessions inside the period (an open one up to now).
    pub recorded: i64,
}

impl Row {
    /// The scheduled end: start plus duration (the start alone with no duration).
    pub fn end(&self) -> Option<NaiveDateTime> {
        let start = self.task.start_time?;
        Some(start + TimeDelta::minutes(self.planned()))
    }

    /// The planned minutes: the duration of a scheduled task, else none.
    pub fn planned(&self) -> i64 {
        match self.task.start_time {
            Some(_) => self.task.duration.map(|d| d.minutes()).unwrap_or(0),
            None => 0,
        }
    }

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

/// A `done_at` as stored (`START_TIME_FMT`); anything else is unknown.
pub fn parse_done_at(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.trim(), START_TIME_FMT).ok()
}

/// A period at a glance: how many rows got each verdict, the planned and recorded minutes.
#[derive(Debug, Clone, Default)]
pub struct Summary {
    counts: [usize; Verdict::ALL.len()],
    pub planned: i64,
    pub recorded: i64,
}

impl Summary {
    pub fn of(rows: &[Row], grace: Grace, now: NaiveDateTime) -> Summary {
        let mut out = Summary::default();
        for row in rows {
            out.counts[row.verdict(grace, now).index()] += 1;
            out.planned += row.planned();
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

    #[test]
    fn a_period_holds_its_fourteen_days() {
        let p = Period::of(NaiveDate::from_ymd_opt(2026, 9, 29).unwrap());
        assert!(p.holds(p.start) && p.holds(p.last_day()) && !p.holds(p.end()));
    }
}
