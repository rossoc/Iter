//! A board's Eisenhower matrix (`/board/{id}/matrix`): four quadrants and the list of unplaced tasks.

use crate::{
    pages::board::{
        board_cards::CardCtx,
        board_page::{BoardPage, board_screen, load_board},
        drop::{Drop, back_or, drop_on},
        pick::{PickLinks, PickWords, Picked, moved_note, pick_fields},
    },
    parts::all::*,
    prelude::*,
};
use iter_core::{
    db::Table,
    front::matrix::{self, Matrix, QUADRANTS, quadrant_index, split},
    models::{Priority, Task},
};
use topcoat::router::content::Json;

const NOT_PLACED: &str = "not-placed";

const FORM_POST: (&str, &str) = ("form", "1");

#[query_params(error = bad_request)]
struct MatrixQuery {
    pick: Option<String>,
    moved: Option<String>,
    side: Option<String>,
}

/// A pick form also sends the `form` marker: the answer is then a redirect to the moved card.
#[route(POST "/board/{id}/matrix")]
pub(super) async fn place_task(cx: &Cx, Form(drop): Form<Drop>) -> Result<Json<bool>> {
    let id = path_id(cx)?;
    let done = drop_on(id, &drop, place)?;
    // the URL is built from the ids, never from the request's text
    let back = drop
        .form
        .is_some()
        .then(|| PickLinks::new(board_matrix_url(id)).moved(drop.task_id));
    back_or(done, back)
}

#[page("/board/{id}/matrix")]
pub(super) async fn matrix_page(cx: &Cx) -> Result<impl View> {
    let id = path_id(cx)?;
    let query = query_params::<MatrixQuery>(cx)?;
    let folded = query.side.as_deref() == Some("off");
    // folded, the backlog is a count: only the placed cards are read
    let page = load_board(
        id,
        query.pick.as_deref(),
        query.moved.as_deref(),
        folded,
        |db| db.cards_unfinished(id),
        |db| Ok((db.cards_placed(id)?, db.count_unplaced(id)?)),
        split,
    )?;
    let lead = page
        .picked
        .as_ref()
        .map(|p| pick_words(p).title(&p.title))
        .unwrap_or_default();
    Ok(view! {
        screen(page: &page, lead: &lead, folded: folded)
    })
}

fn quadrant_of(task: &Picked) -> Option<usize> {
    task.placed.then(|| quadrant_index(task.priority))
}

/// The matrix's side list: the tasks not yet placed in a quadrant (design/04 P10).
const UNPLACED: &str = "Unplaced";

fn place_name(task: &Picked) -> &'static str {
    quadrant_of(task).map_or(UNPLACED, |q| QUADRANTS[q].label)
}

fn pick_words(task: &Picked) -> PickWords {
    PickWords::of(
        quadrant_of(task).is_some(),
        PickWords {
            verb: "Placing",
            action: "Place",
        },
    )
}

#[component]
async fn screen(page: &BoardPage<Matrix, usize>, lead: &str, folded: bool) -> Result<impl View> {
    let BoardPage {
        board,
        colors,
        picked,
        moved,
        states,
        data: matrix,
        side,
    } = page;
    // the unplaced list's size: counted when folded, else the cards read
    let waiting = side.unwrap_or(matrix.waiting.len());
    let empty = matrix.is_empty() && waiting == 0;
    let id = board.id();
    let ctx = CardCtx {
        picked: picked.as_ref().map(|p| p.id),
        states,
    };
    let base = board_matrix_url(id);
    let kept = with_side(base.clone(), folded);
    let links = PickLinks::new(&kept);
    let here = match picked {
        Some(p) => PickLinks::new(&base).pick(p.id),
        None => base.clone(),
    };
    let fold = with_side(here.clone(), true);
    let style = colors.style();
    let now = picked.as_ref().and_then(quadrant_of);
    let state = now.map(|q| QUADRANTS[q].label).unwrap_or_default();
    let words = picked.as_ref().map(pick_words);
    let (verb, action) = words.map_or(("", ""), |w| (w.verb, w.action));
    let title = title_parts(lead, &[BoardSection::Matrix.label(), board.name.as_str()]);
    let note = moved
        .as_ref()
        .map(|m| moved_note(&m.title, place_name(m)))
        .unwrap_or_default();
    // the side's view owns its own (`ctx` is copied)
    let side_links = links.clone();
    Ok(view! {
        board_screen(board: board, section: BoardSection::Matrix, title: &title, post: &base, style: &style, said: &note, folded: folded, empty: empty,
            side: Child::new(view! {
                if folded {
                    side_rail(href: here.as_str(), label: UNPLACED, total: waiting, overdue: 0, target: "left")
                } else {
                    side_lists(id: NOT_PLACED, label: UNPLACED,
                        side_fold(href: fold.as_str(), label: UNPLACED)
                        unplaced_list(id: "waiting-title", title: UNPLACED, empty: "No unplaced tasks.", count: matrix.waiting.len(), target: "left", alone: true,
                            for card in matrix.waiting.iter() {
                                task_card(card: ctx.view(card, "Place", side_links.pick(card.task.id())), draggable: true)
                            }
                        )
                    )
                }
            }),
            if let Some(p) = picked {
                sticky_head(
                    pick_bar(verb: verb, title: &p.title, state: state, prompt: "Choose a quadrant.", cancel: links.cancel(p.id),
                        if now.is_some() {
                            post_button(action: base.as_str(), fields: pick_fields(p.id, "left", Some(FORM_POST)), small: true, "Unplace")
                        }
                    )
                )
            }
            if !folded {
                jump_link(target: format!("#{NOT_PLACED}"), "Skip to unplaced tasks")
            }
            // 1 2 / 3 4; the quadrants stack (still 1 to 4) when narrow
            <div class="quad-grid">
                for (n, (q, cards)) in QUADRANTS.iter().zip(matrix.placed.iter()).enumerate() {
                    quadrant(target: q.target, number: n + 1, label: q.label, edge: Edge::of(q.flags), count: cards.len(),
                        if let Some(p) = picked {
                            if now != Some(n) {
                                pick_here(action: base.as_str(), fields: pick_fields(p.id, q.target, Some(FORM_POST)), verb: action, at: q.label)
                            }
                        }
                        for card in cards.iter() {
                            task_card(card: ctx.view(card, "Move", links.pick(card.task.id())), draggable: true)
                        }
                    )
                }
            </div>
        )
    })
}

/// What the board's script posts: a quadrant's target word, or `left` for the unplaced list.
fn place(task: &mut Task, target: &str) -> std::result::Result<Option<Priority>, String> {
    let chosen = match target {
        "left" => None,
        _ => Some(
            QUADRANTS
                .iter()
                .find(|q| q.target == target)
                .ok_or_else(|| format!("unknown quadrant '{target}'"))?,
        ),
    };
    Ok(matrix::place(task, chosen))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::models::TaskStatus;

    fn task(placed: bool, urgent: bool, important: bool) -> Picked {
        Picked {
            id: 1,
            title: "p/t".into(),
            start: None,
            placed,
            priority: Priority { urgent, important },
        }
    }

    #[test]
    fn a_placed_task_is_moved_and_any_other_placed() {
        let waiting = task(false, true, true);
        assert_eq!(
            (pick_words(&waiting).verb, pick_words(&waiting).action),
            ("Placing", "Place")
        );
        assert_eq!(place_name(&waiting), "Unplaced");
        let placed = task(true, true, false);
        assert_eq!(pick_words(&placed), PickWords::MOVING);
        assert_eq!(quadrant_of(&placed), Some(2));
        assert_eq!(place_name(&placed), "Not important, urgent");
    }

    #[test]
    fn a_move_says_where_the_task_is() {
        let plan = task(true, false, true);
        assert_eq!(
            moved_note(&plan.title, place_name(&plan)),
            "Moved p/t to Important, not urgent"
        );
        let left = task(false, false, true);
        assert_eq!(
            moved_note(&left.title, place_name(&left)),
            "Moved p/t to Unplaced"
        );
    }

    #[test]
    fn the_pick_mode_names_the_document() {
        assert_eq!(PickWords::MOVING.title("p/t"), "Moving p/t");
    }

    #[test]
    fn quadrants_set_the_flags_and_the_side_list_only_unplaces() {
        let mut t = Task::template(1, String::new(), TaskStatus::Queue);
        assert_eq!(
            place(&mut t, "both"),
            Ok(Some(Priority {
                urgent: true,
                important: true
            }))
        );
        assert!(t.matrix_placed);
        assert_eq!(
            place(&mut t, "urgent"),
            Ok(Some(Priority {
                urgent: true,
                important: false
            }))
        );
        assert_eq!(place(&mut t, "left"), Ok(None));
        assert!(!t.matrix_placed);
        assert_eq!(
            place(&mut t, "neither"),
            Ok(Some(Priority {
                urgent: false,
                important: false
            }))
        );
        assert!(t.matrix_placed);
        assert!(place(&mut t, "nowhere").is_err());
    }
}
