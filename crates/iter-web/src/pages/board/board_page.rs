//! Lookups and screen shared by the agenda and the matrix.

use crate::{
    load::{board_of, states_of, unfinished},
    pages::board::{
        board_cards::{BOARD_EMPTY, Colors},
        pick::{Picked, picked_in},
    },
    parts::all::*,
    prelude::*,
};
use iter_core::models::{Board, Card, TaskState};
use std::collections::HashMap;

pub struct BoardPage<D> {
    pub board: Board,
    pub colors: Colors,
    pub picked: Option<Picked>,
    pub moved: Option<Picked>,
    /// What each card's task is doing now.
    pub states: HashMap<i64, TaskState>,
    pub data: D,
}

/// Unfinished cards of board `id` split by `split`; a `pick`/`moved` task not on the board is ignored.
pub fn load_board<D>(
    id: i64,
    pick: Option<&str>,
    moved: Option<&str>,
    split: impl FnOnce(Vec<Card>) -> D,
) -> topcoat::Result<BoardPage<D>> {
    let db = fresh_db()?;
    let board = board_of(&db, id)?;
    let colors = Colors::load(&db)?;
    let cards = unfinished(&db, id)?;
    let states = states_of(&db, cards.iter().map(|c| &c.task))?;
    Ok(BoardPage {
        states,
        picked: picked_in(&cards, pick),
        moved: picked_in(&cards, moved),
        board,
        colors,
        data: split(cards),
    })
}

#[component]
pub async fn board_screen(
    board: &Board,
    section: BoardSection,
    title: &[&str],
    post: &str,
    style: &str,
    note: &str,
    folded: bool,
    #[default] empty: bool,
    side: Child<'_>,
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        frame(
            title: title,
            current: BOARDS,
            board_header(board: board, section: section)
            if empty {
                empty_state(svg: KANBAN, (BOARD_EMPTY))
            } else {
                // `board.js` sends a drop to `data-post` and rewrites the notes region after load
                // (a live region reads only changes); the page has the region and the script, or neither.
                <div class="board-root" data-post=(post) if !style.is_empty() { style=(style) }>
                    <div class="board-notes" role="status">
                        if !note.is_empty() {
                            <p class="notice">(note)</p>
                        }
                    </div>
                    info_columns(class: if folded { "side-folded" } else { "" },
                        <div>(child)</div>
                        (side)
                    )
                </div>
                <script src="/board.js" defer=""></script>
            }
        )
    })
}
