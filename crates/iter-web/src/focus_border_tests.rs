//! The active form's border (task 320): a focused control shows one thick (2px) accent line on
//! its own border and no ring outside it. Read from the stylesheets the controls are drawn with.

pub(super) use super::testutil::{rules, source};

/// The value of `property` in a rule's declarations, if it sets it.
pub(super) fn value<'a>(declarations: &'a str, property: &str) -> Option<&'a str> {
    declarations.split(';').find_map(|d| {
        let (name, value) = d.split_once(':')?;
        (name.trim() == property).then(|| value.trim())
    })
}

/// The declarations of the rule whose selector is exactly `selector`.
fn rule(path: &str, selector: &str) -> String {
    rules(&source(path))
        .into_iter()
        .find(|(s, _)| s == selector)
        .map(|(_, d)| d)
        .unwrap_or_else(|| panic!("{path}: no rule `{selector}`"))
}

/// An `outline-offset` in px as a number (`0` and `-2px` included).
fn px(offset: &str) -> f64 {
    offset
        .trim()
        .trim_end_matches("px")
        .parse()
        .unwrap_or_else(|_| panic!("an outline-offset not in px: {offset}"))
}

/// A focus line that is one 2px accent outline drawn over the border: a real outline (forced
/// colors keeps it), 2px, the accent, and pulled in by its own width so nothing lies outside.
fn assert_line_on_the_border(what: &str, declarations: &str) {
    let outline = value(declarations, "outline")
        .unwrap_or_else(|| panic!("{what}: no outline ({declarations})"));
    assert!(
        outline.contains("2px") && outline.contains("solid") && outline.contains("var(--accent)"),
        "{what}: the focus line is not a 2px solid accent outline: {outline}"
    );
    assert_eq!(
        value(declarations, "outline-offset"),
        Some("-2px"),
        "{what}: the focus line does not lie over the border (an outer ring): {declarations}"
    );
}

/// R1: a focused `.control` (input, textarea, select, combobox button, filter search) draws its
/// 2px accent line over its own border and turns the border accent. Fails today: the outline
/// sits 1px outside the border (`outline-offset:1px`), a second ring round the control.
#[test]
fn a_focused_control_draws_its_line_on_its_border() {
    let focus = rule("ui/control.css", ".control:focus");
    assert_line_on_the_border(".control:focus", &focus);
    assert_eq!(
        value(&focus, "border-color"),
        Some("var(--accent)"),
        ".control:focus: the border does not turn accent: {focus}"
    );
    assert_eq!(
        value(&focus, "box-shadow"),
        None,
        ".control:focus: a shadow ring besides the outline: {focus}"
    );
}

/// The folder-picker bar: a field row whose folder button is shown (task 455: a hidden one,
/// script off or no chooser, leaves the input a whole control, so no bar rule matches it).
const BAR: &str = ".field-row:has(.path-pick:not([hidden]))";

/// R2: the folder-picker bar (input and folder button as one bar) draws the same line over the
/// bar's border while either has focus, and the input inside draws none of its own. Fails
/// today: the bar's outline sits 1px outside it (`outline-offset:1px`).
#[test]
fn the_folder_picker_bar_draws_its_line_on_its_border() {
    let focus_within = format!("{BAR}:focus-within");
    let bar = rule("ui/field.css", &focus_within);
    assert_line_on_the_border(&focus_within, &bar);
    // the reset may be its own rule or share an `:is(.control,.path-pick)` list with R4's
    let inner: Vec<String> = rules(&source("ui/field.css"))
        .into_iter()
        .filter(|(list, _)| {
            selectors(list)
                .iter()
                .any(|s| is_bar_child_focus(s, ".control") && s.ends_with(":focus"))
        })
        .map(|(_, d)| d)
        .collect();
    assert!(
        !inner.is_empty(),
        "ui/field.css: no rule resets the input's own focus outline inside the bar"
    );
    for d in &inner {
        assert!(
            matches!(value(d, "outline"), Some("0" | "none")),
            "the input inside the bar draws its own line too: {d}"
        );
    }
}

/// R3: no focus rule of the form controls puts a line outside the control (a positive
/// `outline-offset` or a shadow), and the invalid control keeps its 2px danger border. Fails
/// today: both focus rules set `outline-offset:1px`.
#[test]
fn no_focus_rule_draws_a_ring_outside_a_control() {
    let mut focus_rules = 0;
    for path in ["ui/control.css", "ui/field.css"] {
        for (selector, declarations) in rules(&source(path)) {
            if !selector.contains(":focus") {
                continue;
            }
            focus_rules += 1;
            if let Some(offset) = value(&declarations, "outline-offset") {
                assert!(
                    px(offset) <= 0.0,
                    "{path}: `{selector}` draws its focus line {offset} outside the control"
                );
            }
            assert_eq!(
                value(&declarations, "box-shadow"),
                None,
                "{path}: `{selector}` draws a shadow ring: {declarations}"
            );
        }
    }
    // .control:focus, the bar's inner .control:focus and the bar's :focus-within
    assert!(focus_rules >= 3, "only {focus_rules} focus rules found");

    let invalid = rule("ui/control.css", ".control[aria-invalid=true]");
    assert_eq!(value(&invalid, "border-width"), Some("2px"), "{invalid}");
    assert_eq!(
        value(&invalid, "border-color"),
        Some("var(--danger)"),
        "{invalid}"
    );

    // the reader of offsets finds what it should
    assert!(px("1px") > 0.0);
    assert!(px("-2px") < 0.0);
    assert_eq!(px("0"), 0.0);
}

/// The selectors of a selector list, split at its top-level commas (those inside `:is(...)`,
/// `:has(...)` and the like stay put).
pub(super) fn selectors(list: &str) -> Vec<String> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0usize, 0);
    for (i, c) in list.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(list[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(list[start..].trim().to_string());
    out
}

/// Whether `selector` picks the Pick button inside the folder-picker bar while it has focus:
/// `<BAR> <compound>` ([`BAR`]) where the compound names `.path-pick` (on its own or in an
/// `:is(...)`/`:where(...)` list) and carries `:focus` or `:focus-visible`.
fn is_bar_button_focus(selector: &str) -> bool {
    is_bar_child_focus(selector, ".path-pick")
}

/// Whether `selector` picks a child of the folder-picker bar with class `class` while it has
/// focus (see [`is_bar_button_focus`]).
fn is_bar_child_focus(selector: &str, class: &str) -> bool {
    let Some(inner) = selector
        .strip_prefix(BAR)
        .and_then(|rest| rest.strip_prefix(' '))
    else {
        return false;
    };
    let inner = inner.trim();
    !inner.contains(' ')
        && inner.contains(class)
        && (inner.ends_with(":focus") || inner.ends_with(":focus-visible"))
}

/// R4: inside the folder-picker bar the Pick button draws no line of its own when it has focus:
/// the global `:focus-visible` (base.css, `outline-offset:2px`) would put a ring outside the bar
/// next to the bar's own line. field.css resets it (`outline:0`/`none`) with a selector that out-
/// ranks base.css's bare `:focus-visible`. Fails today: only the bar's `.control:focus` is reset.
#[test]
fn the_folder_picker_button_draws_no_line_of_its_own() {
    // the ring it would draw otherwise: base.css's global focus cue sits outside the element
    let global = rule("base.css", ":focus-visible");
    assert!(
        value(&global, "outline-offset").is_some_and(|o| px(o) > 0.0),
        "base.css `:focus-visible` no longer draws outside the element: {global}"
    );

    let resets: Vec<(String, String)> = rules(&source("ui/field.css"))
        .into_iter()
        .filter(|(list, _)| selectors(list).iter().any(|s| is_bar_button_focus(s)))
        .collect();
    assert!(
        !resets.is_empty(),
        "ui/field.css: no rule resets the Pick button's focus outline inside the bar \
         (`{BAR} .path-pick:focus-visible` or the like)"
    );
    for (selector, declarations) in &resets {
        let outline = value(declarations, "outline");
        assert!(
            matches!(outline, Some("0" | "none")),
            "ui/field.css: `{selector}` leaves the Pick button its own line: {declarations}"
        );
    }
    // the bar keeps its own line, so the button still shows focus
    let focus_within = format!("{BAR}:focus-within");
    let bar = rule("ui/field.css", &focus_within);
    assert_line_on_the_border(&focus_within, &bar);

    // the matcher finds the forms the plan allows and not the bar or the input
    assert!(is_bar_button_focus(&format!(
        "{BAR} .path-pick:focus-visible"
    )));
    assert!(is_bar_button_focus(&format!(
        "{BAR} :is(.control,.path-pick):focus"
    )));
    assert!(!is_bar_button_focus(&format!("{BAR} .control:focus")));
    assert!(!is_bar_button_focus(&format!("{BAR}:focus-within")));
    assert!(!is_bar_button_focus(&format!("{BAR} .path-pick:hover")));
    assert_eq!(
        selectors(".a:is(.b,.c):focus,.d"),
        [".a:is(.b,.c):focus", ".d"]
    );
}

/// The arguments of every `:has(...)` in `selector`, outermost first.
fn has_arguments(selector: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = selector;
    while let Some(at) = rest.find(":has(") {
        let open = at + ":has(".len();
        let mut depth = 1usize;
        let close = rest[open..]
            .char_indices()
            .find_map(|(i, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(open + i)
            })
            .unwrap_or_else(|| panic!("an unclosed :has( in `{selector}`"));
        out.push(&rest[open..close]);
        rest = &rest[close + 1..];
    }
    out
}

/// Task 455 R1: the rules that join the input and the folder button into one bar (no gap, the
/// input's end border and corners gone, the bar's focus-within line) apply only while the button
/// is shown. Script off, or no folder chooser, leaves the button `hidden` and the input must stay
/// a whole `.control`. So every `:has()` in ui/field.css that names `.path-pick` asks for a shown
/// one: `.path-pick:not([hidden])`. Fails today: `.field-row:has(.path-pick)` matches the hidden
/// button too, and the input loses its right border and rounded corners.
#[test]
fn the_folder_picker_bar_joins_only_while_its_button_is_shown() {
    let mut joining = 0;
    let mut on_a_hidden_button = Vec::new();
    for (list, _) in rules(&source("ui/field.css")) {
        for selector in selectors(&list) {
            let picks: Vec<&str> = has_arguments(&selector)
                .into_iter()
                .filter(|a| a.contains(".path-pick"))
                .collect();
            if picks.is_empty() {
                continue;
            }
            joining += 1;
            if picks.iter().any(|a| a.trim() != ".path-pick:not([hidden])") {
                on_a_hidden_button.push(selector);
            }
        }
    }
    // gap, the input's end, the button's start, the button's hover, the inner focus reset and
    // the bar's focus-within line
    assert!(
        joining >= 6,
        "ui/field.css: only {joining} bar-joining selectors found"
    );
    assert!(
        on_a_hidden_button.is_empty(),
        "ui/field.css: these join the bar while the folder button is hidden (script off, no \
         chooser), taking the input's end border and corners: {on_a_hidden_button:?}"
    );

    // the reader of :has() arguments finds what it should
    assert_eq!(
        has_arguments(".field-row:has(.path-pick:not([hidden])) .control"),
        [".path-pick:not([hidden])"]
    );
    assert_eq!(has_arguments(".a:has(.b):is(.c:has(.d))"), [".b", ".d"]);
    assert!(has_arguments(".field-row .path-pick[hidden]").is_empty());
}

// ---- task 331: the remaining focus rings lie on their element's own edge ----

/// R1: the notice's focus line lies on its own border. Fails today: `outline-offset:2px`.
#[test]
fn a_focused_notice_draws_its_line_on_its_border() {
    let focus = rule("ui/notice.css", ".notice:focus");
    assert_line_on_the_border(".notice:focus", &focus);
}

/// R2: the day picker's label draws its line on its own edge while the picker has focus. Fails
/// today: `outline-offset:2px`.
#[test]
fn a_focused_day_pick_draws_its_line_on_its_label() {
    let focus = rule("ui/day_nav.css", ".day-pick:focus-within .day-label");
    assert_line_on_the_border(".day-pick:focus-within .day-label", &focus);
}

/// R3: the side rail's focus line lies on its own border. Fails today: `outline-offset:2px`.
#[test]
fn a_focused_side_rail_draws_its_line_on_its_border() {
    let focus = rule("ui/side_rail.css", ".side-rail:focus-visible");
    assert_line_on_the_border(".side-rail:focus-visible", &focus);
}

/// The inline (left, right) paddings of a `padding` shorthand value, in px.
fn inline_padding(padding: &str) -> (f64, f64) {
    let parts: Vec<f64> = padding.split_whitespace().map(px).collect();
    match parts.as_slice() {
        [all] => (*all, *all),
        [_, inline] | [_, inline, _] => (*inline, *inline),
        [_, right, _, left] => (*left, *right),
        _ => panic!("unreadable padding: {padding}"),
    }
}

/// R4: the folded summary's inset line lies on its edge, and the summary has inline padding
/// (pulled back by an equal negative margin) so the line clears the chevron and label. Fails
/// today: `outline-offset:2px` and `padding:2px 0`.
#[test]
fn a_focused_folded_summary_draws_its_line_on_its_edge_clear_of_its_content() {
    let focus = rule("ui/folded_list.css", ".collapsible>summary:focus-visible");
    assert_line_on_the_border(".collapsible>summary:focus-visible", &focus);

    let summary = rule("ui/folded_list.css", ".collapsible>summary");
    let (left, right) = match (
        value(&summary, "padding-inline"),
        value(&summary, "padding"),
    ) {
        (Some(p), _) => inline_padding(p),
        (None, Some(p)) => inline_padding(p),
        _ => panic!("the summary has no padding: {summary}"),
    };
    assert!(
        left >= 4.0 && right >= 4.0,
        "the summary's inline padding ({left}px, {right}px) leaves the inset line on its content"
    );
    let margin = value(&summary, "margin-inline")
        .unwrap_or_else(|| panic!("the summary's padding is not offset by a margin: {summary}"));
    assert!(
        px(margin) <= -4.0,
        "the summary's inline margin {margin} does not undo its padding"
    );

    assert_eq!(inline_padding("2px 4px"), (4.0, 4.0));
    assert_eq!(inline_padding("2px 0"), (0.0, 0.0));
}

/// R5: the share-modes radio card draws its line on its own border, like a form control. Fails
/// today: `outline-offset:2px`.
#[test]
fn a_focused_share_mode_card_draws_its_line_on_its_border() {
    let focus = rule("org.css", ".share-modes .mode:has(input:focus-visible)");
    assert_line_on_the_border(".share-modes .mode:has(input:focus-visible)", &focus);
}

/// R6: no focus rule of the five stylesheets draws outside its element (a positive
/// `outline-offset`) or a shadow ring. Fails today: each has `outline-offset:2px`.
#[test]
fn no_focus_rule_of_these_stylesheets_draws_a_ring_outside_its_element() {
    for path in [
        "ui/notice.css",
        "ui/day_nav.css",
        "ui/side_rail.css",
        "ui/folded_list.css",
        "org.css",
    ] {
        let mut outside = Vec::new();
        for (selector, declarations) in rules(&source(path)) {
            if !selector.contains(":focus") {
                continue;
            }
            if value(&declarations, "outline-offset").is_some_and(|o| px(o) > 0.0) {
                outside.push(format!("`{selector}` has a positive outline-offset"));
            }
            if value(&declarations, "box-shadow").is_some() {
                outside.push(format!("`{selector}` has a box-shadow ring"));
            }
        }
        assert!(outside.is_empty(), "{path}: {outside:?}");
    }
}
