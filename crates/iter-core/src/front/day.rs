//! Pure split of a board's cards for one day: waiting, per hour, overdue. Tasks of a later day are left out.

use crate::models::{Card, START_TIME_FMT, TaskStatus};
use chrono::{NaiveDate, NaiveDateTime, Timelike};

#[derive(Default)]
pub struct Day {
    pub important: Vec<Card>,
    pub other: Vec<Card>,
    pub backlog: Vec<Card>,
    pub hours: [Vec<Card>; 24],
    /// Scheduled before today and still open, oldest first: on no hour of this page.
    pub overdue: Vec<Card>,
    /// Starts on a later day: not shown, but counted so the page is not empty.
    pub later: usize,
}

impl Day {
    pub fn unscheduled(&self) -> usize {
        self.important.len() + self.other.len() + self.backlog.len() + self.overdue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.important.is_empty()
            && self.other.is_empty()
            && self.backlog.is_empty()
            && self.overdue.is_empty()
            && self.later == 0
            && self.hours.iter().all(Vec::is_empty)
    }
}

/// Where [`split`] puts a card and its place there, as one key: [`order`] compares two cards by
/// it, so cards sorted once by it fall into every list already in order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Place<'a> {
    /// Unscheduled: urgent first, then in progress (`rank`), then by label.
    Listed((bool, bool), &'a str),
    /// On the day: by start, then urgent first, then by label.
    Hour(NaiveDateTime, bool, &'a str),
    /// Before today: urgent first, then in progress, then the oldest, then by label.
    Overdue((bool, bool), NaiveDateTime, &'a str),
    /// A later day: not listed.
    Later,
}

fn place(card: &Card, day: NaiveDate, today: NaiveDate) -> Place<'_> {
    let label = card.label.as_str();
    match card.task.start_time {
        None => Place::Listed(rank(card), label),
        Some(start) if start.date() == day => Place::Hour(start, !card.priority.urgent, label),
        Some(start) if start.date() < today => Place::Overdue(rank(card), start, label),
        Some(_) => Place::Later,
    }
}

/// The one order of an agenda's cards for `day` seen on `today` (task 171): sorted by it, the
/// cards reach [`split`] with every list in its order, and no list is sorted again.
pub fn order(day: NaiveDate, today: NaiveDate) -> impl Fn(&Card, &Card) -> std::cmp::Ordering {
    move |a, b| place(a, day, today).cmp(&place(b, day, today))
}

/// `cards` stably sorted by `key`, unless they come in its order already ([`order`]'s do).
fn in_order<K: Ord>(cards: &mut [Card], key: impl Fn(&Card) -> K) {
    if !cards.is_sorted_by_key(&key) {
        cards.sort_by_key(key);
    }
}

/// Splits `cards` in one pass; waiting lists and `overdue` put urgent cards first, then those in
/// progress (`rank`); a later day is dropped. Cards sorted by [`order`] are split as they come;
/// any other order is sorted list by list, ties kept as given.
pub fn split(cards: Vec<Card>, day: NaiveDate, today: NaiveDate) -> Day {
    let mut out = Day::default();
    for card in cards {
        match card.task.start_time {
            None if card.priority.important => out.important.push(card),
            None if card.priority.urgent => out.other.push(card),
            None => out.backlog.push(card),
            Some(start) if start.date() == day => out.hours[start.hour() as usize].push(card),
            Some(start) if start.date() < today => out.overdue.push(card),
            Some(_) => out.later += 1,
        }
    }
    for hour in out.hours.iter_mut().filter(|h| h.len() > 1) {
        in_order(hour, |c| c.task.start_time);
    }
    in_order(&mut out.overdue, |c| (rank(c), c.task.start_time));
    in_order(&mut out.important, rank);
    in_order(&mut out.other, rank);
    in_order(&mut out.backlog, rank);
    out
}

fn rank(card: &Card) -> (bool, bool) {
    (!card.priority.urgent, card.task.status != TaskStatus::Wip)
}

pub fn neighbours(day: NaiveDate) -> (NaiveDate, NaiveDate) {
    (day.pred_opt().unwrap_or(day), day.succ_opt().unwrap_or(day))
}

pub fn hour_label(h: usize) -> String {
    format!("{h:02}:00")
}

pub fn hour_target(day: NaiveDate, h: usize) -> String {
    day.and_hms_opt(h as u32, 0, 0)
        .expect("hour is in range")
        .format(START_TIME_FMT)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Priority, Task, parse_start_time};

    fn card(label: &str, start: Option<&str>, important: bool) -> Card {
        let mut task = Task::template(1, String::new(), TaskStatus::Queue);
        task.start_time = start.and_then(parse_start_time);
        Card {
            label: label.into(),
            task,
            priority: Priority {
                urgent: false,
                important,
            },
        }
    }

    fn labels(cards: &[Card]) -> Vec<&str> {
        cards.iter().map(|c| c.label.as_str()).collect()
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 29).unwrap()
    }

    #[test]
    fn cards_go_to_their_list_or_their_hour() {
        let out = split(
            vec![
                card("a", None, true),
                card("b", None, false),
                card("c", Some("2026-09-29 09:30"), false),
                card("d", Some("2026-09-29 00:00"), true),
                card("e", Some("2026-09-29 23:59"), false),
                card("f", Some("2026-09-30 09:00"), false),
                card("g", Some("2026-09-28 09:00"), false),
            ],
            day(),
            day(),
        );
        assert_eq!(labels(&out.important), ["a"]);
        assert_eq!(labels(&out.backlog), ["b"]);
        assert!(out.other.is_empty());
        assert_eq!(labels(&out.hours[9]), ["c"]);
        assert_eq!(labels(&out.hours[0]), ["d"]);
        assert_eq!(labels(&out.hours[23]), ["e"]);
        // g is before today: overdue; f is later: left out
        let shown: usize = out.hours.iter().map(Vec::len).sum();
        assert_eq!(shown, 3);
        assert_eq!(labels(&out.overdue), ["g"]);
        assert_eq!(out.later, 1);
        assert!(!out.is_empty());
    }

    #[test]
    fn a_list_puts_urgent_first_then_in_progress() {
        let with = |label: &str, urgent: bool, wip: bool| {
            let mut c = card(label, None, true);
            c.priority.urgent = urgent;
            if wip {
                c.task.status = TaskStatus::Wip;
            }
            c
        };
        let out = split(
            vec![
                with("plain", false, false),
                with("wip", false, true),
                with("urgent-wip", true, true),
                with("urgent", true, false),
                with("also-plain", false, false),
            ],
            day(),
            day(),
        );
        assert_eq!(
            labels(&out.important),
            ["urgent-wip", "urgent", "wip", "plain", "also-plain"]
        );
    }

    #[test]
    fn overdue_puts_urgent_and_in_progress_first_then_the_oldest() {
        let with = |label: &str, start: &str, urgent: bool| {
            let mut c = card(label, Some(start), true);
            c.priority.urgent = urgent;
            c
        };
        let out = split(
            vec![
                with("old", "2026-09-20 09:00", false),
                with("urgent-new", "2026-09-28 09:00", true),
                with("urgent-old", "2026-09-21 09:00", true),
            ],
            day(),
            day(),
        );
        assert_eq!(labels(&out.overdue), ["urgent-old", "urgent-new", "old"]);
    }

    #[test]
    fn an_urgent_card_that_is_not_important_is_not_in_the_backlog() {
        let mut urgent = card("u", None, false);
        urgent.priority.urgent = true;
        let out = split(vec![urgent, card("n", None, false)], day(), day());
        assert_eq!(labels(&out.other), ["u"]);
        assert_eq!(labels(&out.backlog), ["n"]);
        assert_eq!(out.unscheduled(), 2);
    }

    #[test]
    fn a_board_without_cards_is_empty() {
        assert!(split(Vec::new(), day(), day()).is_empty());
        assert!(
            !split(
                vec![card("a", Some("2026-09-01 09:00"), false)],
                day(),
                day()
            )
            .is_empty()
        );
        assert!(
            !split(
                vec![card("a", Some("2026-12-01 09:00"), false)],
                day(),
                day()
            )
            .is_empty()
        );
    }

    #[test]
    fn past_is_against_today_not_the_day_shown() {
        let cards = || {
            vec![
                card("old", Some("2026-09-20 09:00"), false),
                card("yesterday", Some("2026-09-28 09:00"), false),
                card("today", Some("2026-09-29 09:00"), false),
                card("soon", Some("2026-10-02 09:00"), false),
            ]
        };
        // looking at a past day: today's card is still not overdue, nor shown
        let out = split(
            cards(),
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            day(),
        );
        assert_eq!(labels(&out.overdue), ["old", "yesterday"]);
        assert_eq!(out.later, 2);
        // the day shown wins: a future day shows its own hours
        let soon = NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
        let out = split(cards(), soon, day());
        assert_eq!(labels(&out.hours[9]), ["soon"]);
        assert_eq!(labels(&out.overdue), ["old", "yesterday"]);
        assert_eq!(out.later, 1);
    }

    #[test]
    fn the_neighbours_are_the_days_around() {
        let (before, after) = neighbours(day());
        assert_eq!(before, NaiveDate::from_ymd_opt(2026, 9, 28).unwrap());
        assert_eq!(after, NaiveDate::from_ymd_opt(2026, 9, 30).unwrap());
        assert_eq!(neighbours(NaiveDate::MAX).1, NaiveDate::MAX);
    }

    #[test]
    fn an_hour_is_ordered_by_start_and_keeps_list_order_for_ties() {
        let out = split(
            vec![
                card("late", Some("2026-09-29 09:45"), false),
                card("early", Some("2026-09-29 09:00"), false),
                card("tie-1", Some("2026-09-29 09:15"), false),
                card("tie-2", Some("2026-09-29 09:15"), false),
            ],
            day(),
            day(),
        );
        assert_eq!(labels(&out.hours[9]), ["early", "tie-1", "tie-2", "late"]);
    }

    #[test]
    fn an_hour_is_labelled_and_targeted() {
        assert_eq!(hour_label(9), "09:00");
        assert_eq!(hour_label(23), "23:00");
        assert_eq!(hour_target(day(), 7), "2026-09-29 07:00");
        assert!(parse_start_time(&hour_target(day(), 23)).is_some());
    }
}
