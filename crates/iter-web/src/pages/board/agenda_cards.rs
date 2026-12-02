//! The agenda's side of the pick mode (`pick.rs` is shared): its words, the day-keeping links, its cards and the side lists of tasks that are not on the day.

use crate::{
    pages::board::{
        board_cards::{BOARD_EMPTY, CardCtx},
        pick::{PickLinks, PickWords, Picked},
    },
    prelude::*,
};
use chrono::NaiveDate;
use iter_core::{db::Table, front::day::Day, models::Card};
use std::sync::Arc;

pub const NOT_SCHEDULED: &str = "not-scheduled";

const LABEL: &str = "Unscheduled";

const SCHEDULING: PickWords = PickWords {
    verb: "Scheduling",
    action: "Schedule",
};

impl Picked {
    pub fn scheduled(&self) -> bool {
        self.start.is_some()
    }

    pub fn words(&self) -> PickWords {
        PickWords::of(self.scheduled(), SCHEDULING)
    }

    pub fn state(&self) -> String {
        self.start
            .map(|s| s.format("%a %-d %b, %H:%M").to_string())
            .unwrap_or_default()
    }
}

pub fn links(id: i64, day: NaiveDate) -> PickLinks {
    PickLinks::new(board_day_url(id, day))
}

pub fn day_url(id: i64, day: NaiveDate, picked: Option<i64>) -> String {
    match picked {
        Some(task) => links(id, day).pick(task),
        None => board_day_url(id, day),
    }
}

#[derive(Clone)]
pub struct Cards<'s> {
    pub folded: bool,
    pub ctx: CardCtx<'s>,
    /// A card's pick link around its id, built once per page (task 171) and shared by the page's
    /// views: what `with_side(links(board, day).pick(id), folded)` writes.
    pick: Arc<(String, String)>,
}

impl<'s> Cards<'s> {
    pub fn new(board: i64, day: NaiveDate, folded: bool, ctx: CardCtx<'s>) -> Self {
        let kept = if folded { "&side=off" } else { "" };
        Cards {
            folded,
            ctx,
            pick: Arc::new((
                format!("{}&pick=", board_day_url(board, day)),
                format!("{kept}#{PICK_ANCHOR}"),
            )),
        }
    }

    pub fn view<'a>(&self, card: &'a Card) -> CardView<'a> {
        let label = if card.task.start_time.is_some() {
            "Move"
        } else {
            "Schedule"
        };
        let (before, after) = &*self.pick;
        let href = format!("{before}{}{after}", card.task.id());
        self.ctx.view(card, label, href)
    }

    /// An overdue card: a card shows no time, but the day it was due says
    /// why it is on this list.
    pub fn overdue<'a>(&self, card: &'a Card) -> CardView<'a> {
        let mut view = self.view(card);
        if let Some(start) = card.task.start_time {
            view.time = start.format("%a %-d %b").to_string();
        }
        view
    }
}

pub struct Fold {
    pub fold: String,
    pub unfold: String,
}

/// The lists of tasks not on the day: overdue first, then waiting (drop zones that unschedule), or one hint when the board has no unfinished task.
/// Folded, the rail shows `counted` (unscheduled, overdue) when the lists' cards were not read.
#[component]
pub async fn side(
    split: &Day,
    counted: Option<(usize, usize)>,
    ctx: &Cards<'_>,
    to: &Fold,
) -> Result<impl View> {
    let (total, overdue) = counted.unwrap_or((split.unscheduled(), split.overdue.len()));
    Ok(view! {
        if ctx.folded {
            side_rail(href: to.unfold.as_str(), label: LABEL, total: total, overdue: overdue)
        } else {
            side_lists(id: NOT_SCHEDULED, label: LABEL,
                side_fold(href: to.fold.as_str(), label: LABEL)
                if split.is_empty() {
                    empty_state(svg: KANBAN, (BOARD_EMPTY))
                } else {
                    if !split.overdue.is_empty() {
                        folded_list(id: "overdue-title", title: "Overdue", count: split.overdue.len(), open: true,
                            for card in split.overdue.iter() {
                                task_card(card: ctx.overdue(card), draggable: true)
                            }
                        )
                    }
                    unplaced_list(id: "important-title", title: "Important, not scheduled", empty: "No important tasks waiting.", count: split.important.len(), collapsible: true,
                        for card in split.important.iter() {
                            task_card(card: ctx.view(card), draggable: true)
                        }
                    )
                    unplaced_list(id: "other-title", title: "Urgent, not scheduled", empty: "No urgent tasks waiting.", count: split.other.len(), collapsible: true,
                        for card in split.other.iter() {
                            task_card(card: ctx.view(card), draggable: true)
                        }
                    )
                    unplaced_list(id: "backlog-title", title: "Backlog", empty: "Nothing in the backlog.", count: split.backlog.len(), collapsible: true,
                        for card in split.backlog.iter() {
                            task_card(card: ctx.view(card), draggable: true)
                        }
                    )
                }
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url::with_side;
    use iter_core::models::{Priority, parse_start_time};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 29).unwrap()
    }

    fn picked(start: Option<&str>) -> Picked {
        Picked {
            id: 1,
            title: "p/t".into(),
            start: start.and_then(parse_start_time),
            placed: false,
            priority: Priority::default(),
        }
    }

    #[test]
    fn a_scheduled_task_is_moved_and_any_other_scheduled() {
        let plain = picked(None);
        assert_eq!(
            (plain.words().verb, plain.words().action, plain.state()),
            ("Scheduling", "Schedule", String::new())
        );
        let set = picked(Some("2026-09-30 09:00"));
        assert_eq!(
            (set.words().verb, set.words().action, set.state()),
            ("Moving", "Move", "Wed 30 Sep, 09:00".to_string())
        );
    }

    #[test]
    fn the_day_links_keep_the_pick_and_land_on_the_banner() {
        assert_eq!(
            links(2, day()).pick(7),
            "/board/2?date=2026-09-29&pick=7#pick"
        );
        assert_eq!(day_url(2, day(), Some(7)), links(2, day()).pick(7));
        assert_eq!(day_url(2, day(), None), "/board/2?date=2026-09-29");
    }

    #[test]
    fn a_folded_column_is_kept_before_the_fragment() {
        let url = || day_url(2, day(), Some(7));
        assert_eq!(with_side(url(), false), url());
        assert_eq!(
            with_side(url(), true),
            "/board/2?date=2026-09-29&pick=7&side=off#pick"
        );
        assert_eq!(with_side("/board/2".into(), true), "/board/2?side=off");
    }

    /// The links of the cards of `page`, in page order: each card's own and its action's (and,
    /// in pick mode, the fold link, which also keeps the pick); not the day links, one of which
    /// is today's.
    fn card_links(page: &str) -> Vec<&str> {
        page.split("href=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .filter(|href| href.starts_with("/task/") || href.contains("date=2026-09-29&amp;pick="))
            .collect()
    }

    /// Task 171 R12 (characterisation): building the page's URL prefix once keeps every card's
    /// links as they are, unfolded and folded, in pick mode too. Runs in a scratch config.
    #[test]
    fn the_agenda_cards_keep_their_links() {
        use crate::toast_tests::{get, isolated_in};
        use iter_core::{
            config::config,
            db::Db,
            fixtures,
            models::{Project, Task},
        };
        let name = "the_agenda_cards_keep_their_links";
        if isolated_in(module_path!(), name, None) {
            return;
        }
        let db = Db::open(config().db_path().expect("a scratch path")).expect("opens");
        let board = db.insert(&fixtures::board("Week")).expect("board");
        let project = db
            .insert(&Project {
                board_id: Some(board),
                ..fixtures::project("app")
            })
            .expect("project");
        for (name, start) in [
            ("waiting", None),
            ("due", Some("2026-09-20 09:00")),
            ("at nine", Some("2026-09-29 09:00")),
        ] {
            db.insert(&Task {
                start_time: start.map(fixtures::dt),
                ..fixtures::task(project, name)
            })
            .expect("task");
        }
        let page = |query: &str| {
            let page = get(&format!("/board/{board}?date=2026-09-29{query}"));
            assert_eq!(page.status.as_u16(), 200, "{}", page.body);
            page.body
        };
        let day = "/board/1?date=2026-09-29&amp;";
        let open: Vec<String> = [3, 2, 1]
            .iter()
            .flat_map(|id| [format!("/task/{id}"), format!("{day}pick={id}#pick")])
            .collect();
        assert_eq!(card_links(&page("")), open);
        // folded: the hour's card only, its action keeping the fold
        assert_eq!(
            card_links(&page("&side=off")),
            [
                "/task/3".to_string(),
                format!("{day}pick=3&amp;side=off#pick")
            ]
        );
        let mut picking = open.clone();
        picking.insert(2, format!("{day}pick=1&amp;side=off#pick"));
        assert_eq!(card_links(&page("&pick=1")), picking);
    }

    #[test]
    fn leaving_the_mode_and_a_move_land_on_the_card() {
        assert_eq!(links(2, day()).cancel(7), "/board/2?date=2026-09-29#card-7");
        assert_eq!(
            links(2, day()).moved(7),
            "/board/2?date=2026-09-29&moved=7#card-7"
        );
    }
}
