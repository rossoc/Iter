//! Task 448: the matrix quadrant headings read like the breadcrumb above the h1. The `<h2>`
//! carries the shared `.label` recipe (base.css: --t-label, 600, tracked, uppercase, muted), so
//! `.quad-head` keeps layout only: `.label` and `.quad-head` have equal specificity and
//! quadrant.css loads after base.css, so any type declaration on `.quad-head` would override the
//! recipe. The number and the count stay readable at --t-small. Read from the stylesheets as
//! `focus_border_tests` reads the controls.

use super::focus_border_tests::{rules, selectors, source, value};

const QUADRANT: &str = "ui/quadrant.css";

/// The type declarations the `.label` recipe owns: a rule that targets the heading must set none.
const TYPE: [&str; 7] = [
    "font",
    "font-size",
    "font-weight",
    "font-family",
    "letter-spacing",
    "text-transform",
    "color",
];

/// The last compound selector of `selector` (what the rule styles), pseudo-elements kept.
fn subject(selector: &str) -> &str {
    selector
        .rsplit([' ', '>', '+', '~'])
        .find(|s| !s.is_empty())
        .unwrap_or(selector)
}

/// Whether `compound` has the class `class` (not a longer class that starts with it).
fn has_class(compound: &str, class: &str) -> bool {
    let needle = format!(".{class}");
    compound.match_indices(&needle).any(|(i, _)| {
        compound[i + needle.len()..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'))
    })
}

/// The declarations of every rule of `path` (those inside `@media` included) one of whose
/// selectors styles an element of class `class` itself (not a descendant, not a pseudo-element).
fn rules_styling(path: &str, class: &str) -> Vec<(String, String)> {
    rules(&source(path))
        .into_iter()
        .filter(|(list, _)| {
            selectors(list).iter().any(|s| {
                let s = subject(s);
                has_class(s, class) && !s.contains("::")
            })
        })
        .collect()
}

/// The size token a rule sets: its `font-size`, or the `var(--t-...)` of its `font` shorthand.
fn size(declarations: &str) -> Option<String> {
    value(declarations, "font-size")
        .map(str::to_string)
        .or_else(|| {
            value(declarations, "font").map(|f| {
                f.split_whitespace()
                    .find(|w| w.contains("--t-"))
                    .map_or_else(
                        || f.to_string(),
                        |w| w.split('/').next().unwrap_or(w).to_string(),
                    )
            })
        })
}

/// R2: no rule of quadrant.css that styles `.quad-head` sets a type declaration, so the `.label`
/// recipe's size, weight, tracking, case and colour reach the heading. Fails today: `.quad-head`
/// sets `font-size:var(--t-title);font-weight:600;letter-spacing:-.015em`.
#[test]
fn the_quadrant_heading_takes_its_type_from_the_label_recipe() {
    let heads = rules_styling(QUADRANT, "quad-head");
    assert!(!heads.is_empty(), "{QUADRANT}: no rule styles `.quad-head`");
    for (selector, d) in &heads {
        for property in TYPE {
            assert_eq!(
                value(d, property),
                None,
                "{QUADRANT}: `{selector}` sets {property}, overriding the `.label` recipe: {d}"
            );
        }
    }
    // the recipe the heading takes is the breadcrumb's, on the P12 tokens
    let label = rules(&source("base.css"))
        .into_iter()
        .find(|(list, _)| selectors(list).iter().any(|s| s == ".label"))
        .map(|(_, d)| d)
        .expect("base.css: the `.label` recipe");
    assert_eq!(
        value(&label, "font-size"),
        Some("var(--t-label)"),
        "{label}"
    );
    assert_eq!(
        value(&label, "text-transform"),
        Some("uppercase"),
        "{label}"
    );
    assert_eq!(value(&label, "color"), Some("var(--muted)"), "{label}");
}

/// R3 (guard): the number and the count stay readable at --t-small: the number is `.mono`
/// (base.css, --t-small), the count's pill is `.count` (count.css, --t-small), and nothing in
/// quadrant.css sets either to another size. Passes today.
#[test]
fn the_quadrant_number_and_count_stay_small_not_label_sized() {
    let small = Some("var(--t-small)".to_string());
    for (path, class) in [("base.css", "mono"), ("ui/count.css", "count")] {
        let own = rules_styling(path, class);
        assert!(
            own.iter().any(|(_, d)| size(d) == small),
            "{path}: `.{class}` no longer reads --t-small: {own:?}"
        );
    }
    for class in ["quad-num", "count"] {
        for (selector, d) in rules_styling(QUADRANT, class) {
            if let Some(s) = size(&d) {
                assert_eq!(
                    Some(s.clone()),
                    small,
                    "{QUADRANT}: `{selector}` sizes the quadrant's {class} to {s}, not --t-small"
                );
            }
        }
    }

    // the readers find what they should
    assert_eq!(subject(".quad-head .count"), ".count");
    assert_eq!(subject(".quad>.quad-head"), ".quad-head");
    assert!(has_class(".quad-head", "quad-head"));
    assert!(!has_class(".quad-header", "quad-head"));
    assert_eq!(
        size("font:500 var(--t-small) var(--mono)").as_deref(),
        Some("var(--t-small)")
    );
    assert_eq!(
        size("font:var(--t-small)/1.45 var(--mono)").as_deref(),
        Some("var(--t-small)")
    );
    assert_eq!(
        size("font-size:var(--t-label)").as_deref(),
        Some("var(--t-label)")
    );
    assert_eq!(size("color:red"), None);
}
