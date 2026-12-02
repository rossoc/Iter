//! Task 333, R5: the toasts' look. The fill is translucent (what is under a toast shows through,
//! with a light backdrop blur) and the border is a solid 1px line of the fill's own color, opaque;
//! the text keeps a contrast of at least 4.5:1 over a white and over a black page in both themes;
//! forced colors and the error's thicker left edge stay.
//!
//! Read from `base.css` and `ui/toast.css` with a small evaluator: the declarations of `.toast`
//! then `.toast.<kind>` (in source order, outside any `@media` but the dark scheme's), with `var()`
//! resolved against those rules and `:root` (light, or light then dark). It knows the color forms
//! a translucent fill is written in: `#rgb`, `#rrggbb`, `rgb()`/`rgba()`, and
//! `color-mix(in srgb, <color> <p>%, transparent)` (or `transparent <q>%`).

use std::path::PathBuf;

fn css() -> String {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |p: &str| std::fs::read_to_string(dir.join(p)).expect("the stylesheet reads");
    format!("{}\n{}", read("base.css"), read("ui/toast.css"))
}

fn toast_css() -> String {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    std::fs::read_to_string(dir.join("ui/toast.css")).expect("toast.css reads")
}

fn strip_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        rest = rest[at + 2..]
            .find("*/")
            .map_or("", |end| &rest[at + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

/// One style rule: the `@media` it is in (whitespace removed, `None` at the top), its selectors
/// and its declarations in order.
struct Rule {
    media: Option<String>,
    selectors: Vec<String>,
    decls: Vec<(String, String)>,
}

fn rules(text: &str) -> Vec<Rule> {
    fn walk(text: &str, media: Option<&str>, out: &mut Vec<Rule>) {
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let head = rest[..open].trim();
            let mut depth = 0;
            let mut close = open;
            for (i, c) in rest[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            close = open + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let body = &rest[open + 1..close];
            if let Some(m) = head.strip_prefix("@media") {
                let m: String = m.chars().filter(|c| !c.is_whitespace()).collect();
                walk(body, Some(&m), out);
            } else if !head.starts_with('@') {
                let decls = body
                    .split(';')
                    .filter_map(|d| d.split_once(':'))
                    .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                    .collect();
                out.push(Rule {
                    media: media.map(str::to_string),
                    selectors: head.split(',').map(|s| s.trim().to_string()).collect(),
                    decls,
                });
            }
            rest = &rest[close + 1..];
        }
    }
    let mut out = Vec::new();
    walk(&strip_comments(text), None, &mut out);
    out
}

const DARK: &str = "(prefers-color-scheme:dark)";

fn in_theme(rule: &Rule, dark: bool) -> bool {
    match rule.media.as_deref() {
        None => true,
        Some(m) => dark && m == DARK,
    }
}

/// The declarations that apply to a `.toast.<kind>` in a theme: `:root`, then `.toast`, then
/// `.toast.<kind>`, each in source order (a later one wins).
fn cascade(all: &[Rule], kind: &str, dark: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for wanted in [
        ":root".to_string(),
        ".toast".into(),
        format!(".toast.{kind}"),
    ] {
        for rule in all
            .iter()
            .filter(|r| in_theme(r, dark) && r.selectors.contains(&wanted))
        {
            out.extend(rule.decls.iter().cloned());
        }
    }
    out
}

fn last<'a>(decls: &'a [(String, String)], prop: &str) -> Option<&'a str> {
    decls
        .iter()
        .rev()
        .find(|(k, _)| k == prop)
        .map(|(_, v)| v.as_str())
}

/// `value` with every `var(--x)` replaced by its value in `decls` (a few levels deep).
fn resolve(value: &str, decls: &[(String, String)]) -> String {
    let mut text = value.to_string();
    for _ in 0..8 {
        let Some(at) = text.find("var(") else { break };
        let mut depth = 0;
        let mut end = at;
        for (i, c) in text[at..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = at + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let inner = &text[at + 4..end];
        let (name, fallback) = inner.split_once(',').unwrap_or((inner, ""));
        let got = last(decls, name.trim())
            .unwrap_or(fallback.trim())
            .to_string();
        text.replace_range(at..=end, &got);
    }
    text
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rgba(f64, f64, f64, f64);

fn hex(text: &str) -> Option<Rgba> {
    let h = text.strip_prefix('#')?;
    let digit = |s: &str| u8::from_str_radix(s, 16).ok().map(f64::from);
    match h.len() {
        3 => {
            let c: Vec<f64> = h
                .chars()
                .map(|c| digit(&c.to_string().repeat(2)))
                .collect::<Option<_>>()?;
            Some(Rgba(c[0], c[1], c[2], 1.0))
        }
        6 | 8 => {
            let a = if h.len() == 8 {
                digit(&h[6..8])? / 255.0
            } else {
                1.0
            };
            Some(Rgba(
                digit(&h[0..2])?,
                digit(&h[2..4])?,
                digit(&h[4..6])?,
                a,
            ))
        }
        _ => None,
    }
}

/// The arguments of `name(...)` at the start of `text`, split at the top-level commas.
fn args<'a>(text: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let inner = text
        .strip_prefix(name)?
        .strip_prefix('(')?
        .strip_suffix(')')?;
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, c) in inner.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(inner[start..].trim());
    Some(parts)
}

/// A color and its optional `<p>%` in a `color-mix` argument.
fn weighted(text: &str) -> (String, Option<f64>) {
    let text = text.trim();
    match text.rsplit_once(' ') {
        Some((color, p)) if p.ends_with('%') && !color.trim().ends_with(',') => (
            color.trim().to_string(),
            p.trim_end_matches('%').parse::<f64>().ok(),
        ),
        _ => (text.to_string(), None),
    }
}

fn color(text: &str) -> Option<Rgba> {
    let text = text.trim();
    if text == "transparent" {
        return Some(Rgba(0.0, 0.0, 0.0, 0.0));
    }
    if let Some(c) = hex(text) {
        return Some(c);
    }
    for name in ["rgba", "rgb"] {
        if let Some(a) = args(text, name) {
            let a: Vec<&str> = if a.len() == 1 {
                a[0].split(|c: char| c.is_whitespace() || c == '/')
                    .filter(|s| !s.is_empty())
                    .collect()
            } else {
                a
            };
            let n = |s: &str| {
                s.strip_suffix('%').map_or_else(
                    || s.parse::<f64>().ok(),
                    |p| p.parse::<f64>().ok().map(|p| p / 100.0),
                )
            };
            let alpha = a.get(3).and_then(|s| n(s)).unwrap_or(1.0);
            return Some(Rgba(n(a[0])?, n(a[1])?, n(a[2])?, alpha));
        }
    }
    if let Some(a) = args(text, "color-mix") {
        if a.len() != 3 || !a[0].replace(' ', "").eq_ignore_ascii_case("insrgb") {
            return None;
        }
        let (one, p1) = weighted(a[1]);
        let (two, p2) = weighted(a[2]);
        let (one, two) = (color(&one)?, color(&two)?);
        let p1 = p1.or(p2.map(|p| 100.0 - p)).unwrap_or(50.0) / 100.0;
        let p2 = 1.0 - p1;
        // premultiplied, as CSS mixes
        let alpha = one.3 * p1 + two.3 * p2;
        if alpha == 0.0 {
            return Some(Rgba(0.0, 0.0, 0.0, 0.0));
        }
        let mix = |a: f64, b: f64| (a * one.3 * p1 + b * two.3 * p2) / alpha;
        return Some(Rgba(
            mix(one.0, two.0),
            mix(one.1, two.1),
            mix(one.2, two.2),
            alpha,
        ));
    }
    None
}

/// `top` laid over the opaque `under`.
fn over(top: Rgba, under: Rgba) -> Rgba {
    let a = top.3;
    Rgba(
        top.0 * a + under.0 * (1.0 - a),
        top.1 * a + under.1 * (1.0 - a),
        top.2 * a + under.2 * (1.0 - a),
        1.0,
    )
}

fn luminance(c: Rgba) -> f64 {
    let lin = |v: f64| {
        let v = v / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The resolved fill of a `.toast.<kind>` in a theme.
fn fill(decls: &[(String, String)]) -> Option<Rgba> {
    let value = last(decls, "background-color").or_else(|| last(decls, "background"))?;
    color(&resolve(value, decls))
}

/// The `.toast.<kind>` border's width, style and color (top edge: the error's left one is thicker).
fn border(decls: &[(String, String)]) -> (String, String, Option<Rgba>) {
    let (mut width, mut style, mut paint) = (String::new(), String::new(), None);
    for (k, v) in decls {
        let v = resolve(v, decls);
        match k.as_str() {
            "border" | "border-top" => {
                let mut rest = v.as_str();
                // the color may hold spaces (color-mix): width and style are the first two words
                for _ in 0..2 {
                    let (word, tail) = rest.split_once(' ').unwrap_or((rest, ""));
                    if word.ends_with("px") || word == "0" {
                        width = word.to_string();
                    } else {
                        style = word.to_string();
                    }
                    rest = tail.trim();
                }
                paint = color(rest);
            }
            "border-width" => width = v.split_whitespace().next().unwrap_or_default().into(),
            "border-style" => style = v.split_whitespace().next().unwrap_or_default().into(),
            "border-color" => paint = color(&v),
            _ => {}
        }
    }
    (width, style, paint)
}

fn close(a: Rgba, b: Rgba) -> bool {
    (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0 && (a.2 - b.2).abs() < 1.0
}

const WHITE: Rgba = Rgba(255.0, 255.0, 255.0, 1.0);
const BLACK: Rgba = Rgba(0.0, 0.0, 0.0, 1.0);

/// R5: each kind's fill is translucent (alpha below 1, though not so faint it is lost), and its
/// border is a solid 1px line of the fill's own color, opaque. Fails today: the fill is opaque
/// and there is no border.
#[test]
fn a_toast_is_translucent_with_a_solid_border_of_its_color() {
    let all = rules(&css());
    for kind in ["ok", "error"] {
        for dark in [false, true] {
            let theme = if dark { "dark" } else { "light" };
            let decls = cascade(&all, kind, dark);
            let fill =
                fill(&decls).unwrap_or_else(|| panic!("{kind} ({theme}): a fill the test reads"));
            assert!(
                fill.3 < 1.0 && fill.3 >= 0.5,
                "{kind} ({theme}): the fill is translucent, alpha in [0.5, 1): {fill:?}"
            );
            let (width, style, paint) = border(&decls);
            assert_eq!(width, "1px", "{kind} ({theme}): a 1px border");
            assert_eq!(style, "solid", "{kind} ({theme}): a solid border");
            let paint =
                paint.unwrap_or_else(|| panic!("{kind} ({theme}): a border color the test reads"));
            assert!(
                paint.3 == 1.0 && close(paint, fill),
                "{kind} ({theme}): the border is the fill's own color, opaque: {paint:?} vs {fill:?}"
            );
        }
    }
}

/// R5: what is under a toast shows through with a light blur: `.toast` has a `backdrop-filter`
/// with `blur(`. Fails today.
#[test]
fn a_toast_blurs_what_is_under_it() {
    let all = rules(&css());
    let decls = cascade(&all, "ok", false);
    let filter = last(&decls, "backdrop-filter")
        .or_else(|| last(&decls, "-webkit-backdrop-filter"))
        .unwrap_or_default();
    assert!(filter.contains("blur("), "a backdrop blur: {filter:?}");
}

/// R5: the text of each kind keeps a contrast of at least 4.5:1 over the toast laid on a white
/// and on a black page, in both themes. Passes today (the fill is opaque): it guards the alpha
/// the change picks.
#[test]
fn a_toast_text_keeps_its_contrast_over_white_and_black() {
    let all = rules(&css());
    for kind in ["ok", "error"] {
        for dark in [false, true] {
            let theme = if dark { "dark" } else { "light" };
            let decls = cascade(&all, kind, dark);
            let fill = fill(&decls).unwrap_or_else(|| panic!("{kind} ({theme}): a fill"));
            let text = last(&decls, "color")
                .and_then(|v| color(&resolve(v, &decls)))
                .unwrap_or_else(|| panic!("{kind} ({theme}): a text color"));
            for (name, page) in [("white", WHITE), ("black", BLACK)] {
                let under = over(fill, page);
                let ratio = contrast(over(text, under), under);
                assert!(
                    ratio >= 4.5,
                    "{kind} ({theme}) over {name}: contrast {ratio:.2} < 4.5 (fill {fill:?})"
                );
            }
        }
    }
    // the evaluator is right on the forms it reads
    assert_eq!(color("#fff"), Some(WHITE));
    let half = color("color-mix(in srgb,#3b5bd3 80%,transparent)").expect("reads");
    assert!(close(half, Rgba(59.0, 91.0, 211.0, 1.0)) && (half.3 - 0.8).abs() < 1e-9);
    let q = color("color-mix(in srgb, #3b5bd3, transparent 15%)").expect("reads");
    assert!((q.3 - 0.85).abs() < 1e-9);
    assert!((contrast(WHITE, BLACK) - 21.0).abs() < 0.01);
}

/// R5: forced colors keep a visible border, and the error keeps its thicker left edge. Passes
/// today (a guard).
#[test]
fn forced_colors_and_the_error_edge_stay() {
    let text = toast_css();
    let all = rules(&text);
    let forced: Vec<&Rule> = all
        .iter()
        .filter(|r| {
            r.media
                .as_deref()
                .is_some_and(|m| m.contains("forced-colors:active"))
        })
        .collect();
    assert!(
        forced
            .iter()
            .any(|r| r.selectors.iter().any(|s| s.starts_with(".toast"))
                && r.decls.iter().any(|(k, _)| k.starts_with("border"))),
        "forced colors draw a border round a toast"
    );
    let error = cascade(&all, "error", false);
    let left = last(&error, "border-left-width")
        .map(str::to_string)
        .or_else(|| {
            last(&error, "border-left")
                .map(|v| v.split_whitespace().next().unwrap_or_default().to_string())
        })
        .unwrap_or_default();
    let px: f64 = left.trim_end_matches("px").parse().unwrap_or(0.0);
    assert!(
        px > 1.0,
        "the error's left edge is thicker than its border: {left:?}"
    );
}
