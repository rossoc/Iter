//! The retrospective's reads and its comments (task 152): a period's rows with the time recorded
//! in it, and one comment per board and period.

use super::*;
use crate::models::retro::{Period, Row, parse_done_at};
use chrono::NaiveDateTime;

impl Db {
    /// The tasks of board `board_id` scheduled in `period` or done in it, once each, by start then
    /// completion, the unscheduled last; each with the minutes its sessions recorded inside the
    /// period (an open one up to `now`). Two queries.
    pub fn retro_rows(
        &self,
        board_id: i64,
        period: Period,
        now: NaiveDateTime,
    ) -> Result<Vec<Row>> {
        // dates as bounds: `start_time` has seconds and `done_at` none, and a date compares
        // below both forms of its own midnight
        let (from, to) = (period.start.to_string(), period.end().to_string());
        let name = Task::COLUMNS.len() + 1;
        let mut rows = self.query_all(
            &format!(
                "SELECT {}, p.name, t.done_at FROM tasks t JOIN projects p ON p.id = t.project_id
                 WHERE p.board_id = ?1
                   AND ((t.start_time >= ?2 AND t.start_time < ?3)
                        OR (t.done_at >= ?2 AND t.done_at < ?3))",
                task_columns("t.", true)
            ),
            params![board_id, from, to],
            |row| {
                let task = Task::from_row(row)?;
                let done_at = row
                    .get::<_, Option<String>>(name + 1)?
                    .as_deref()
                    .and_then(parse_done_at);
                Ok(Row {
                    label: TaskLabel {
                        id: task.id(),
                        project: row.get(name)?,
                        title: task.name.clone(),
                    }
                    .to_string(),
                    task,
                    done_at,
                    recorded: 0,
                })
            },
        )?;
        rows.sort_by_key(|r| (r.task.start_time.is_none(), r.task.start_time, r.done_at));
        let ids: Vec<i64> = rows.iter().map(|r| r.task.id()).collect();
        let sessions: Vec<Session> = self.find_all(
            "WHERE task_id IN (SELECT value FROM json_each(?1))
               AND start < ?3 AND (end IS NULL OR end > ?2)",
            params![json_ids(&ids), from, to],
        )?;
        let (start, end) = (
            period.start.and_time(chrono::NaiveTime::MIN),
            period.end().and_time(chrono::NaiveTime::MIN),
        );
        let mut seconds: HashMap<i64, i64> = HashMap::new();
        for s in sessions {
            let (a, b) = (s.start.max(start), s.end.unwrap_or(now).min(end));
            if b > a {
                *seconds.entry(s.task_id).or_default() += (b - a).num_seconds();
            }
        }
        for row in &mut rows {
            row.recorded = seconds.get(&row.task.id()).copied().unwrap_or(0) / 60;
        }
        Ok(rows)
    }

    /// The comment of board `board_id` on the period starting `period_start`, if any.
    pub fn retro_comment(&self, board_id: i64, period_start: NaiveDate) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT comment FROM retrospectives WHERE board_id = ?1 AND period_start = ?2",
                params![board_id, period_start.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Keeps `comment` as board `board_id`'s on the period starting `period_start`, replacing
    /// any; a blank one deletes it.
    pub fn save_retro_comment(
        &self,
        board_id: i64,
        period_start: NaiveDate,
        comment: &str,
    ) -> Result<()> {
        let start = period_start.to_string();
        match comment.trim().is_empty() {
            true => self.conn.execute(
                "DELETE FROM retrospectives WHERE board_id = ?1 AND period_start = ?2",
                params![board_id, start],
            )?,
            false => self.conn.execute(
                "INSERT INTO retrospectives (board_id, period_start, comment) VALUES (?1, ?2, ?3)
                 ON CONFLICT (board_id, period_start) DO UPDATE SET comment = excluded.comment",
                params![board_id, start, comment],
            )?,
        };
        Ok(())
    }
}
