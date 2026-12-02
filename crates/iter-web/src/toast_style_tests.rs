//! Task 333, R5: the toasts' look. The fill is translucent (with a light backdrop blur) and the
//! border a solid 1px opaque line of the fill's own color; the text keeps 4.5:1 over a white and
//! a black page in both themes; forced colors and the error's thicker left edge stay. Read from
//! `ui/toast.css` (which holds every toast token) with an evaluator for the forms it uses: `#rgb`,
//! `#rrggbb`, `transparent`, `var(--x)` and `color-mix(in srgb,A p%,B)`.

use super::focus_border_tests::{rules, source, value};

/// toast.css's text outside any `@media` (`None`), or the body of the `@media` block `query`
/// (toast.css's blocks hold plain rules, so each ends at the first `}}`).
fn sheet(query: Option<&str>) -> String {
    let (mut css, mut found) = (source("ui/toast.css"), None);
    while let Some(at) = css.find("@media") {
        let open = at + css[at..].find('{').expect("a media block");
        let close = open + css[open..].find("}}").expect("a closed media block");
        if query == Some(css[at + 6..open].trim()) {
            found = Some(css[open + 1..=close].to_string());
        }
        css.replace_range(at..close + 2, "");
    }
    match query {
        None => css,
        Some(q) => found.unwrap_or_else(|| panic!("no @media {q}")),
    }
}

/// Declarations (property, value) in source order.
type Decls = Vec<(String, String)>;

/// The declarations of the rules named exactly `selector`.
fn decls(css: &str, selector: &str) -> Decls {
    let rules = rules(css).into_iter().filter(|(s, _)| s == selector);
    let all: Vec<String> = rules.map(|(_, d)| d).collect();
    all.iter()
        .flat_map(|d| d.split(';'))
        .filter_map(|d| d.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

/// What applies to a `.toast.<kind>`: `:root` (then the dark one), `.toast`, `.toast.<kind>`.
fn cascade(kind: &str, dark: bool) -> Decls {
    let top = sheet(None);
    let mut out = decls(&top, ":root");
    if dark {
        out.extend(decls(&sheet(Some("(prefers-color-scheme:dark)")), ":root"));
    }
    out.extend(decls(&top, ".toast"));
    out.extend(decls(&top, &format!(".toast.{kind}")));
    out
}

/// The last value of `prop` (a later declaration wins), its `var()`s resolved.
fn last(decls: &[(String, String)], prop: &str) -> Option<String> {
    let found = decls.iter().rev().find(|(k, _)| k == prop);
    found.map(|(_, v)| resolve(v, decls))
}

fn resolve(value: &str, decls: &[(String, String)]) -> String {
    let mut text = value.to_string();
    while let Some(at) = text.find("var(") {
        let end = at + text[at..].find(')').expect("a closed var()");
        let got = last(decls, text[at + 4..end].trim()).unwrap_or_default();
        text.replace_range(at..=end, &got);
    }
    text
}

/// r, g, b (0-255) and alpha (0-1).
type Rgba = [f64; 4];

const WHITE: Rgba = [255.0, 255.0, 255.0, 1.0];
const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

fn color(text: &str) -> Option<Rgba> {
    let text = text.trim();
    if text == "transparent" {
        return Some([0.0; 4]);
    }
    if let Some(h) = text.strip_prefix('#') {
        let h = match h.len() {
            3 => h.chars().flat_map(|c| [c, c]).collect(),
            6 => h.to_string(),
            _ => return None,
        };
        let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(f64::from);
        return Some([c(0)?, c(2)?, c(4)?, 1.0]);
    }
    let inner = text.strip_prefix("color-mix(in srgb,")?.strip_suffix(')')?;
    let (one, two) = inner.split_once(',')?;
    let (one, p) = match one.trim().rsplit_once(' ') {
        Some((c, p)) if p.ends_with('%') => (c, p.trim_end_matches('%').parse::<f64>().ok()?),
        _ => (one, 50.0),
    };
    let (one, two, p) = (color(one)?, color(two)?, p / 100.0);
    // premultiplied, as CSS mixes
    let alpha = one[3] * p + two[3] * (1.0 - p);
    let mix = |i: usize| (one[i] * one[3] * p + two[i] * two[3] * (1.0 - p)) / alpha;
    Some([mix(0), mix(1), mix(2), alpha])
}

/// `top` laid over the opaque `under`.
fn over(top: Rgba, under: Rgba) -> Rgba {
    let lay = |i: usize| top[i] * top[3] + under[i] * (1.0 - top[3]);
    [lay(0), lay(1), lay(2), 1.0]
}

fn contrast(a: Rgba, b: Rgba) -> f64 {
    let lum = |c: Rgba| {
        let lin = |v: f64| {
            let v = v / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Each kind in each theme: its resolved declarations, its fill and its text color.
fn each_toast() -> Vec<(String, Decls, Rgba, Rgba)> {
    let mut out = Vec::new();
    for kind in ["ok", "error"] {
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            let what = format!("{kind} ({theme})");
            let d = cascade(kind, dark);
            let fill = last(&d, "background").and_then(|v| color(&v));
            let fill = fill.unwrap_or_else(|| panic!("{what}: a fill the test reads"));
            let text = last(&d, "color").and_then(|v| color(&v));
            let text = text.unwrap_or_else(|| panic!("{what}: a text color the test reads"));
            out.push((what, d, fill, text));
        }
    }
    out
}

fn close(a: Rgba, b: Rgba) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1.0)
}

/// R5: each kind's fill is translucent (alpha in [0.5, 1)), and its border (top edge: the
/// error's left one is thicker) a solid 1px line of the fill's own color, opaque.
#[test]
fn a_toast_is_translucent_with_a_solid_border_of_its_color() {
    for (what, d, fill, _) in each_toast() {
        assert!((0.5..1.0).contains(&fill[3]), "{what}: alpha {fill:?}");
        let (mut width, mut style, mut paint) = (String::new(), String::new(), None);
        for (k, v) in &d {
            let v = resolve(v, &d);
            match k.as_str() {
                "border" => {
                    let mut words = v.splitn(3, ' ');
                    width = words.next().unwrap_or_default().into();
                    style = words.next().unwrap_or_default().into();
                    paint = words.next().and_then(color);
                }
                "border-width" => width = v,
                "border-style" => style = v,
                "border-color" => paint = color(&v),
                _ => {}
            }
        }
        assert_eq!((width.as_str(), style.as_str()), ("1px", "solid"), "{what}");
        let paint = paint.unwrap_or_else(|| panic!("{what}: a border color the test reads"));
        assert!(
            paint[3] == 1.0 && close(paint, fill),
            "{what}: the border is the fill's own color, opaque: {paint:?} vs {fill:?}"
        );
    }
}

/// R5: what is under a toast shows through with a light blur.
#[test]
fn a_toast_blurs_what_is_under_it() {
    let toast = rules(&sheet(None)).into_iter().find(|(s, _)| s == ".toast");
    let toast = toast.expect("a .toast rule").1;
    let filter = value(&toast, "backdrop-filter").unwrap_or_default();
    assert!(filter.contains("blur("), "a backdrop blur: {filter:?}");
}

/// R5: the text of each kind keeps 4.5:1 over the toast laid on a white and on a black page, in
/// both themes: it guards the alpha.
#[test]
fn a_toast_text_keeps_its_contrast_over_white_and_black() {
    for (what, _, fill, text) in each_toast() {
        for (name, page) in [("white", WHITE), ("black", BLACK)] {
            let under = over(fill, page);
            let ratio = contrast(over(text, under), under);
            assert!(ratio >= 4.5, "{what} on {name}: {ratio:.2} < 4.5");
        }
    }
    // the evaluator is right on the forms it reads
    assert_eq!(color("#fff"), Some(WHITE));
    let mix = color("color-mix(in srgb,#3b5bd3 80%,transparent)").expect("reads");
    assert!(close(mix, [59.0, 91.0, 211.0, 1.0]) && (mix[3] - 0.8).abs() < 1e-9);
    assert!((contrast(WHITE, BLACK) - 21.0).abs() < 0.01);
}

/// R5: forced colors keep a visible border, and the error keeps its thicker left edge.
#[test]
fn forced_colors_and_the_error_edge_stay() {
    let forced = rules(&sheet(Some("(forced-colors:active)")));
    let drawn = |(s, d): &(String, String)| s.starts_with(".toast") && d.contains("border");
    let drawn = forced.iter().any(drawn);
    assert!(drawn, "forced colors draw a toast's border");
    let error = cascade("error", false);
    let left = last(&error, "border-left-width").or_else(|| last(&error, "border-left"));
    let left = left.unwrap_or_default();
    let px = left.split("px").next().unwrap_or_default();
    let thicker = px.parse::<f64>().is_ok_and(|n| n > 1.0);
    assert!(
        thicker,
        "the error's left edge is thicker than 1px: {left:?}"
    );
}
