//! Task 152, step 2: the board's retrospective, in core. `iter_core::front::retro` holds the pure
//! part: two-week [`Period`]s anchored on Monday 2024-01-01, the [`Grace`] a board allows, the
//! [`Verdict`] of a task and the offset of its completion; `Db` reads a period's rows (scheduled
//! or done in it, with the time recorded in it) and keeps one comment per board and period.
//!
//! An integration test, so it fails to compile alone (there is no `front::retro` yet) and leaves
//! the crate's own unit tests running.

use chrono::NaiveDate;
use iter_core::db::{Db, Table};
use iter_core::fixtures::{self, add_session, day, dt};
use iter_core::front::retro::{Grace, Period, Summary, Verdict, offset, verdict};
use iter_core::models::{Board, Duration, Project, Task, TaskStatus};

// ---------------------------------------------------------------- R7 periods

/// R7: a period is 14 days from a Monday, counted from Monday 2024-01-01; any day snaps to the
/// start of its period, across a year's end and before the anchor too.
#[test]
fn a_day_snaps_to_its_two_week_period() {
    for (any, start) in [
        ("2024-01-01", "2024-01-01"),
        ("2024-01-14", "2024-01-01"),
        ("2024-01-15", "2024-01-15"),
        ("2026-09-29", "2026-09-21"),
        ("2026-10-04", "2026-09-21"),
        ("2026-10-05", "2026-10-05"),
        ("2025-12-31", "2025-12-29"),
        ("2026-01-01", "2025-12-29"),
        ("2023-12-31", "2023-12-18"),
    ] {
        let period = Period::of(day(any));
        assert_eq!(period.start, day(start), "{any}");
        assert_eq!(period.end(), day(start) + chrono::Days::new(14), "{any}");
    }
    let period = Period::of(day("2026-09-29"));
    assert_eq!(period.previous().start, day("2026-09-07"));
    assert_eq!(period.next().start, day("2026-10-05"));
}

/// R7: the page's `from` is snapped to its period; none, or one that is not a date, is the
/// period holding today.
#[test]
fn a_missing_or_bad_from_is_this_period() {
    let today = day("2026-12-03");
    assert_eq!(Period::parse(None, today).start, day("2026-11-30"));
    assert_eq!(
        Period::parse(Some("nonsense"), today).start,
        day("2026-11-30")
    );
    assert_eq!(
        Period::parse(Some("2026-09-29"), today).start,
        day("2026-09-21")
    );
}

// ---------------------------------------------------------------- R9 grace and verdict

/// R9: the grace a board picks, as its settings form and the database spell it; `day` unless
/// set.
#[test]
fn a_grace_is_spelled_none_15m_1h_or_day() {
    for (text, grace) in [
        ("none", Grace::Exact),
        ("15m", Grace::Quarter),
        ("1h", Grace::Hour),
        ("day", Grace::Day),
    ] {
        assert_eq!(Grace::parse(text), Some(grace), "{text}");
        assert_eq!(grace.as_str(), text);
    }
    assert_eq!(Grace::parse("2h"), None);
    assert_eq!(Grace::default(), Grace::Day);
    assert_eq!(Board::template().retro_grace, Grace::Day);
}

/// R9: on time when done by the scheduled end plus the grace (`day`: by the end of the
/// scheduled day), late after it; open: pending until that bound, not done once it is past;
/// done with no schedule: unplanned. Each grace on its boundary.
#[test]
fn the_verdict_holds_on_the_grace_boundaries() {
    let end = Some(dt("2026-09-29 10:00"));
    let now = dt("2026-12-03 12:00");
    let done = |grace, at: &str| verdict(end, Some(dt(at)), grace, now);
    for (grace, last_on_time, first_late) in [
        (Grace::Exact, "2026-09-29 10:00", "2026-09-29 10:01"),
        (Grace::Quarter, "2026-09-29 10:15", "2026-09-29 10:16"),
        (Grace::Hour, "2026-09-29 11:00", "2026-09-29 11:01"),
        (Grace::Day, "2026-09-29 23:59", "2026-09-30 00:00"),
    ] {
        assert_eq!(
            done(grace, "2026-09-29 08:00"),
            Verdict::OnTime,
            "{grace:?} early"
        );
        assert_eq!(done(grace, last_on_time), Verdict::OnTime, "{grace:?}");
        assert_eq!(done(grace, first_late), Verdict::Late, "{grace:?}");
    }
    let open = |grace, now: &str| verdict(end, None, grace, dt(now));
    assert_eq!(open(Grace::Exact, "2026-09-29 10:00"), Verdict::Pending);
    assert_eq!(open(Grace::Exact, "2026-09-29 10:01"), Verdict::NotDone);
    assert_eq!(open(Grace::Hour, "2026-09-29 11:00"), Verdict::Pending);
    assert_eq!(open(Grace::Hour, "2026-09-29 11:01"), Verdict::NotDone);
    assert_eq!(open(Grace::Day, "2026-09-29 23:59"), Verdict::Pending);
    assert_eq!(open(Grace::Day, "2026-09-30 00:00"), Verdict::NotDone);
    assert_eq!(
        verdict(None, Some(dt("2026-09-29 10:00")), Grace::Day, now),
        Verdict::Unplanned
    );
    for (v, label) in [
        (Verdict::OnTime, "On time"),
        (Verdict::Late, "Late"),
        (Verdict::NotDone, "Not done"),
        (Verdict::Pending, "Pending"),
        (Verdict::Unplanned, "Unplanned"),
    ] {
        assert_eq!(v.label(), label);
    }
}

/// R8 (task 502 R1): how far the completion was from the scheduled end, its minutes spelled
/// `hh:mm` as every other duration on the page.
#[test]
fn the_offset_says_how_late_or_early() {
    let end = dt("2026-09-29 10:00");
    for (done, said) in [
        ("2026-09-29 12:10", "02:10 late"),
        ("2026-09-29 09:25", "00:35 early"),
        ("2026-09-29 11:00", "01:00 late"),
        ("2026-09-29 10:00", "At the end"),
    ] {
        assert_eq!(offset(end, dt(done)), said, "{done}");
    }
}

/// Task 502 R5: `Verdict::ALL` lists the verdicts in declaration order, so a verdict's place
/// in it is its discriminant.
#[test]
fn the_verdicts_are_listed_in_declaration_order() {
    for (i, v) in Verdict::ALL.into_iter().enumerate() {
        assert_eq!(v as usize, i, "{v:?}");
    }
}

// ---------------------------------------------------------------- R8, R10 rows

/// A database in a scratch file, and a second connection to it that writes what no API does
/// (a `done_at` at a chosen time).
fn scratch_db(tag: &str) -> (Db, rusqlite::Connection) {
    iter_core::config::load_defaults();
    let dir = fixtures::scratch(tag);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    let path = dir.join("iter.db");
    let db = Db::open(&path).expect("opens");
    let raw = rusqlite::Connection::open(&path).expect("opens again");
    (db, raw)
}

fn set_done_at(raw: &rusqlite::Connection, id: i64, at: &str) {
    raw.execute(
        "UPDATE tasks SET done_at = ?2 WHERE id = ?1",
        rusqlite::params![id, at],
    )
    .expect("sets done_at");
}

struct Sample {
    board: i64,
    planned_done: i64,
    planned_open: i64,
    unplanned_done: i64,
    later_done: i64,
}

/// Board `work` with project `app` and, off the board, `off`. In the period 2026-09-21 to
/// 2026-10-05: `planned done` (Tue 29 09:00 for 1h, done 11:10), `planned open` (Wed 30 14:00 for
/// 30m), `unplanned done` (done Thu 1 Oct 08:00); `later done` scheduled in the period but done
/// after it; `next period` and `previous period` outside it; `elsewhere` on another board.
fn sample(db: &Db, raw: &rusqlite::Connection) -> Sample {
    let board = db.insert(&fixtures::board("work")).expect("board");
    let app = db
        .insert(&Project {
            board_id: Some(board),
            ..fixtures::project("app")
        })
        .expect("project");
    let off = db.insert(&fixtures::project("off")).expect("project");
    let add = |project: i64, name: &str, status, start: Option<&str>, minutes: Option<i64>| {
        db.insert(&Task {
            status,
            start_time: start.map(dt),
            duration: minutes.map(Duration),
            ..fixtures::task(project, name)
        })
        .expect("task")
    };
    let planned_done = add(
        app,
        "planned done",
        TaskStatus::Done,
        Some("2026-09-29 09:00"),
        Some(60),
    );
    set_done_at(raw, planned_done, "2026-09-29 11:10");
    let planned_open = add(
        app,
        "planned open",
        TaskStatus::Queue,
        Some("2026-09-30 14:00"),
        Some(30),
    );
    let unplanned_done = add(app, "unplanned done", TaskStatus::Done, None, None);
    set_done_at(raw, unplanned_done, "2026-10-01 08:00");
    let later_done = add(
        app,
        "later done",
        TaskStatus::Done,
        Some("2026-10-04 16:00"),
        Some(90),
    );
    set_done_at(raw, later_done, "2026-10-06 09:00");
    let next = add(
        app,
        "next period",
        TaskStatus::Done,
        Some("2026-10-05 09:00"),
        Some(60),
    );
    set_done_at(raw, next, "2026-10-05 10:00");
    let previous = add(
        app,
        "previous period",
        TaskStatus::Done,
        Some("2026-09-20 09:00"),
        Some(60),
    );
    set_done_at(raw, previous, "2026-09-20 23:59");
    let elsewhere = add(
        off,
        "elsewhere",
        TaskStatus::Done,
        Some("2026-09-29 09:00"),
        Some(60),
    );
    set_done_at(raw, elsewhere, "2026-09-29 10:00");
    Sample {
        board,
        planned_done,
        planned_open,
        unplanned_done,
        later_done,
    }
}

/// R8: a period's rows are the board's tasks scheduled in it plus those done in it, once each,
/// by start then completion (a task with no start after the scheduled ones); a task of another
/// period or another board is left out. Each row has its completion time.
#[test]
fn a_period_lists_what_was_scheduled_or_done_in_it() {
    let (db, raw) = scratch_db("retro-rows");
    let s = sample(&db, &raw);
    let now = dt("2026-12-03 12:00");
    let rows = db
        .retro_rows(s.board, Period::of(day("2026-09-29")), now)
        .expect("rows");
    let ids: Vec<i64> = rows.iter().map(|r| r.task.id()).collect();
    assert_eq!(
        ids,
        [
            s.planned_done,
            s.planned_open,
            s.later_done,
            s.unplanned_done
        ]
    );
    assert_eq!(rows[0].done_at, Some(dt("2026-09-29 11:10")));
    assert_eq!(rows[0].end(), Some(dt("2026-09-29 10:00")));
    assert_eq!(rows[1].done_at, None);
    assert_eq!(rows[3].end(), None);
    assert!(rows[0].label.contains("planned done"), "{}", rows[0].label);
    let verdicts: Vec<Verdict> = rows.iter().map(|r| r.verdict(Grace::Hour, now)).collect();
    assert_eq!(
        verdicts,
        [
            Verdict::Late,
            Verdict::NotDone,
            Verdict::Late,
            Verdict::Unplanned
        ]
    );
}

/// R10: a row's recorded time is its sessions' time inside the period: a session across the
/// period's start counts from it, an open one up to now; the summary counts the verdicts and
/// adds the planned and recorded minutes.
#[test]
fn a_row_records_the_time_worked_in_the_period() {
    let (db, raw) = scratch_db("retro-recorded");
    let s = sample(&db, &raw);
    // 30 minutes before the period's start, 30 after it: 30 count
    add_session(
        &db,
        s.planned_done,
        dt("2026-09-20 23:30"),
        Some(dt("2026-09-21 00:30")),
    );
    add_session(
        &db,
        s.planned_done,
        dt("2026-09-29 09:00"),
        Some(dt("2026-09-29 10:15")),
    );
    // open: up to now, inside the period
    let now = dt("2026-09-30 14:20");
    add_session(&db, s.planned_open, dt("2026-09-30 14:00"), None);
    let rows = db
        .retro_rows(s.board, Period::of(day("2026-09-29")), now)
        .expect("rows");
    let recorded = |id: i64| {
        rows.iter()
            .find(|r| r.task.id() == id)
            .map(|r| r.recorded)
            .expect("the row")
    };
    assert_eq!(recorded(s.planned_done), 30 + 75);
    assert_eq!(recorded(s.planned_open), 20);
    assert_eq!(recorded(s.unplanned_done), 0);

    let summary = Summary::of(&rows, Period::of(day("2026-09-29")), Grace::Day, now);
    assert_eq!(summary.count(Verdict::OnTime), 1);
    assert_eq!(summary.count(Verdict::Pending), 1);
    assert_eq!(summary.count(Verdict::Late), 1);
    assert_eq!(summary.count(Verdict::Unplanned), 1);
    assert_eq!(summary.count(Verdict::NotDone), 0);
    assert_eq!(summary.planned, 60 + 30 + 90);
    assert_eq!(summary.recorded, 105 + 20);
}

/// R20: the summary's planned time is what the period scheduled: a task scheduled in the
/// period before and done in this one is a row, but its duration is not this period's plan.
#[test]
fn the_planned_time_counts_only_what_the_period_scheduled() {
    let (db, raw) = scratch_db("retro-planned");
    let s = sample(&db, &raw);
    let period = Period::of(day("2026-10-05"));
    let now = dt("2026-12-03 12:00");
    let rows = db.retro_rows(s.board, period, now).expect("rows");
    let names: Vec<&str> = rows.iter().map(|r| r.task.name.as_str()).collect();
    assert!(
        names.contains(&"later done") && names.contains(&"next period"),
        "{names:?}"
    );
    let summary = Summary::of(&rows, period, Grace::Day, now);
    assert_eq!(
        summary.planned, 60,
        "only \"next period\" was scheduled in it"
    );
}

// ---------------------------------------------------------------- R9, R11 storage

/// R9: a board keeps its grace; R11: one comment per board and period, replaced when saved
/// again, deleted when saved empty, and gone with its board.
#[test]
fn a_board_keeps_its_grace_and_a_comment_per_period() {
    let (db, raw) = scratch_db("retro-comment");
    let board = db.insert(&fixtures::board("work")).expect("board");
    let mut stored: Board = db.get(board).expect("reads").expect("the board");
    assert_eq!(stored.retro_grace, Grace::Day);
    stored.retro_grace = Grace::Quarter;
    db.update(board, &stored).expect("saves");
    let stored: Board = db.get(board).expect("reads").expect("the board");
    assert_eq!(stored.retro_grace, Grace::Quarter);

    let (first, second): (NaiveDate, NaiveDate) = (day("2026-09-21"), day("2026-10-05"));
    assert_eq!(db.retro_comment(board, first).expect("reads"), None);
    db.save_retro_comment(board, first, "Too many meetings.")
        .expect("saves");
    db.save_retro_comment(board, second, "Better.")
        .expect("saves");
    db.save_retro_comment(board, first, "Too many meetings, again.")
        .expect("saves");
    assert_eq!(
        db.retro_comment(board, first).expect("reads").as_deref(),
        Some("Too many meetings, again.")
    );
    db.save_retro_comment(board, second, "  ").expect("saves");
    assert_eq!(db.retro_comment(board, second).expect("reads"), None);
    let rows = |raw: &rusqlite::Connection| -> i64 {
        raw.query_row("SELECT COUNT(*) FROM retrospectives", [], |r| r.get(0))
            .expect("counts")
    };
    assert_eq!(rows(&raw), 1, "an empty comment deletes its row");
    db.delete::<Board>(board).expect("deletes");
    assert_eq!(rows(&raw), 0, "a board's comments go with it");
}
