//! One Eisenhower quadrant: a section headed by its number, its important/urgent
//! label and its count, holding a drop zone. Text carries the meaning, so color is
//! never the only cue.

use super::{all::*, kit::*};

/// The element id of the quadrant a task is dropped on by `target`.
fn dom_id(target: &str) -> String {
    format!("q-{target}")
}

/// `target` is what `board.js` posts for a drop; `number` is 1-4; `label` what
/// puts a task here ("Important, urgent", ...); children are the cards.
#[component]
pub async fn quadrant(
    target: &str,
    number: usize,
    label: &str,
    edge: Edge,
    count: usize,
    child: Child<'_>,
) -> Result<impl View> {
    let id = dom_id(target);
    Ok(view! {
        <section class=(format!("quad {}", edge.modifier())) aria-labelledby=(id.as_str())>
            <h2 id=(id.as_str()) class="quad-head label">
                <span class="quad-num mono">(number)</span>
                <span class="quad-name">(label)</span>
                count_badge(n: count, noun: "tasks")
            </h2>
            drop_zone(target: target, class: "drop-list",
                if count == 0 {
                    empty_line("No tasks in this quadrant.")
                }
                (child)
            )
        </section>
    })
}
