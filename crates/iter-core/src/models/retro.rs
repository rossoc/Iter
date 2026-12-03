//! The retrospective's stored and read types (task 152): two-week [`Period`]s, the [`Grace`] a
//! board allows (a `boards` column), and a period's [`Row`] as `Db::retro_rows` reads it (its
//! `done_at` parsed by `models::parse_start_time`). What they mean (verdicts, offsets, the summary) is `front::retro`.

use super::Task;
use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

/// How long a period is, in days.
const PERIOD_DAYS: u64 = 14;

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

    /// The period a page's `from` (`YYYY-MM-DD`) names, snapped; none, or not a date, is the one
    /// of `today`.
    pub fn parse(from: Option<&str>, today: NaiveDate) -> Period {
        let day = from.and_then(|d| d.trim().parse::<NaiveDate>().ok());
        Period::of(day.unwrap_or(today))
    }

    /// The day after the period (exclusive).
    pub fn end(self) -> NaiveDate {
        self.start + Days::new(PERIOD_DAYS)
    }

    /// The period's last day.
    pub fn last_day(self) -> NaiveDate {
        self.start + Days::new(PERIOD_DAYS - 1)
    }

    /// The period as moments: its first midnight and the one after its last day (exclusive).
    pub fn bounds(self) -> (NaiveDateTime, NaiveDateTime) {
        (
            self.start.and_time(NaiveTime::MIN),
            self.end().and_time(NaiveTime::MIN),
        )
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

/// A task of the period: scheduled in it, done in it, or both. Its verdict and offset are
/// `front::retro`'s.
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_period_holds_its_fourteen_days() {
        let p = Period::of(NaiveDate::from_ymd_opt(2026, 9, 29).unwrap());
        assert!(p.holds(p.start) && p.holds(p.last_day()) && !p.holds(p.end()));
    }
}
