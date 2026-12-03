//! Lookups and screen shared by the agenda and the matrix.

use crate::{
    load::{board_of, states_of},
    pages::board::{
        board_cards::{BOARD_EMPTY, Colors},
        pick::{Picked, picked_in},
    },
    parts::all::*,
    prelude::*,
};
use iter_core::{
    db::Db,
    models::{Board, Card, TaskState},
};
use std::collections::HashMap;

/// The query of both board pages, the agenda and the matrix: the picked or moved card and the
/// folded side; `date` is the agenda's day (the matrix has none and ignores it).
#[query_params(error = bad_request)]
pub struct BoardQuery {
    pub date: Option<String>,
    pub pick: Option<String>,
    pub moved: Option<String>,
    pub side: Option<String>,
}

impl BoardQuery {
    pub fn is_folded(&self) -> bool {
        is_folded(self.side.as_deref())
    }
}

pub struct BoardPage<D, S> {
    pub board: Board,
    pub colors: Colors,
    pub picked: Option<Picked>,
    pub moved: Option<Picked>,
    /// What each card's task is doing now.
    pub states: HashMap<i64, TaskState>,
    pub data: D,
    /// What the folded side shows, counted without reading its cards; none when every card was
    /// read (`data` then holds the side's cards).
    pub side: Option<S>,
}

/// The cards of board `id` that `full` reads (its unfinished ones, and on the agenda the day's
/// done ones), by label (`by_label`) and split by `split`, which sorts each part by its own key,
/// ties kept by label; a `pick`/`moved` task not on the board, or done, is ignored. With the
/// side `folded` and nothing picked or moved (which may be a card of the side), only the main
/// part's cards are read, the side counted: `lean`.
pub fn load_board<D, S>(
    id: i64,
    pick: Option<&str>,
    moved: Option<&str>,
    folded: bool,
    full: impl FnOnce(&Db) -> iter_core::error::Result<Vec<Card>>,
    lean: impl FnOnce(&Db) -> iter_core::error::Result<(Vec<Card>, S)>,
    split: impl FnOnce(Vec<Card>) -> D,
) -> topcoat::Result<BoardPage<D, S>> {
    let db = fresh_db()?;
    let board = board_of(&db, id)?;
    let colors = Colors::load(&db)?;
    let (cards, side) = match folded && pick.is_none() && moved.is_none() {
        true => {
            let (cards, side) = lean(&db)?;
            (cards, Some(side))
        }
        false => (full(&db)?, None),
    };
    let cards = by_label(cards);
    let states = states_of(&db, cards.iter().map(|c| &c.task))?;
    Ok(BoardPage {
        states,
        picked: picked_in(&cards, pick),
        moved: picked_in(&cards, moved),
        board,
        colors,
        data: split(cards),
        side,
    })
}

/// `cards` sorted by label: the order a board page's splits keep among cards their own key ties.
pub fn by_label(mut cards: Vec<Card>) -> Vec<Card> {
    cards.sort_by(|a, b| a.label.cmp(&b.label));
    cards
}

#[component]
pub async fn board_screen(
    board: &Board,
    section: BoardSection,
    title: &[&str],
    post: &str,
    style: &str,
    /// A done move ("Moved X to Y", `pick::moved_note`), handed to the toasts: no banner.
    said: &str,
    folded: bool,
    #[default] empty: bool,
    side: Child<'_>,
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        site_frame(
            title: title,
            said: said,
            current: BOARDS,
            board_header(board: board, section: section)
            if empty {
                empty_state(svg: KANBAN, (BOARD_EMPTY))
            } else {
                // `board.js` sends a drop to `data-post`; a done or failed move is a toast (`toast.rs`)
                <div class="board-root" data-post=(post) if !style.is_empty() { style=(style) }>
                    info_columns(class: if folded { "side-folded" } else { "" },
                        <div>(child)</div>
                        (side)
                    )
                </div>
                <script src=(asset::BOARD_JS) defer=""></script>
            }
        )
    })
}
