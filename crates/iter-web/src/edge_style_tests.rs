//! The colored edges follow the rounded border (task 432): the quadrant's top edge and the task
//! card's left edge are a `::before` that covers the whole box (out to its border) with the box's
//! own radius and is clipped to the edge, so the edge's outer curve is the border's curve. A
//! strip only `--edge-w` thick with the box's radius has its radius scaled down to flat ellipses
//! that stick out of the border at the corners. Read from the stylesheets as `focus_border_tests`
//! reads the controls.

use super::focus_border_tests::{rules, source, value};

/// The declarations of every rule (those inside `@media` included) whose selector is exactly
/// `selector`, in stylesheet order.
fn all_rules(path: &str, selector: &str) -> Vec<String> {
    rules(&source(path))
        .into_iter()
        .filter(|(s, _)| s == selector)
        .map(|(_, d)| d)
        .collect()
}

/// The first (top-level) rule whose selector is exactly `selector`.
fn first_rule(path: &str, selector: &str) -> String {
    all_rules(path, selector)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{path}: no rule `{selector}`"))
}

/// A value with its runs of whitespace collapsed to one space.
fn squash(v: &str) -> String {
    v.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the pseudo-element reaches `offset` out on all four sides: `inset:<offset>` or each of
/// top, right, bottom and left set to it.
fn reaches(declarations: &str, offset: &str) -> bool {
    value(declarations, "inset") == Some(offset)
        || ["top", "right", "bottom", "left"]
            .iter()
            .all(|side| value(declarations, side) == Some(offset))
}

/// The edge covers the whole box out to its border, takes the box's own radius on all four
/// corners (`inherit` or the box's single radius value), is clipped to the edge by `clip`, has no
/// strip size of its own, and takes no pointer events.
fn assert_edge_follows_border(path: &str, owner: &str, edge: &str, clip: &str) {
    let box_radius = value(&first_rule(path, owner), "border-radius")
        .unwrap_or_else(|| panic!("{path}: `{owner}` has no border-radius"))
        .to_string();
    let d = first_rule(path, edge);
    assert!(
        reaches(&d, "-1px"),
        "{path}: `{edge}` does not cover the whole box out to its 1px border \
         (inset:-1px): {d}"
    );
    let radius = value(&d, "border-radius")
        .unwrap_or_else(|| panic!("{path}: `{edge}` has no border-radius: {d}"));
    assert!(
        radius == "inherit" || radius == box_radius,
        "{path}: `{edge}` radius `{radius}` is not the box's own (`inherit` or `{box_radius}` \
         on all four corners)"
    );
    assert_eq!(
        value(&d, "clip-path").map(squash).as_deref(),
        Some(clip),
        "{path}: `{edge}` is not clipped to the edge: {d}"
    );
    for size in ["height", "width"] {
        assert_eq!(
            value(&d, size),
            None,
            "{path}: `{edge}` is still a strip with its own {size}: {d}"
        );
    }
    assert_eq!(
        value(&d, "pointer-events"),
        Some("none"),
        "{path}: `{edge}` covers the box and takes pointer events: {d}"
    );
}

/// R1, R3: the quadrant's top edge covers the quadrant, takes its radius and is clipped to the
/// top `--edge-w`; it keeps the horizontal two-color gradient, and forced colors still hides it
/// for a 4px top border. Fails today: `.quad::before` is a strip (`height:var(--edge-w)`) with
/// radius `var(--r-lg) var(--r-lg) 0 0` and no clip-path.
#[test]
fn the_quadrant_edge_follows_its_border() {
    let path = "ui/quadrant.css";
    assert_edge_follows_border(
        path,
        ".quad",
        ".quad::before",
        "inset(0 0 calc(100% - var(--edge-w)) 0)",
    );
    let d = first_rule(path, ".quad::before");
    assert_eq!(
        value(&d, "background").map(squash).as_deref(),
        Some("linear-gradient(90deg,var(--q1) 50%,var(--q2) 50%)"),
        "the quadrant's two-color edge changed: {d}"
    );
    assert_eq!(value(&d, "content"), Some("\"\""), "{d}");
    assert_eq!(value(&d, "position"), Some("absolute"), "{d}");

    // forced colors: no pseudo-element, a 4px top border instead
    assert!(
        all_rules(path, ".quad::before")
            .iter()
            .any(|d| value(d, "display") == Some("none")),
        "{path}: forced colors no longer hides `.quad::before`"
    );
    assert!(
        all_rules(path, ".quad")
            .iter()
            .any(|d| value(d, "border-top-width") == Some("4px")),
        "{path}: forced colors no longer draws a 4px top border"
    );
}

/// R2, R3: the card's left edge covers the card, takes its radius and is clipped to the left
/// `--edge-w`, keeping the vertical gradient; the card being moved (2px dashed border) has its
/// edge reach out to -2px. Fails today: `.tcard::before` is a strip (`width:var(--edge-w)`) with
/// radius `var(--r-md) 0 0 var(--r-md)` and no clip-path, and the moved card sets only
/// top/left/bottom.
#[test]
fn the_card_edge_follows_its_border() {
    let path = "ui/task_card.css";
    assert_edge_follows_border(
        path,
        ".tcard",
        ".tcard::before",
        "inset(0 calc(100% - var(--edge-w)) 0 0)",
    );
    let d = first_rule(path, ".tcard::before");
    assert_eq!(
        value(&d, "background").map(squash).as_deref(),
        Some("linear-gradient(var(--q1) 50%,var(--q2) 50%)"),
        "the card's two-color edge changed: {d}"
    );

    let moved = first_rule(path, ".tcard[aria-current]::before");
    assert!(
        reaches(&moved, "-2px"),
        "{path}: the moved card's edge does not reach its 2px dashed border: {moved}"
    );
    let current = first_rule(path, ".tcard[aria-current]");
    assert!(
        value(&current, "border").is_some_and(|b| b.contains("2px") && b.contains("dashed")),
        "{path}: the moved card lost its 2px dashed border: {current}"
    );

    // the reader of offsets finds what it should
    assert!(reaches("inset:-1px", "-1px"));
    assert!(reaches("top:-2px;right:-2px;bottom:-2px;left:-2px", "-2px"));
    assert!(!reaches("left:-2px;top:-2px;bottom:-2px", "-2px"));
}
