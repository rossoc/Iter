//! A board's day agenda (`/board/{id}?date=`): the day beside the lists of unscheduled tasks.

use crate::{
    pages::board::{
        agenda_cards::{Cards, Fold, NOT_SCHEDULED, day_url, links, side},
        board_cards::{CLOCK_FMT, CardCtx},
        board_page::{BoardPage, board_screen, load_board},
        pick::{Picked, moved_note, pick_fields},
    },
    parts::all::*,
    prelude::*,
};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use iter_core::{
    db::Table,
    front::day::{Day, hour_label, hour_target, neighbours, split},
    reporting::{fmt_date, parse_day},
};

const DAY_TITLE: &str = "day-title";

#[query_params(error = bad_request)]
struct AgendaQuery {
    date: Option<String>,
    pick: Option<String>,
    moved: Option<String>,
    side: Option<String>,
}

fn day_from(date: Option<&str>, today: NaiveDate) -> NaiveDate {
    date.and_then(|d| parse_day(d).ok()).unwrap_or(today)
}

#[page("/board/{id}")]
pub(super) async fn show(cx: &Cx) -> Result<impl View> {
    let id = path_id(cx)?;
    let query = query_params::<AgendaQuery>(cx)?;
    let now = now();
    let day = day_from(query.date.as_deref(), now.date());
    let folded = query.side.as_deref() == Some("off");
    let today = now.date();
    // folded, the side lists are counts: only the day's cards are read; either way the day's
    // done cards stay in their hours (task 152)
    let page = load_board(
        id,
        query.pick.as_deref(),
        query.moved.as_deref(),
        folded,
        |db| {
            let mut cards = db.cards_unfinished(id)?;
            cards.extend(db.cards_done_on_day(id, day)?);
            Ok(cards)
        },
        |db| {
            Ok((
                db.cards_on_day(id, day)?,
                db.count_unscheduled(id, day, today)?,
            ))
        },
        |cards| split(cards, day, today),
    )?;
    let lead = page
        .picked
        .as_ref()
        .map(|p| p.words().title(&p.title))
        .unwrap_or_default();
    let short = day.format("%a %-d %b").to_string();
    Ok(view! {
        screen(page: &page, day: day, now: now, folded: folded, lead: &lead, short: &short)
    })
}

fn now_line(now: NaiveDateTime, day: NaiveDate, h: usize) -> Option<Now> {
    (now.date() == day && now.hour() as usize == h).then(|| Now {
        at: (now.minute() as f32 * 60.0 + now.second() as f32) / 3600.0,
        text: format!("Now, {}", now.format(CLOCK_FMT)),
    })
}

fn today_url(id: i64, today: NaiveDate, picked: Option<i64>, folded: bool) -> String {
    let link = match picked {
        Some(_) => day_url(id, today, picked),
        None => format!("{}#now", board_day_url(id, today)),
    };
    with_side(link, folded)
}

fn moved_to(task: &Picked) -> String {
    Some(task.state())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unscheduled".into())
}

#[component]
async fn screen(
    page: &BoardPage<Day, (usize, usize)>,
    day: NaiveDate,
    now: NaiveDateTime,
    folded: bool,
    lead: &str,
    short: &str,
) -> Result<impl View> {
    let BoardPage {
        board,
        colors,
        picked,
        moved,
        states,
        data: split,
        side: counted,
    } = page;
    let id = board.id();
    let pick = picked.as_ref().map(|p| p.id);
    let title = title_parts(
        lead,
        &[short, BoardSection::Agenda.label(), board.name.as_str()],
    );
    let note = moved
        .as_ref()
        .map(|m| moved_note(&m.title, &moved_to(m)))
        .unwrap_or_default();
    let schedule = board_schedule_url(id);
    let state = picked.as_ref().map(Picked::state).unwrap_or_default();
    let date = fmt_date(day);
    let heading = day.format("%A %-d %B %Y").to_string();
    let style = colors.style();
    let labels: Vec<String> = (0..24).map(hour_label).collect();
    let (before, after) = neighbours(day);
    let step = move |to: NaiveDate, what: &str| DayLink {
        href: with_side(day_url(id, to, pick), folded),
        label: format!("{what} day, {}", to.format("%A %-d %B")),
    };
    let fold = Fold {
        fold: with_side(day_url(id, day, pick), true),
        unfold: day_url(id, day, pick),
    };
    let ctx = Cards::new(
        id,
        day,
        folded,
        CardCtx {
            picked: pick,
            states,
        },
    );
    // one for the side's view, one for the hours'
    let side_cards = ctx.clone();
    Ok(view! {
        board_screen(board: board, section: BoardSection::Agenda, title: &title, post: &schedule, style: &style, said: &note, folded: folded,
            side: Child::new(view! { side(split: split, counted: *counted, ctx: &side_cards, to: &fold) }),
            sticky_head(
                if let Some(p) = picked {
                    pick_bar(verb: p.words().verb, title: &p.title, state: &state, prompt: "Choose an hour.", cancel: links(id, day).cancel(p.id),
                        if p.scheduled() {
                            post_button(action: schedule.as_str(), fields: pick_fields(p.id, "", Some(("date", &date))), small: true, "Unschedule")
                        }
                    )
                }
                day_nav(
                    id: DAY_TITLE,
                    title: &heading,
                    iso: &date,
                    action: board_url(id),
                    pick: pick,
                    folded: folded,
                    prev: step(before, "Previous"),
                    next: step(after, "Next"),
                    today: today_url(id, now.date(), pick, folded),
                    is_today: day == now.date(),
                )
            )
            if !split.is_empty() && !folded {
                jump_link(target: format!("#{NOT_SCHEDULED}"), "Skip to unscheduled tasks")
            }
            hour_grid(label_id: DAY_TITLE,
                for (h, cards) in split.hours.iter().enumerate() {
                    hour_slot(label: &labels[h], target: hour_target(day, h), now: now_line(now, day, h),
                        if let Some(p) = picked {
                            pick_here(action: schedule.as_str(), fields: pick_fields(p.id, &hour_target(day, h), Some(("date", &date))), verb: p.words().action, at: &labels[h], slot: true)
                        }
                        for card in cards.iter() {
                            task_card(card: ctx.view(card), draggable: true)
                        }
                    )
                }
            )
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::fixtures::dt as at;
    use iter_core::models::parse_start_time;

    #[test]
    fn a_bad_or_missing_date_is_today() {
        let today = at("2026-09-29 12:00").date();
        assert_eq!(day_from(None, today), today);
        assert_eq!(day_from(Some("nonsense"), today), today);
        assert_eq!(
            day_from(Some("2026-01-05"), today),
            at("2026-01-05 00:00").date()
        );
    }

    #[test]
    fn the_now_line_is_only_in_the_current_hour_of_today() {
        let now = at("2026-09-29 09:30");
        let today = now.date();
        let line = now_line(now, today, 9).expect("in the hour");
        assert!((line.at - 0.5).abs() < 0.001);
        assert_eq!(line.text, "Now, 09:30");
        assert!(now_line(now, today, 10).is_none());
        assert!(now_line(now, at("2026-09-30 00:00").date(), 9).is_none());
    }

    #[test]
    fn the_today_link_lands_on_the_hour_or_keeps_the_pick() {
        let day = at("2026-09-29 00:00").date();
        assert_eq!(
            today_url(2, day, None, false),
            "/board/2?date=2026-09-29#now"
        );
        assert_eq!(
            today_url(2, day, Some(7), false),
            "/board/2?date=2026-09-29&pick=7#pick"
        );
        assert_eq!(
            today_url(2, day, None, true),
            "/board/2?date=2026-09-29&side=off#now"
        );
    }

    #[test]
    fn a_move_says_the_slot_or_the_lists() {
        let mut task = Picked {
            id: 1,
            title: "p/t".into(),
            start: None,
            placed: false,
            priority: Default::default(),
        };
        assert_eq!(moved_to(&task), "Unscheduled");
        task.start = parse_start_time("2026-09-30 09:00");
        assert_eq!(
            moved_note(&task.title, &moved_to(&task)),
            "Moved p/t to Wed 30 Sep, 09:00"
        );
    }
}
