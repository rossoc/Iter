//! A board's Retrospective tab (`/board/{id}/retrospective?from=`, task 152): what a two-week
//! period scheduled beside what was done, judged by the board's grace, with the period's comment.

use crate::{load::board_of, parts::all::*, prelude::*};
use chrono::NaiveDateTime;
use iter_core::{
    db::Table,
    front::retro::{Summary, Verdict},
    models::{
        Board, Duration, end_text,
        retro::{Grace, Period, Row},
    },
    reporting::fmt_date,
};
use serde::Deserialize;

const PERIOD_TITLE: &str = "period-title";

/// How a moment of the period is shown: the day and the time.
const MOMENT_FMT: &str = "%a %-d %b, %H:%M";

#[query_params(error = bad_request)]
struct RetroQuery {
    from: Option<String>,
}

#[page("/board/{id}/retrospective")]
pub(super) async fn retro_page(cx: &Cx) -> Result<impl View> {
    let id = path_id(cx)?;
    let query = query_params::<RetroQuery>(cx)?;
    let now = now();
    let period = Period::parse(query.from.as_deref(), now.date());
    let db = fresh_db()?;
    let board = board_of(&db, id)?;
    let rows = db.retro_rows(id, period, now)?;
    let comment = db.retro_comment(id, period.start)?.unwrap_or_default();
    let heading = period_heading(period);
    Ok(view! {
        screen(board: &board, period: period, heading: &heading, rows: &rows, comment: &comment, now: now)
    })
}

#[derive(Deserialize)]
pub struct CommentForm {
    from: Option<String>,
    #[serde(default)]
    comment: String,
}

/// `POST /board/{id}/retrospective`: keeps the period's comment (blank deletes it) and lands
/// back on the same period.
#[route(POST "/board/{id}/retrospective")]
pub(super) async fn save_comment(cx: &Cx, Form(form): Form<CommentForm>) -> Result<Response> {
    let id = path_id(cx)?;
    let period = Period::parse(form.from.as_deref(), now().date());
    let db = fresh_db()?;
    board_of(&db, id)?;
    db.save_retro_comment(id, period.start, &form.comment)?;
    Err(see_other(board_retro_url(id, Some(period.start))).into())
}

/// "21 Sep – 4 Oct 2026" (the year once when both ends share it).
fn period_heading(period: Period) -> String {
    let (start, last) = (period.start, period.last_day());
    let first = match start.format("%Y").to_string() == last.format("%Y").to_string() {
        true => start.format("%-d %b").to_string(),
        false => start.format("%-d %b %Y").to_string(),
    };
    format!("{first} – {}", last.format("%-d %b %Y"))
}

/// The summary line: each verdict that occurs, then the planned and recorded time.
fn summary_text(summary: &Summary) -> String {
    let counts: Vec<String> = Verdict::ALL
        .iter()
        .filter(|v| summary.count(**v) > 0)
        .map(|v| format!("{}: {}", v.label(), summary.count(*v)))
        .collect();
    let time = format!(
        "Planned {}, recorded {}.",
        Duration(summary.planned),
        Duration(summary.recorded)
    );
    match counts.is_empty() {
        true => time,
        false => format!("{}. {time}", counts.join(", ")),
    }
}

/// A row's cells as text: scheduled, done, offset, verdict, planned, recorded.
struct Cells {
    scheduled: String,
    done: String,
    offset: String,
    verdict: Verdict,
    planned: String,
    recorded: String,
}

impl Cells {
    fn of(row: &Row, grace: Grace, now: NaiveDateTime) -> Cells {
        let scheduled = match (row.task.start_time, row.end()) {
            (Some(start), Some(end)) if end > start => {
                format!("{}–{}", start.format(MOMENT_FMT), end_text(start, end))
            }
            (Some(start), _) => start.format(MOMENT_FMT).to_string(),
            (None, _) => "Not scheduled".to_string(),
        };
        let verdict = row.verdict(grace, now);
        let done = match row.done_at {
            Some(at) => at.format(MOMENT_FMT).to_string(),
            None if verdict == Verdict::Done => "Done".to_string(),
            None => "Not done".to_string(),
        };
        let minutes = |m: i64| match m {
            0 => String::new(),
            m => Duration(m).to_string(),
        };
        Cells {
            scheduled,
            done,
            offset: row.offset().unwrap_or_default(),
            verdict,
            planned: minutes(row.planned()),
            recorded: minutes(row.recorded),
        }
    }
}

#[component]
async fn screen(
    board: &Board,
    period: Period,
    heading: &str,
    rows: &[Row],
    comment: &str,
    now: NaiveDateTime,
) -> Result<impl View> {
    let id = board.id();
    let title = [
        heading,
        BoardSection::Retrospective.label(),
        board.name.as_str(),
    ];
    let grace = board.retro_grace;
    let summary = summary_text(&Summary::of(rows, period, grace, now));
    let cells: Vec<(&Row, Cells)> = rows.iter().map(|r| (r, Cells::of(r, grace, now))).collect();
    let this = Period::of(now.date());
    let (previous, next) = (period.previous(), period.next());
    let link = |p: Period, what: &str| {
        (
            board_retro_url(id, Some(p.start)),
            format!("{what} period, {}", period_heading(p)),
        )
    };
    let (prev_href, prev_label) = link(previous, "Previous");
    let (next_href, next_label) = link(next, "Next");
    let start = fmt_date(period.start);
    let grace_note = format!("Grace: {}.", grace.label().to_lowercase());
    Ok(view! {
        site_frame(
            title: &title,
            current: BOARDS,
            board_header(board: board, section: BoardSection::Retrospective)
            <div class="day-head">
                <h2 id=(PERIOD_TITLE) class="day-title"><time datetime=(start.as_str())>(heading)</time></h2>
                <div class="day-tools">
                    <nav class="day-nav" aria-label="Change period">
                        <a class="button" href=(prev_href.as_str()) aria-label=(prev_label.as_str()) rel="prev">(icon(CHEVRON_LEFT))</a>
                        <a class="button" href=(board_retro_url(id, Some(this.start))) if period == this { aria-current="date" }>"This period"</a>
                        <a class="button" href=(next_href.as_str()) aria-label=(next_label.as_str()) rel="next">(icon(CHEVRON_RIGHT))</a>
                    </nav>
                </div>
            </div>
            <p>(summary.as_str()) " " (grace_note.as_str())</p>
            data_table(
                caption: "Tasks scheduled or done in the period",
                columns: &["Task", "Scheduled", "Done", "Offset", "Verdict", "Planned", "Recorded"],
                empty: if rows.is_empty() { Some("Nothing was scheduled or done in this period.") } else { None },
                for (row, c) in cells.iter() {
                    table_row(
                        cell(<a href=(task_url(row.task.id()))>(row.label.as_str())</a>)
                        cell((c.scheduled.as_str()))
                        cell((c.done.as_str()))
                        cell((c.offset.as_str()))
                        cell((c.verdict.label()))
                        cell(class: "mono", (c.planned.as_str()))
                        cell(class: "mono", (c.recorded.as_str()))
                    )
                }
            )
            form_shell(action: board_retro_url(id, None), error: None, submit_label: "Save comment", all_optional: true,
                <input type="hidden" name="from" value=(start.as_str())>
                textarea(name: "comment", label: "Comment", value: comment, hint: "What went well and what to change. Saved empty, it is removed.")
            )
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::fixtures::day;

    #[test]
    fn a_period_is_headed_by_its_first_and_last_day() {
        assert_eq!(
            period_heading(Period::of(day("2026-09-29"))),
            "21 Sep – 4 Oct 2026"
        );
        assert_eq!(
            period_heading(Period::of(day("2026-01-01"))),
            "29 Dec 2025 – 11 Jan 2026"
        );
    }

    #[test]
    fn the_summary_says_only_the_verdicts_that_occur() {
        assert_eq!(
            summary_text(&Summary::default()),
            "Planned 00:00, recorded 00:00."
        );
    }
}
