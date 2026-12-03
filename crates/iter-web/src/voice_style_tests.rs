//! The AI button's and the chat's rules (tasks 347, 351, 358, 403, 422, 423), read from
//! `ui/voice.css` and `ui/chat.css` with the sheets they cascade with. One reader: an element is
//! written as a compound selector ([`El`]), a place as a chain of them ([`path`]); [`Sheet::get`]
//! gives what the cascade gives the chain's last element, [`length`] reads a length through the
//! chain's custom properties. Each test cites what it guards (task 351's R-numbers unless a task
//! is named).

use super::focus_border_tests::{rules, selectors, source, value};

const VOICE: &str = "ui/voice.css";
const CHAT: &str = "ui/chat.css";
/// The sheets the button and the chat cascade with, in `/style.css`'s order (`ui/mod.rs`).
const ALL: [&str; 8] = [
    "base.css",
    "ui/frame.css",
    "ui/button.css",
    "ui/control.css",
    "ui/field.css",
    "ui/search.css",
    VOICE,
    CHAT,
];
const BG: [&str; 2] = ["background", "background-color"];
const BLURS: [&str; 2] = ["backdrop-filter", "-webkit-backdrop-filter"];
const MASKS: [&str; 2] = ["mask-image", "-webkit-mask-image"];
/// What moves a box (R21, R53).
const POSITION: [&str; 7] = [
    "top",
    "right",
    "bottom",
    "left",
    "inset",
    "transform",
    "translate",
];
/// The button's icons (task 403, R4: `data-voice-icon`, one per mode).
const ICONS: [&str; 4] = ["ai", "mic", "send", "stop"];

macro_rules! check {
    ($wrong:ident, $ok:expr, $($msg:tt)+) => {
        let ok: bool = $ok;
        if !ok {
            $wrong.push(format!($($msg)+));
        }
    };
}

fn report(wrong: Vec<String>) {
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

// ---- the sheets ------------------------------------------------------------------------------

/// `css` with its comments removed.
fn uncommented(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start..]
            .find("*/")
            .map_or("", |end| &rest[start + end + 2..]);
    }
    out.push_str(rest);
    out
}

/// The `@media` blocks of `css`: each query (spaces dropped) and the range of its body.
fn blocks(css: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    for (at, _) in css.match_indices("@media") {
        let Some(open) = css[at..].find('{').map(|i| at + i) else {
            continue;
        };
        let mut depth = 0;
        for (i, c) in css[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        out.push((css[at..open].replace(' ', ""), open + 1..open + i));
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The bodies of the `@media` blocks of `css` whose query contains `query` (spaces ignored).
fn media(css: &str, query: &str) -> Vec<String> {
    let query = query.replace(' ', "");
    blocks(css)
        .into_iter()
        .filter(|(q, _)| q.contains(&query))
        .map(|(_, r)| css[r].to_string())
        .collect()
}

/// `css` with the bodies of the `@media` blocks whose query `keep` refuses cut out.
fn keep_media(css: &str, keep: impl Fn(&str) -> bool) -> String {
    let (mut out, mut from) = (String::new(), 0);
    for (q, r) in blocks(css) {
        if !keep(&q) && r.start >= from {
            out.push_str(&css[from..r.start]);
            from = r.end;
        }
    }
    out.push_str(&css[from..]);
    out
}

/// `css` without the `@media` blocks whose query contains `query`.
fn without_media(css: &str, query: &str) -> String {
    let query = query.replace(' ', "");
    keep_media(css, |q| !q.contains(&query))
}

/// A window: its width, a coarse pointer (a finger) or a fine one, light or dark. It is 800px
/// tall, hovers, has no forced colours and allows motion.
#[derive(Clone, Copy)]
struct Window {
    width: f64,
    coarse: bool,
    dark: bool,
}

const fn window(width: f64, coarse: bool) -> Window {
    Window {
        width,
        coarse,
        dark: false,
    }
}

const WIDE: Window = window(1280.0, false);
const PHONE: Window = window(390.0, false);
const TOUCH: Window = window(390.0, true);
/// The windows the geometry is measured in (task 403, R8): desktop, a phone and the narrowest
/// phone, each with a fine and a coarse pointer; task 510 adds a ~420px phone.
const WINDOWS: [Window; 7] = [
    WIDE,
    window(1280.0, true),
    window(420.0, false),
    PHONE,
    TOUCH,
    window(320.0, false),
    window(320.0, true),
];

impl Window {
    fn name(self) -> String {
        let pointer = if self.coarse { "coarse" } else { "fine" };
        format!("{}px, {pointer} pointer", self.width)
    }
}

/// Whether a `@media` query (spaces dropped, as [`blocks`] gives it) holds in `w`.
fn applies(query: &str, w: Window) -> bool {
    query.trim_start_matches("@media").split(',').any(|part| {
        part.split(")and(")
            .all(|f| match f.trim_matches(['(', ')']).split_once(':') {
                Some(("max-width", n)) => px_of(n).is_some_and(|n| w.width <= n),
                Some(("max-height", n)) => px_of(n).is_some_and(|n| 800.0 <= n),
                Some(("pointer", p)) => (p == "coarse") == w.coarse,
                Some(("prefers-color-scheme", s)) => (s == "dark") == w.dark,
                Some(("prefers-reduced-motion", m)) => m == "no-preference",
                Some(("forced-colors", _)) => false,
                _ => true,
            })
    })
}

// ---- selectors and the cascade ---------------------------------------------------------------

/// The simple selectors of a compound or a chain (`.voice[data-mode="mic"] a:not(.x)::after`):
/// `[...]`, `:name(...)`, `:name`, `::name`, `.class`, `#id`, a type; combinators and quotes
/// dropped.
fn simple_selectors(selector: &str) -> Vec<String> {
    let chars: Vec<char> = selector.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || matches!(c, '>' | '+' | '~') {
            i += 1;
            continue;
        }
        let start = i;
        if c == '[' {
            while i < chars.len() && chars[i] != ']' {
                i += 1;
            }
            i += 1;
        } else {
            i += 1;
            if c == ':' && chars.get(i) == Some(&':') {
                i += 1;
            }
            while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '-' | '_')) {
                i += 1;
            }
            if chars.get(i) == Some(&'(') {
                let mut depth = 0;
                while i < chars.len() {
                    match chars[i] {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
        }
        let simple: String = chars[start..i.min(chars.len())].iter().collect();
        out.push(simple.replace(['"', '\''], ""));
    }
    out
}

/// The compounds of a selector, its combinators dropped (`a > b c` is `a`, `b`, `c`).
fn compounds(selector: &str) -> Vec<String> {
    let (mut out, mut depth, mut cur) = (Vec::new(), 0usize, String::new());
    for c in selector.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && (c.is_whitespace() || matches!(c, '>' | '+' | '~')) {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

type Spec = (u32, u32, u32);

/// A selector's specificity: ids, then classes, attributes and pseudo-classes (`:is`, `:not`,
/// `:has` their most specific argument, `:where` none), then types and pseudo-elements.
fn specificity(selector: &str) -> Spec {
    simple_selectors(selector)
        .iter()
        .map(|s| {
            if s.starts_with('#') {
                (1, 0, 0)
            } else if let Some(rest) = s.strip_prefix(':').filter(|r| !r.starts_with(':')) {
                match rest.split_once('(') {
                    Some(("where", _)) => (0, 0, 0),
                    Some((_, a)) => selectors(a.strip_suffix(')').unwrap_or(a))
                        .iter()
                        .map(|x| specificity(x))
                        .max()
                        .unwrap_or_default(),
                    None => (0, 1, 0),
                }
            } else if s.starts_with(['.', '[']) {
                (0, 1, 0)
            } else if s == "*" {
                (0, 0, 0)
            } else {
                (0, 0, 1)
            }
        })
        .fold((0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2))
}

/// An element, written as a compound selector: its tag, classes, `#id`, attributes (`[name]`,
/// `[name=value]`) and the states it is in (`:hover`, `:first-child`, `:has(.chat)`).
#[derive(Clone)]
struct El(Vec<String>);

impl El {
    fn of(compound: &str) -> El {
        El(simple_selectors(compound))
    }
}

/// A chain of elements, outermost first, written as a descendant selector.
fn path(chain: &str) -> Vec<El> {
    compounds(chain).iter().map(|c| El::of(c)).collect()
}

/// Whether the simple selector `simple` holds for `el`: `:not`, `:is`, `:where` and `:root` as CSS
/// says, `[name]` whatever its value, anything else when `el` lists it.
fn holds(simple: &str, el: &El) -> bool {
    if let Some(rest) = simple.strip_prefix(':').filter(|r| !r.starts_with(':')) {
        if rest == "root" {
            return el.0.first().is_some_and(|t| t == "html");
        }
        if let Some((name @ ("not" | "is" | "where"), args)) =
            rest.strip_suffix(')').and_then(|r| r.split_once('('))
        {
            let any = selectors(args)
                .iter()
                .any(|c| simple_selectors(c).iter().all(|s| holds(s, el)));
            return any != (name == "not");
        }
    }
    if let Some(name) = simple
        .strip_prefix('[')
        .and_then(|a| a.strip_suffix(']'))
        .filter(|a| !a.contains('='))
    {
        let valued = format!("[{name}=");
        return el.0.iter().any(|x| x == simple || x.starts_with(&valued));
    }
    simple == "*" || el.0.iter().any(|x| x == simple)
}

/// One selector of a rule, read once: its compounds (none for a sibling combinator, which never
/// holds here), its specificity and the rule's declarations.
struct Rule {
    selector: String,
    parts: Vec<Vec<String>>,
    spec: Spec,
    decls: String,
}

impl Rule {
    /// Whether it picks the last element of `chain`: its last compound holds for it, each other
    /// compound for an ancestor, in order.
    fn picks(&self, chain: &[El]) -> bool {
        let (Some((last, rest)), Some((el, up))) = (self.parts.split_last(), chain.split_last())
        else {
            return false;
        };
        let mut at = 0;
        last.iter().all(|s| holds(s, el))
            && rest.iter().all(|c| {
                match up[at..].iter().position(|a| c.iter().all(|s| holds(s, a))) {
                    Some(i) => {
                        at += i + 1;
                        true
                    }
                    None => false,
                }
            })
    }

    /// Its last compound's simple selectors.
    fn last(&self) -> &[String] {
        self.parts.last().map_or(&[], Vec::as_slice)
    }
}

/// A stylesheet: its rules, one per selector, in order.
struct Sheet(Vec<Rule>);

impl Sheet {
    fn of(css: &str) -> Sheet {
        Sheet(
            rules(css)
                .into_iter()
                .flat_map(|(list, decls)| {
                    selectors(&list).into_iter().map(move |selector| Rule {
                        parts: if selector.contains(['+', '~']) {
                            Vec::new()
                        } else {
                            compounds(&selector)
                                .iter()
                                .map(|c| simple_selectors(c))
                                .collect()
                        },
                        spec: specificity(&selector),
                        selector,
                        decls: decls.clone(),
                    })
                })
                .collect(),
        )
    }

    /// The sheets at `paths`, comments removed, every `@media` block kept.
    fn raw(paths: &[&str]) -> Sheet {
        let css: Vec<String> = paths.iter().map(|p| uncommented(&source(p))).collect();
        Sheet::of(&css.join("\n"))
    }

    /// The sheets at `paths` as window `w` sees them.
    fn at(paths: &[&str], w: Window) -> Sheet {
        let css: Vec<String> = paths
            .iter()
            .map(|p| keep_media(&uncommented(&source(p)), |q| applies(q, w)))
            .collect();
        Sheet::of(&css.join("\n"))
    }

    fn rules_where<'a>(
        &'a self,
        pick: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a Rule> {
        self.0.iter().filter(move |r| pick(&r.selector))
    }

    /// What the cascade gives the last element of `chain` of what `read` takes from the rules that
    /// pick it: `!important` first, then the most specific, then the last; `!important` dropped.
    fn by(&self, chain: &[El], read: impl Fn(&str) -> Option<String>) -> Option<String> {
        let mut best: Option<((bool, Spec), String)> = None;
        for r in &self.0 {
            let Some(v) = read(&r.decls) else { continue };
            let rank = (v.contains("!important"), r.spec);
            if best.as_ref().is_none_or(|(b, _)| rank >= *b) && r.picks(chain) {
                best = Some((rank, v.replace("!important", "").trim().to_string()));
            }
        }
        best.map(|(_, v)| v)
    }

    /// The value the cascade gives the first of `properties` a rule sets.
    fn get(&self, chain: &[El], properties: &[&str]) -> Option<String> {
        self.by(chain, |d| {
            properties
                .iter()
                .rev()
                .find_map(|p| value(d, p))
                .map(String::from)
        })
    }

    /// A side (0 top, 1 right, 2 bottom, 3 left) of `margin` or `padding`.
    fn side(&self, chain: &[El], property: &str, side: usize) -> Option<String> {
        self.by(chain, |d| box_side(d, property, side))
    }

    /// The custom property `name` as the last element of `chain` inherits it.
    fn var(&self, chain: &[El], name: &str) -> Option<String> {
        (1..=chain.len())
            .rev()
            .find_map(|k| self.get(&chain[..k], &[name]))
    }

    /// `v` as a length on the last element of `chain`, `%` of `base`; 0 when unset or `auto`.
    fn len(&self, chain: &[El], v: Option<&str>, base: f64) -> f64 {
        match v {
            None | Some("auto") => 0.0,
            Some(v) => length(v, base, &|n| self.var(chain, n))
                .unwrap_or_else(|| panic!("`{v}` is not a length")),
        }
    }

    fn px(&self, chain: &[El], properties: &[&str], w: Window) -> f64 {
        self.len(chain, self.get(chain, properties).as_deref(), w.width)
    }

    fn side_px(&self, chain: &[El], property: &str, side: usize, w: Window) -> f64 {
        self.len(chain, self.side(chain, property, side).as_deref(), w.width)
    }
}

// ---- values ----------------------------------------------------------------------------------

/// A length in px as a number: `0`, `12px`, `-5.5px`; `None` for anything else.
fn px_of(v: &str) -> Option<f64> {
    let v = v.trim();
    if v == "0" {
        return Some(0.0);
    }
    v.strip_suffix("px")?.trim().parse().ok()
}

/// `v` with every `var(--x[, fallback])` replaced by `(value)`, `vars` giving the values.
fn substitute(v: &str, vars: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut v = v.to_string();
    for _ in 0..32 {
        let Some(at) = v.find("var(") else {
            return Some(v);
        };
        let close = closing(&v, at + 3)?;
        let inner = v[at + 4..close].to_string();
        let (name, fallback) = match inner.split_once(',') {
            Some((n, f)) => (n.trim(), Some(f.trim().to_string())),
            None => (inner.trim(), None),
        };
        let found = vars(name).or(fallback)?;
        v.replace_range(at..=close, &format!("({found})"));
    }
    None
}

/// Where the bracket opened at `open` in `v` closes.
fn closing(v: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    v[open..].char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(open + i)
    })
}

/// A CSS length expression in px: numbers with `px`, `%` (of `base`), `vw`, `vh` (800px tall),
/// `rem`, `em` or none, `+ - * /`, brackets, `calc()`, `min()`, `max()`, `clamp()`; `vars` gives
/// the custom properties. `None` when it cannot be read.
fn length(v: &str, base: f64, vars: &dyn Fn(&str) -> Option<String>) -> Option<f64> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        base: f64,
    }
    impl P<'_> {
        fn peek(&mut self) -> Option<u8> {
            while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
                self.i += 1;
            }
            self.s.get(self.i).copied()
        }
        fn expr(&mut self) -> Option<f64> {
            let mut v = self.term()?;
            loop {
                match self.peek() {
                    Some(b'+') => {
                        self.i += 1;
                        v += self.term()?;
                    }
                    Some(b'-') => {
                        self.i += 1;
                        v -= self.term()?;
                    }
                    _ => return Some(v),
                }
            }
        }
        fn term(&mut self) -> Option<f64> {
            let mut v = self.factor()?;
            loop {
                match self.peek() {
                    Some(b'*') => {
                        self.i += 1;
                        v *= self.factor()?;
                    }
                    Some(b'/') => {
                        self.i += 1;
                        v /= self.factor()?;
                    }
                    _ => return Some(v),
                }
            }
        }
        fn factor(&mut self) -> Option<f64> {
            let c = self.peek()?;
            if c == b'-' {
                self.i += 1;
                return Some(-self.factor()?);
            }
            if c == b'(' {
                self.i += 1;
                let v = self.expr()?;
                (self.peek() == Some(b')')).then_some(())?;
                self.i += 1;
                return Some(v);
            }
            let word = |p: &mut Self, f: fn(u8) -> bool| {
                let start = p.i;
                while p.s.get(p.i).is_some_and(|c| f(*c)) {
                    p.i += 1;
                }
                std::str::from_utf8(&p.s[start..p.i]).ok().map(String::from)
            };
            if c.is_ascii_alphabetic() {
                let name = word(self, |c| c.is_ascii_alphabetic())?;
                (self.s.get(self.i) == Some(&b'(')).then_some(())?;
                self.i += 1;
                let mut a = vec![self.expr()?];
                while self.peek() == Some(b',') {
                    self.i += 1;
                    a.push(self.expr()?);
                }
                (self.peek() == Some(b')')).then_some(())?;
                self.i += 1;
                return match (name.as_str(), a.as_slice()) {
                    ("calc", [x]) => Some(*x),
                    ("min", _) => a.iter().copied().reduce(f64::min),
                    ("max", _) => a.iter().copied().reduce(f64::max),
                    ("clamp", [lo, x, hi]) => Some(x.max(*lo).min(*hi)),
                    _ => None,
                };
            }
            let n: f64 = word(self, |c| c.is_ascii_digit() || c == b'.')?
                .parse()
                .ok()?;
            Some(
                match word(self, |c| c.is_ascii_alphabetic() || c == b'%')?.as_str() {
                    "" | "px" => n,
                    "%" | "vw" => n * self.base / 100.0,
                    "vh" | "dvh" | "svh" => n * 8.0,
                    "rem" | "em" => n * 16.0,
                    _ => return None,
                },
            )
        }
    }
    let text = substitute(v, vars)?;
    let mut p = P {
        s: text.as_bytes(),
        i: 0,
        base,
    };
    let out = p.expr()?;
    (p.peek().is_none()).then_some(out)
}

/// A side of a box property (`padding`/`margin`) from its long form or its shorthand: `side` is
/// 0 top, 1 right, 2 bottom, 3 left. `None` when unset.
fn box_side(d: &str, property: &str, side: usize) -> Option<String> {
    let long = format!("{property}-{}", ["top", "right", "bottom", "left"][side]);
    let mut found = None;
    for (n, v) in declarations(d) {
        if n == long {
            found = Some(v.to_string());
        } else if n == property {
            let parts = compounds(v);
            let pick = match (parts.len(), side) {
                (1, _) | (2..=4, 0) | (2, 2) => 0,
                (2, _) | (3, 1 | 3) | (4, 1) => 1,
                (3 | 4, 2) => 2,
                (4, 3) => 3,
                _ => continue,
            };
            found = parts.get(pick).cloned();
        }
    }
    found
}

/// A rule's declarations as `(property, value)`.
fn declarations(d: &str) -> Vec<(&str, &str)> {
    d.split(';')
        .filter_map(|x| x.split_once(':'))
        .map(|(n, v)| (n.trim(), v.trim()))
        .collect()
}

/// The arguments of the first `name(...)` in `v`, split at its top-level commas.
fn call(v: &str, name: &str) -> Option<Vec<String>> {
    let open = v.find(&format!("{name}("))? + name.len();
    Some(selectors(&v[open + 1..closing(v, open)?]))
}

/// The lengths in px (`px`, `rem`) a value states.
fn lengths_in(v: &str) -> Vec<f64> {
    let (b, mut out, mut i) = (v.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let number =
            b[i].is_ascii_digit() || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit));
        if !number || (i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            i += 1;
        }
        let n: f64 = v[start..i].parse().unwrap_or(0.0);
        if v[i..].starts_with("px") {
            out.push(n);
        } else if v[i..].starts_with("rem") {
            out.push(n * 16.0);
        }
    }
    out
}

/// Whether a mask is a linear gradient that runs down from transparent at the top.
fn fades_in_from_the_top(mask: &str) -> bool {
    let Some(parts) = call(mask, "linear-gradient") else {
        return false;
    };
    let mut stops = parts.iter().map(String::as_str);
    let mut first = stops.next();
    if let Some(d) = first
        && (d.starts_with("to ") || d.ends_with("deg"))
    {
        if !matches!(d, "to bottom" | "180deg") {
            return false;
        }
        first = stops.next();
    }
    first.is_some_and(|s| s.starts_with("transparent"))
}

/// How far from its top a mask turns fully opaque: in its first top-to-bottom linear-gradient
/// layer, the px position of the first stop that is not `transparent` (0 when the first is not).
/// `None` when there is no such layer or that stop has no px position.
fn opaque_from_top(mask: &str) -> Option<f64> {
    for layer in selectors(mask) {
        let Some(parts) = call(&layer, "linear-gradient") else {
            continue;
        };
        let mut stops = parts.as_slice();
        let first = stops.first()?.as_str();
        if first.starts_with("to ") || first.ends_with("deg") || first.ends_with("turn") {
            if !matches!(first, "to bottom" | "180deg") {
                continue;
            }
            stops = &stops[1..];
        }
        let at = stops.iter().position(|s| !s.starts_with("transparent"))?;
        return if at == 0 {
            Some(0.0)
        } else {
            lengths_in(&stops[at]).first().copied()
        };
    }
    None
}

/// The share of colour in a `color-mix(in <space>, <colour> [p%], transparent [q%])`: the colour's
/// percentage, or 100 less transparent's, or 50. `None` when `v` has no such mix.
fn frost_share(v: &str) -> Option<f64> {
    let args = call(v, "color-mix")?;
    let pct = |a: &str| {
        a.split_whitespace()
            .find_map(|p| p.strip_suffix('%').and_then(|n| n.parse::<f64>().ok()))
    };
    let (clear, colour): (Vec<&String>, Vec<&String>) = args
        .iter()
        .skip(1)
        .partition(|a| a.starts_with("transparent"));
    let (clear, colour) = (clear.first()?, colour.first()?);
    Some(
        pct(colour)
            .or_else(|| pct(clear).map(|q| 100.0 - q))
            .unwrap_or(50.0),
    )
}

/// The radius of the `blur(...)` of a filter, in px.
fn blur_px(v: &str) -> Option<f64> {
    length(call(v, "blur")?.first()?, 0.0, &|_| None)
}

/// The `saturate(..)` amounts of a filter (`1.4`, `140%`).
fn saturations(filter: &str) -> Vec<f64> {
    filter
        .match_indices("saturate(")
        .filter_map(|(i, _)| {
            let arg = call(&filter[i..], "saturate")?.first()?.clone();
            match arg.strip_suffix('%') {
                Some(p) => p.parse::<f64>().ok().map(|p| p / 100.0),
                None => arg.parse().ok(),
            }
        })
        .collect()
}

/// The properties a `transition` value names (`all` included).
fn transitioned(t: &str) -> Vec<String> {
    selectors(t)
        .iter()
        .filter_map(|p| p.split_whitespace().next().map(String::from))
        .collect()
}

/// The names of the `@keyframes` of `css`.
fn keyframes(css: &str) -> Vec<String> {
    css.match_indices("@keyframes")
        .filter_map(|(at, k)| {
            let rest = &css[at + k.len()..];
            Some(rest[..rest.find('{')?].trim().to_string())
        })
        .collect()
}

/// Whether `v`, the value of `property`, names a literal colour: `#hex`, `rgb(`, `hsl(` (and their
/// `a` forms), or a named one in a colour property.
fn literal_colour(property: &str, v: &str) -> bool {
    let hex = v.match_indices('#').any(|(i, _)| {
        let n = v[i + 1..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .count();
        let after = v[i + 1 + n..].chars().next().unwrap_or(';');
        matches!(n, 3 | 4 | 6 | 8) && !after.is_alphanumeric() && after != '-'
    });
    let colour_property = [
        "color",
        "background",
        "background-color",
        "border-color",
        "fill",
    ];
    hex || ["rgb(", "rgba(", "hsl(", "hsla("]
        .iter()
        .any(|f| v.contains(f))
        || (colour_property.contains(&property)
            && matches!(v, "white" | "black" | "red" | "blue" | "gray" | "grey"))
}

// ---- the places ------------------------------------------------------------------------------

/// Where `#voice` is: what `<html>` adds to itself (a class, a state) and the attributes `#voice`
/// says there.
type Place = (&'static str, &'static str);
const REST: Place = ("", "");
const OPEN: Place = ("", "[data-open]");
const CURSOR: Place = ("", "[data-place=cursor]");
const PAGE: Place = (PAGE_HTML, "[data-page=voice]");
const EARLY: Place = (".voice-open", "");
const INERT: Place = ("", "[inert]");
const JUMP: Place = ("", "[data-jump]");
/// `<html>` on the chat page, where chat.css's `:root:has(.chat)` holds.
const PAGE_HTML: &str = ":has(.chat):has([data-voice-page]):has(.voice-page)";
const TEXT: &str = "[data-activity=idle][data-mode=text]";
const MIC: &str = "[data-activity=listening][data-mode=mic]";

/// `#voice` in `place` and `mode`, as a chain from `<html>`.
fn voice_in((html, attrs): (&str, &str), mode: &str) -> String {
    format!("html{html} body div.voice#voice{mode}{attrs}")
}

fn voice(place: (&str, &str)) -> String {
    voice_in(place, TEXT)
}

/// The AI button in `place`, in `state` (`:hover`): in the bar's slot at rest, else in `#voice`.
fn button(place: (&str, &str), state: &str) -> Vec<El> {
    let at = if place == REST {
        "html body header.bar span.voice-slot".to_string()
    } else {
        voice(place)
    };
    path(&format!("{at} a.voice-button#voice-button{state}"))
}

/// A composer as task 403 measures it: `#voice`, the boxes round the field's box (outermost first,
/// down to the bottom chat's `.voice-chat` or the page's day at [`Composer::section`]), the box,
/// its textarea, and the list of messages above it.
struct Composer {
    what: &'static str,
    page: bool,
    voice: Vec<El>,
    outside: Vec<El>,
    field: Vec<El>,
    text: Vec<El>,
    list: Vec<El>,
}

impl Composer {
    /// The bottom chat's composer or the chat page's, in text mode or in mic mode (voice.js marks
    /// the form `data-mic` and hides the field: the bottom chat's textarea, the page's box).
    fn of(page: bool, mic: bool) -> Composer {
        let mode = if mic { MIC } else { TEXT };
        let (form, hidden) = if mic {
            ("[data-mic]", "[hidden]")
        } else {
            ("", "")
        };
        let (what, voice, outside, field, text, list) = if page {
            let day = format!(
                "html{PAGE_HTML} body div.page main#main:has(.chat):has(.voice-page) div.chat \
                 section.voice-page.chat-day[data-voice-page]"
            );
            (
                "the chat page",
                voice_in(PAGE, mode),
                format!("{day} form.voice-page-send.voice-dock{form}"),
                format!("div.field:first-child{hidden}"),
                "textarea.control#text[name=text]".to_string(),
                format!("{day} ol.voice-list.voice-log"),
            )
        } else {
            let voice = voice_in(OPEN, mode);
            let core = format!("{voice} section.voice-chat#voice-chat div.voice-core");
            (
                "the bottom chat",
                voice,
                format!("{core} div.voice-dock"),
                format!("form.voice-compose{form}"),
                format!("textarea.control#voice-text{hidden}"),
                format!("{core} ol.voice-list"),
            )
        };
        let field = format!("{outside} {field}");
        Composer {
            what,
            page,
            voice: path(&voice),
            text: path(&format!("{field} {text}")),
            field: path(&field),
            outside: path(&outside),
            list: path(&list),
        }
    }

    /// How many elements of the chains reach the section (`.voice-chat`, the page's day).
    fn section(&self) -> usize {
        if self.page { 6 } else { 4 }
    }

    /// The list's last message.
    fn last(&self) -> Vec<El> {
        let mut last = self.list.clone();
        last.push(El::of("li.voice-bubble.user:last-child"));
        last
    }
}

/// Where a composer's parts are in a window, in px from its right, bottom or left edge.
#[derive(Debug)]
struct Geo {
    /// The field's box: its outer right, bottom and left edges, its border, its one-line height.
    right: f64,
    bottom: f64,
    left: f64,
    border: f64,
    line: f64,
    /// Where the text stops: the box's and the textarea's right border and padding in.
    text_end: f64,
    /// The button: `#voice`'s right and bottom, `.voice-button`'s width and height.
    button: [f64; 4],
    /// The list's content edges: where the user's bubbles end, the agent's start, the list ends.
    user_right: f64,
    agent_left: f64,
    list_bottom: f64,
}

/// The geometry of composer `c` in `css` (a [`Sheet::at`] of [`ALL`]) in window `w`. The bottom
/// chat is centred (`.voice-chat`'s width); the chat page's day is the middle cell of chat.css's
/// grid (beside the days and the ticks over 900px), its section centred in it, at most
/// `max-width` wide, the form stuck at the window's bottom.
fn geometry(css: &Sheet, c: &Composer, w: Window) -> Geo {
    let side = |chain: &[El], p: &str, s: usize| css.side_px(chain, p, s, w);
    let n = c.section();
    let section = &c.outside[..n];
    let (mut right, mut left, mut bottom) = if c.page {
        let var = |name: &str| {
            css.len(
                &c.outside[..1],
                Some(format!("var({name})").as_str()),
                w.width,
            )
        };
        let (before, after) = if w.width > 900.0 {
            (var("--chat-days-w"), var("--chat-index-w"))
        } else {
            (0.0, 0.0)
        };
        let cell = w.width - before - after;
        let column = match css.get(section, &["max-width"]).as_deref() {
            None | Some("none") => cell,
            Some(m) => css.len(section, Some(m), cell).min(cell),
        };
        (
            after + (cell - column) / 2.0,
            before + (cell - column) / 2.0,
            0.0,
        )
    } else {
        let gutter = (w.width - css.px(section, &["width"], w)) / 2.0;
        (gutter, gutter, css.px(section, &["bottom"], w))
    };
    right += side(section, "padding", 1);
    left += side(section, "padding", 3);
    bottom += side(section, "padding", 2);
    // the margins and paddings of the boxes after the section, down `chain`
    let inset = |chain: &[El], s: usize| -> f64 {
        (n + 1..=chain.len())
            .map(|k| side(&chain[..k], "margin", s) + side(&chain[..k], "padding", s))
            .sum()
    };
    let (user_right, agent_left) = (right + inset(&c.list, 1), left + inset(&c.list, 3));
    let list_bottom = bottom + inset(&c.list, 2);
    let pinned: f64 = (n + 1..=c.outside.len())
        .map(|k| css.px(&c.outside[..k], &["bottom"], w))
        .sum();
    // how far the absolute boxes after the section are set in from its sides (task 446, R2: the
    // band may be set in by `left`/`right` rather than reach the list's whole width)
    let offset = |p: &str| -> f64 {
        (n + 1..=c.outside.len())
            .filter(|&k| {
                matches!(
                    css.get(&c.outside[..k], &["position"]).as_deref(),
                    Some("absolute" | "fixed")
                )
            })
            .map(|k| css.px(&c.outside[..k], &[p], w))
            .sum()
    };
    let f = &c.field;
    right += inset(&c.outside, 1) + offset("right") + side(f, "margin", 1);
    left += inset(&c.outside, 3) + offset("left") + side(f, "margin", 3);
    bottom += inset(&c.outside, 2) + pinned + side(f, "margin", 2);
    let border = border_px(css, f, w);
    let line =
        (2.0 * border + side(f, "padding", 0) + side(f, "padding", 2) + one_line(css, &c.text, w))
            .max(css.px(f, &["min-height"], w));
    let text_end = right
        + border
        + side(f, "padding", 1)
        + border_px(css, &c.text, w)
        + side(&c.text, "padding", 1);
    let mut b = c.voice.clone();
    b.push(El::of("a.voice-button#voice-button"));
    Geo {
        right,
        bottom,
        left,
        border,
        line,
        text_end,
        button: [
            css.px(&c.voice, &["right"], w),
            css.px(&c.voice, &["bottom"], w),
            css.px(&b, &["width"], w),
            css.px(&b, &["height"], w),
        ],
        user_right,
        agent_left,
        list_bottom,
    }
}

/// The height of a `rows=1` textarea sized to its content (`box-sizing:border-box`): the larger
/// of its `min-height` and its padding, line and border; its font the cascade's, else the body's
/// 15px/1.55 (base.css).
fn one_line(css: &Sheet, text: &[El], w: Window) -> f64 {
    let (mut size, mut line) = (15.0, "1.55".to_string());
    if let Some(font) = css.get(text, &["font"])
        && let Some((s, l)) = font.split_whitespace().find_map(|t| t.split_once('/'))
    {
        size = css.len(text, Some(s), w.width);
        line = l.to_string();
    }
    if let Some(s) = css.get(text, &["font-size"]) {
        size = css.len(text, Some(s.as_str()), size);
    }
    if let Some(l) = css.get(text, &["line-height"]) {
        line = l;
    }
    let line = match line.parse::<f64>() {
        Ok(k) => k * size,
        Err(_) if line == "normal" => 1.2 * size,
        Err(_) => css.len(text, Some(line.as_str()), size),
    };
    let pad = |s| css.side_px(text, "padding", s, w);
    (pad(0) + pad(2) + line + 2.0 * border_px(css, text, w)).max(css.px(text, &["min-height"], w))
}

/// The width of the border of the chain's last element in px (0 for `0`, `none` or none).
fn border_px(css: &Sheet, chain: &[El], w: Window) -> f64 {
    css.get(chain, &["border", "border-width"])
        .and_then(|b| {
            b.split_whitespace().find_map(|t| match t {
                "0" | "none" => Some(0.0),
                t => length(t, w.width, &|n| css.var(chain, n)),
            })
        })
        .unwrap_or(0.0)
}

/// Whether the chain's last element draws a border: some width, not `transparent`.
fn draws_border(css: &Sheet, chain: &[El], w: Window) -> bool {
    border_px(css, chain, w) > 0.0
        && !css
            .get(chain, &["border", "border-color"])
            .is_some_and(|c| c.contains("transparent") && !c.contains("color-mix"))
}

/// Whether the chain's last element paints a background.
fn paints(css: &Sheet, chain: &[El]) -> bool {
    css.get(chain, &BG).is_some_and(|v| {
        !matches!(
            v.as_str(),
            "transparent" | "none" | "0" | "unset" | "initial"
        )
    })
}

// ---- the button in the bar and on the page -----------------------------------------------------

/// R58: at rest the button is an element of the bar's row, in its slot after Search (not fixed or
/// absolute, the button in it static or relative), and the bar keeps no reserve on its right for
/// a fixed button; no rule under the open chat (`data-open`, the early `voice-open`) moves the bar
/// or Search. R53a: what the open chat changes on the slot the early `voice-open` changes the
/// same, with no slide. Task 358, R17: while the chat is open, and in the early state, the slot
/// collapses and Search takes its place at the bar's end; at rest it keeps the button's room. At
/// 1280px and 390px.
#[test]
fn the_resting_button_sits_in_the_bars_row() {
    let mut wrong = Vec::new();
    let bar = path("html body header.bar");
    let slot = |html: &str, attrs: &str| {
        path(&format!(
            "html{html} body header.bar span.voice-slot{attrs}"
        ))
    };
    for w in [WIDE, PHONE] {
        let (css, at) = (Sheet::at(&ALL, w), w.name());
        let p = css.get(&slot("", ""), &["position"]);
        let ok = !matches!(p.as_deref(), Some("fixed" | "absolute"));
        check!(wrong, ok, "{at}: the slot is position {p:?}");
        let p = css.get(&button(REST, ""), &["position"]);
        let ok = matches!(p.as_deref(), Some("static" | "relative"));
        check!(wrong, ok, "{at}: the resting button is position {p:?}");
        let (r, l) = (css.side(&bar, "padding", 1), css.side(&bar, "padding", 3));
        check!(
            wrong,
            r == l,
            "{at}: the bar's padding is {r:?} right, {l:?} left"
        );
        let gap = css
            .get(&bar, &["column-gap", "gap"])
            .map(|g| g.split_whitespace().last().unwrap_or("0").to_string());
        let gap = css.len(&bar, gap.as_deref(), w.width);
        let room = |chain: &[El]| match css.get(chain, &["display"]).as_deref() {
            Some("none") => 0.0,
            _ => {
                gap + css.px(chain, &["width"], w)
                    + css.side_px(chain, "margin", 1, w)
                    + css.side_px(chain, "margin", 3, w)
            }
        };
        for (state, chain) in [
            ("the open chat", slot("", "[data-open]")),
            ("the early .voice-open", slot(".voice-open", "")),
        ] {
            let r = room(&chain);
            check!(
                wrong,
                r.abs() <= 0.5,
                "{at}, {state}: Search ends {r}px before the bar's end"
            );
        }
        let r = room(&slot("", ""));
        check!(
            wrong,
            r >= 24.0,
            "{at}, at rest: the slot takes {r}px, not the button's room"
        );
    }
    let all = Sheet::raw(&[VOICE, "ui/frame.css", "ui/search.css"]);
    let props = "padding-right padding-inline-end margin-right margin-inline-end transform translate \
                 width min-width flex-basis margin-left padding-left display";
    for r in all.rules_where(|s| s.contains("data-open") || s.contains("voice-open")) {
        let s = &r.selector;
        let Some(target) = [".bar", ".search-btn", ".voice-slot"]
            .into_iter()
            .find(|t| s.ends_with(*t))
        else {
            continue;
        };
        for p in props.split_whitespace() {
            let Some(v) = value(&r.decls, p) else {
                continue;
            };
            check!(
                wrong,
                target == ".voice-slot",
                "`{s}` moves the bar when the chat opens: {p}:{v}"
            );
            let early = all
                .rules_where(|e| e.ends_with(target) && e.contains("voice-open"))
                .any(|e| value(&e.decls, p) == Some(v));
            check!(
                wrong,
                early,
                "`{s}` {p}:{v} with the chat open, not under the early `voice-open`"
            );
            let slides = all.rules_where(|e| e.ends_with(target)).any(|e| {
                value(&e.decls, "transition")
                    .is_some_and(|t| transitioned(t).iter().any(|n| n == "all" || n == p))
            });
            check!(
                wrong,
                !slides,
                "{target} slides its {p} when the chat opens"
            );
        }
    }
    report(wrong);
}

/// R15 (round 2): round the resting button the pie fans out below the bar (each dot's top, from
/// `#voice`'s, the pie's and its own, is under the bar's height). R20: at Q's pie the button is
/// the pie's centre, at the mouse (`--voice-x`, `--voice-y`). R3, R19: in the open chat and on
/// the chat page `#voice` is pinned by its bottom and its right, not hung from the top. R53: in
/// the open chat its bottom and right are fixed lengths in every window, no rule moves it with the
/// chat's state (`data-expanded`, `:has(`), and the early restore's `.voice-open` gives it the
/// open chat's place, size, stacking and look from the first paint, with no transition.
#[test]
fn the_button_is_pinned_in_each_place() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    let bar = css.len(&path("html"), Some("var(--bar-h)"), WIDE.width);
    let rest = voice(REST);
    let top = |at: &str| css.px(&path(at), &["top"], WIDE);
    for f in ["chat", "talk", "open"] {
        let pie = format!("{rest} div.voice-pie[data-place=top]");
        let y = top(&rest)
            + top(&pie)
            + top(&format!("{pie} button.voice-dot[data-voice-feature={f}]"));
        check!(
            wrong,
            y >= bar,
            "the {f} dot's top is {y}px down, inside the {bar}px bar"
        );
    }
    let cursor = path(&voice(CURSOR));
    let placed: String = ["left", "top", "translate", "transform"]
        .iter()
        .filter_map(|p| css.get(&cursor, &[*p]))
        .collect();
    check!(
        wrong,
        placed.contains("--voice-x") && placed.contains("--voice-y"),
        "at Q's pie the button is not at the mouse: {placed}"
    );
    for (what, place) in [("the open chat", OPEN), ("the chat page", PAGE)] {
        let v = path(&voice(place));
        let get = |p: &str| css.get(&v, &[p]);
        let ok = get("bottom").is_some_and(|b| b != "auto");
        check!(wrong, ok, "{what}: #voice is not pinned by its bottom");
        let ok = get("right").is_some_and(|r| r != "auto");
        check!(wrong, ok, "{what}: #voice is not placed from the right");
        let t = get("top");
        check!(
            wrong,
            t.as_deref()
                .is_none_or(|t| t == "auto" || t.contains("100%")),
            "{what}: #voice hangs from the top: {t:?}"
        );
    }
    for w in WINDOWS {
        let css = Sheet::at(&ALL, w);
        let v = path(&voice(OPEN));
        for p in ["bottom", "right"] {
            let raw = css.get(&v, &[p]).unwrap_or_default();
            let fixed = length(&raw, w.width, &|n| css.var(&v, n)).is_some();
            check!(
                wrong,
                fixed,
                "{}: the open button's {p} `{raw}` is not a fixed length",
                w.name()
            );
        }
    }
    for r in
        Sheet::raw(&[VOICE]).rules_where(|s| s.contains("data-expanded") || s.contains(":has("))
    {
        if !r
            .last()
            .iter()
            .any(|x| x == ".voice" || x == ".voice-button")
        {
            continue;
        }
        for p in POSITION.iter().chain(&[
            "margin",
            "margin-top",
            "margin-bottom",
            "margin-right",
            "position",
        ]) {
            check!(
                wrong,
                value(&r.decls, p).is_none(),
                "`{}` moves the open button with the chat ({p})",
                r.selector
            );
        }
    }
    let (early, open) = (path(&voice(EARLY)), path(&voice(OPEN)));
    for p in ["top", "bottom", "right", "left", "--voice-size", "z-index"] {
        let (e, o) = (css.get(&early, &[p]), css.get(&open, &[p]));
        check!(
            wrong,
            e == o,
            "#voice's {p}: {e:?} early, {o:?} in the open chat"
        );
    }
    for p in ["background", "border-radius", "color", "font-size"] {
        let (e, o) = (
            css.get(&button(EARLY, ""), &[p]),
            css.get(&button(OPEN, ""), &[p]),
        );
        check!(
            wrong,
            e == o,
            "the button's {p}: {e:?} early, {o:?} in the open chat"
        );
    }
    for chain in [early, button(EARLY, "")] {
        let t = css.get(&chain, &["transition"]);
        let ok = t.as_deref().is_none_or(|t| t == "none");
        check!(wrong, ok, "the early state transitions: {t:?}");
    }
    report(wrong);
}

/// R42, task 403 R2: the AI button is one of iter's buttons at rest in the bar and at Q's pie:
/// `.button`'s background, border and corner (at rest Search's corner too, never a circle), a muted
/// icon, no accent fill. Task 403, R5: hovered there its colour and border turn accent over
/// `.button:hover`'s fill. In the field (the open chat, the chat page, the early restore) task
/// 446's R1 holds instead ([`the_button_in_the_field_has_no_border_or_fill`]): `.button`'s corner,
/// a muted icon, no accent fill. Everywhere but at Q's pie the keyboard's focus draws a 2px accent
/// line on its edge. R26, R42: at rest it is as tall as Search and never smaller than the site's
/// mark, with a hit area of 32px or more and a finger's `--touch` on a coarse pointer; at Q's pie
/// it is 48px, its size transitioned with motion; in the open chat and on the chat page it is
/// about 32px, centred on the field's line.
#[test]
fn the_button_is_one_of_iters_buttons() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    let plain = path("html body a.button");
    let hovered = path("html body a.button:hover");
    let search = path("html body header.bar button.search-btn");
    for (what, place) in [
        ("at rest", REST),
        ("in the open chat", OPEN),
        ("on the chat page", PAGE),
        ("at Q's pie", CURSOR),
        ("in the early restore", EARLY),
    ] {
        let b = button(place, "");
        let in_field = [OPEN, PAGE, EARLY].contains(&place);
        let kept: &[&[&str]] = if in_field {
            &[&["border-radius"]]
        } else {
            &[&BG[..], &["border"], &["border-radius"]]
        };
        for ps in kept {
            let (got, want) = (css.get(&b, ps), css.get(&plain, ps));
            let ok = got == want;
            check!(wrong, ok, "{what}: {ps:?} {got:?}, not .button's {want:?}");
        }
        let colour = css.get(&b, &["color"]);
        let ok = colour.as_deref() == Some("var(--muted)") || colour == css.get(&plain, &["color"]);
        check!(wrong, ok, "{what}: colour {colour:?}");
        for p in ["background", "background-color", "border-color", "color"] {
            let v = css.get(&b, &[p]).unwrap_or_default();
            let ok = !v.contains("--accent") && !v.contains("--on-accent");
            check!(wrong, ok, "{what}: {p}:{v}, an accent button");
        }
        let h = button(place, ":hover");
        let (colour, border) = (
            css.get(&h, &["color"]),
            css.get(&h, &["border", "border-color"]),
        );
        let ok = colour.as_deref() == Some("var(--accent)");
        check!(wrong, ok, "{what}, hovered: colour {colour:?}");
        if !in_field {
            check!(
                wrong,
                border
                    .as_deref()
                    .is_some_and(|b| b.contains("var(--accent)")),
                "{what}, hovered: border {border:?}"
            );
            let (fill, want) = (css.get(&h, &BG), css.get(&hovered, &BG));
            check!(
                wrong,
                fill == want,
                "{what}, hovered: background {fill:?}, not .button:hover's {want:?}"
            );
        }
        if place != CURSOR && place != EARLY {
            let f = button(place, ":focus-visible:focus");
            let o = css.get(&f, &["outline"]).unwrap_or_default();
            let ok = o.contains("2px") && o.contains("solid") && o.contains("var(--accent)");
            check!(wrong, ok, "{what}, focused: outline {o}");
            let offset = css.get(&f, &["outline-offset"]);
            let ok = offset.as_deref().and_then(px_of) == Some(-2.0);
            check!(wrong, ok, "{what}, focused: outline-offset {offset:?}");
        }
    }
    let r = css.get(&button(REST, ""), &["border-radius"]);
    let ok = r == css.get(&search, &["border-radius"]) && r.as_deref() != Some("50%");
    check!(wrong, ok, "at rest: border-radius {r:?}, not Search's");
    let size = |b: &[El]| {
        let k = css
            .get(b, &["scale"])
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(1.0);
        (
            css.px(b, &["width"], WIDE) * k,
            css.px(b, &["height"], WIDE) * k,
        )
    };
    let (w, h) = size(&button(REST, ""));
    let tall = css.px(&search, &["height", "min-height"], WIDE);
    let mark = css.px(
        &path("html body header.bar a.brand svg.mark"),
        &["width"],
        WIDE,
    );
    check!(
        wrong,
        (h - tall).abs() <= 0.5 && w.min(h) >= mark - 0.5,
        "at rest: {w} x {h}px, Search {tall}px tall, the mark {mark}px"
    );
    let reach = Sheet::at(&[VOICE], WIDE)
        .rules_where(|s| s == ".voice-button::before")
        .filter_map(|r| value(&r.decls, "inset").map(String::from))
        .last()
        .map_or(0.0, |i| {
            -i.split_whitespace().filter_map(px_of).fold(0.0, f64::min)
        });
    check!(
        wrong,
        w.min(h) + 2.0 * reach >= 32.0,
        "at rest the hit area is {}px across",
        w.min(h) + 2.0 * reach
    );
    let coarse = media(&uncommented(&source(VOICE)), "pointer:coarse").join("\n");
    let touch = Sheet::of(&coarse)
        .0
        .iter()
        .any(|r| r.selector.contains("voice-button") && r.decls.contains("--touch"));
    check!(
        wrong,
        touch,
        "no coarse-pointer rule gives the button --touch"
    );
    let (w, h) = size(&button(CURSOR, ""));
    let ok = (w - 48.0).abs() < 0.5 && (h - 48.0).abs() < 0.5;
    check!(wrong, ok, "at Q's pie: {w} x {h}px, not 48px");
    let t = css
        .get(&button(OPEN, ""), &["transition"])
        .unwrap_or_default();
    let grows = transitioned(&t).iter().any(|p| {
        matches!(
            p.as_str(),
            "width" | "height" | "scale" | "transform" | "all"
        )
    });
    check!(
        wrong,
        grows,
        "the button's size does not move with motion: {t}"
    );
    for place in [OPEN, PAGE] {
        let (w, h) = size(&button(place, ""));
        let ok = (28.0..=34.0).contains(&w) && (28.0..=34.0).contains(&h);
        check!(wrong, ok, "{place:?}: {w} x {h}px, not about 32px");
    }
    report(wrong);
}

/// R37, R47: the button has no ring, shadow or halo in any state or place: outside forced colours
/// no rule for it (or its `::before`/`::after`) sets a `box-shadow`, or an `outline` but on
/// `:focus-visible`; its pseudo-elements paint no border or background; a rule for an activity
/// (`data-activity`) gives it no border, outline or animation; and no animation of it runs a
/// `@keyframes` that changes `box-shadow`.
#[test]
fn the_button_has_no_ring_shadow_or_halo() {
    let css = without_media(&uncommented(&source(VOICE)), "forced-colors");
    let shadowed: Vec<String> = keyframes(&css)
        .into_iter()
        .filter(|k| {
            let body = &css[css.find(&format!("@keyframes {k}")).unwrap_or(0)..];
            body[..body.find("}}").map_or(body.len(), |e| e + 2)].contains("box-shadow")
        })
        .collect();
    let mut wrong = Vec::new();
    for r in &Sheet::of(&css).0 {
        if !r.last().iter().any(|x| x == ".voice-button") {
            continue;
        }
        let pseudo = r.last().iter().any(|x| x == "::before" || x == "::after");
        let activity = r.selector.contains("data-activity");
        for (p, v) in declarations(&r.decls) {
            let off = matches!(v, "none" | "0" | "transparent");
            let ring = match p {
                "box-shadow" => v != "none",
                "outline" => !off && (activity || !r.selector.contains(":focus-visible")),
                "border" | "border-color" => !off && (pseudo || activity),
                "background" | "background-color" => !off && pseudo,
                "animation" | "animation-name" => {
                    activity || shadowed.iter().any(|k| v.split([' ', ',']).any(|w| w == k))
                }
                _ => false,
            };
            check!(wrong, !ring, "`{}`: {p}:{v}", r.selector);
        }
    }
    report(wrong);
}

/// Task 403, R4: the button shows one icon of [`ICONS`], by the mode alone, hovered or focused the
/// same (no icon rule names `:hover` or `:focus`): at rest in the bar the AI's, whatever the
/// activity or the draft (R64's play on hover went); in the open chat and on the chat page, mic
/// mode (listening, thinking, talking, ingesting) the stop, text mode (idle, paused) send with a
/// draft and the mic without (task 358, R25). Task 422, R2: while only listen's closing ingest runs
/// (`data-mode="ingest"`) the mic. Task 403, R3: the icons never move: no rule for the button, its
/// icons or an activity animates, no rule is left for 351's wave, every `@keyframes` is used.
#[test]
fn the_button_shows_the_icon_of_its_mode() {
    let css = Sheet::at(&[VOICE], WIDE);
    let mut wrong = Vec::new();
    let mut check = |at: String, want: &str| {
        let shown: Vec<&str> = ICONS
            .into_iter()
            .filter(|icon| {
                let c = path(&format!("{at} span.voice-icon[data-voice-icon={icon}]"));
                css.get(&c, &["display"]).as_deref() != Some("none")
                    && css.get(&c, &["visibility"]).as_deref() != Some("hidden")
                    && css
                        .get(&c, &["opacity"])
                        .and_then(|o| o.trim_end_matches('%').parse::<f64>().ok())
                        .is_none_or(|o| o > 0.0)
            })
            .collect();
        if shown != [want] {
            wrong.push(format!("{at}: shows {shown:?}, not {want}"));
        }
    };
    for (activity, mode) in [
        ("idle", "text"),
        ("paused", "text"),
        ("listening", "mic"),
        ("thinking", "mic"),
        ("talking", "mic"),
        ("ingesting", "mic"),
        ("ingesting", "ingest"),
    ] {
        for draft in ["", "[data-draft]"] {
            for hover in ["", ":hover:focus-visible:focus"] {
                let state = format!("[data-activity={activity}][data-mode={mode}]{draft}");
                check(
                    format!("html body header.bar span.voice-slot{state} a.voice-button{hover}"),
                    "ai",
                );
                if !draft.is_empty() && mode != "text" {
                    continue;
                }
                let want = match (mode, draft.is_empty()) {
                    ("mic", _) => "stop",
                    ("text", false) => "send",
                    _ => "mic",
                };
                for place in ["[data-open]", "[data-page=voice]"] {
                    check(
                        format!("html body div.voice#voice{state}{place} a.voice-button{hover}"),
                        want,
                    );
                }
            }
        }
    }
    let raw = Sheet::raw(&[VOICE]);
    let wave = |r: &Rule| {
        r.parts.iter().flatten().any(|x| {
            matches!(
                x.as_str(),
                ".wave" | ".stub" | ".w1" | ".w2" | ".w3" | ".w4" | ".w5" | ".w6"
            )
        })
    };
    let (defined, mut used) = (keyframes(&uncommented(&source(VOICE))), Vec::new());
    for r in &raw.0 {
        let s = &r.selector;
        let icon = r
            .last()
            .iter()
            .any(|x| x.starts_with("[data-voice-icon") || x == ".voice-icon");
        let ok = !(icon && (s.contains(":hover") || s.contains(":focus")));
        check!(wrong, ok, "`{s}`: hover or focus swaps the icon");
        let animation = value(&r.decls, "animation").or(value(&r.decls, "animation-name"));
        let names = ["voice-icon", "voice-button", "data-activity"]
            .iter()
            .any(|n| s.contains(n))
            || wave(r);
        let ok = !names || animation.is_none_or(|a| a == "none");
        check!(wrong, ok, "`{s}` animates: {animation:?}");
        check!(wrong, !wave(r), "`{s}`: a rule for the retired wave");
        used.extend(
            defined
                .iter()
                .filter(|k| animation.is_some_and(|a| a.split([' ', ',']).any(|w| w == k.as_str())))
                .cloned(),
        );
    }
    for k in defined.iter().filter(|k| !used.contains(k)) {
        wrong.push(format!("@keyframes {k} is used by no rule"));
    }
    report(wrong);
}

/// R44: at rest the button stacks with the bar (its z-index no higher than the bar's, under a
/// pop-up's 30), under a pop-up (`#voice[inert]`) too; in the open chat, at Q's pie and on the
/// chat page over the toasts (40). R25: under a pop-up the chat is not shown. R52: with the search
/// palette open (`.palette-open` on `<html>`) the open chat is not shown, and the palette covers
/// the button at rest and with the chat open (not drawn, or stacked below it).
#[test]
fn the_button_and_the_chat_stack_in_their_place() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    // a layer is base.css's `var(--z-*)` (task 176): read through to its number
    let z = |chain: Vec<El>| {
        let z = css.get(&chain, &["z-index"])?;
        let z = match z.strip_prefix("var(").and_then(|r| r.strip_suffix(')')) {
            Some(name) => css.var(&chain, name)?,
            None => z,
        };
        z.parse::<i32>().ok()
    };
    let bar = z(path("html body header.bar")).expect(".bar has a z-index");
    let palette = z(path("html.palette-open body div.palette")).expect(".palette has a z-index");
    let at = |place: (&str, &str)| z(path(&voice(place)));
    for (place, ok, what) in [
        (
            REST,
            at(REST).is_some_and(|r| r <= bar && r < 30),
            "with the bar, under a pop-up",
        ),
        (INERT, at(INERT).is_some_and(|r| r < 30), "under a pop-up"),
        (OPEN, at(OPEN).is_some_and(|z| z > 40), "over the toasts"),
        (
            CURSOR,
            at(CURSOR).is_some_and(|z| z > 40),
            "over the toasts",
        ),
        (PAGE, at(PAGE).is_some_and(|z| z > 40), "over the toasts"),
    ] {
        check!(
            wrong,
            ok,
            "{place:?}: #voice is z-index {:?}, not {what}",
            at(place)
        );
    }
    let hidden = |chain: &[El]| {
        css.get(chain, &["display"]).as_deref() == Some("none")
            || css.get(chain, &["visibility"]).as_deref() == Some("hidden")
    };
    let chat_shown = |place: (&str, &str)| {
        let v = voice(place);
        !hidden(&path(&v)) && !hidden(&path(&format!("{v} section.voice-chat#voice-chat")))
    };
    check!(wrong, chat_shown(OPEN), "the open chat is not shown");
    check!(wrong, !chat_shown(INERT), "the chat shows under a pop-up");
    let ok = !chat_shown((".palette-open", "[data-open]"));
    check!(wrong, ok, "the chat shows with the palette open");
    for place in [(".palette-open", ""), (".palette-open", "[data-open]")] {
        let covered = hidden(&path(&voice(place))) || at(place).is_none_or(|z| z < palette);
        check!(
            wrong,
            covered,
            "{place:?}: #voice is z-index {:?}, over the palette ({palette})",
            at(place)
        );
    }
    report(wrong);
}

/// R43: the waiting badge is a small accent dot at the button's top right corner, over its edge:
/// `var(--accent)`, round, as wide as tall and 10px at most, `position:absolute` by `top` and
/// `right` within -6px to 2px of the corner, not by `left`.
#[test]
fn the_waiting_badge_is_a_small_accent_dot() {
    let css = Sheet::at(&ALL, WIDE);
    let mut badge = button(REST, "");
    badge.push(El::of("span.voice-badge"));
    let get = |p: &str| css.get(&badge, &[p]);
    let px = |p: &str| get(p).and_then(|v| px_of(&v));
    let corner = |p: &str| px(p).is_some_and(|v| (-6.0..=2.0).contains(&v));
    let (w, h) = (px("width"), px("height"));
    let mut wrong = Vec::new();
    for (ok, what) in [
        (
            get("background").as_deref() == Some("var(--accent)"),
            "an accent fill",
        ),
        (
            w.is_some_and(|w| w <= 10.0) && w == h,
            "a square of 10px at most",
        ),
        (
            matches!(
                get("border-radius").as_deref(),
                Some("50%" | "var(--r-pill)")
            ),
            "round",
        ),
        (
            get("position").as_deref() == Some("absolute"),
            "position:absolute",
        ),
        (corner("top") && corner("right"), "at the top right corner"),
        (
            get("left").is_none_or(|l| l == "auto"),
            "not pinned by left",
        ),
    ] {
        check!(wrong, ok, "the badge is not {what}");
    }
    report(wrong);
}

// ---- the chat --------------------------------------------------------------------------------

/// R4: the chat is fixed at the bottom, centred (`left:50%` and a `-50%` translation, or equal
/// `left` and `right`), never reaching the top, and draws no rectangle (no border, no box shadow
/// on it or its pseudo-elements); the agent's bubbles sit on the left, the user's on the right.
/// R6: scrolled back (`data-expanded`) it takes half the page (R18's fade at the top of its history
/// is gone since task 504: see [`nothing_is_drawn_above_the_expanded_history`]). R35: no scroller
/// ends its content where it cannot scroll
/// (`align-content:end`, or `justify-content:end` in a column, without `safe`).
#[test]
fn the_chat_sits_at_the_bottom_centred() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    let open = voice(OPEN);
    let chat = path(&format!("{open} section.voice-chat#voice-chat"));
    let get = |chain: &[El], p: &str| css.get(chain, &[p]);
    let ok = get(&chat, "position").as_deref() == Some("fixed");
    check!(wrong, ok, "the chat is not fixed");
    let ok = get(&chat, "bottom").is_some_and(|b| b != "auto");
    check!(wrong, ok, "the chat is not pinned by its bottom");
    let top = get(&chat, "top");
    let ok = get(&chat, "inset").is_none() && !matches!(top.as_deref(), Some("0" | "0px"));
    check!(wrong, ok, "the chat reaches the top");
    let (left, right) = (get(&chat, "left"), get(&chat, "right"));
    let moved = css
        .get(&chat, &["transform", "translate"])
        .is_some_and(|t| t.contains("-50%"));
    let centred = (left.as_deref() == Some("50%") && moved) || (left.is_some() && left == right);
    check!(
        wrong,
        centred,
        "the chat is not centred: left {left:?}, right {right:?}"
    );
    let border = get(&chat, "border");
    let ok = matches!(border.as_deref(), None | Some("0" | "none"));
    check!(wrong, ok, "the chat has a border: {border:?}");
    let raw = Sheet::raw(&[VOICE]);
    for r in raw.rules_where(|s| {
        matches!(
            s,
            ".voice-chat" | ".voice-chat::before" | ".voice-chat::after"
        )
    }) {
        let shadow = value(&r.decls, "box-shadow");
        check!(
            wrong,
            matches!(shadow, None | Some("none")),
            "`{}` draws a shadow",
            r.selector
        );
    }
    let list = format!("{open} section.voice-chat div.voice-core ol.voice-list");
    for (who, want) in [("iter", "start"), ("user", "end")] {
        let b = path(&format!("{list} li.voice-bubble.{who}"));
        let align = get(&b, "justify-self").or(get(&b, "align-self"));
        let side = match (
            align.as_deref(),
            get(&b, "margin-left"),
            get(&b, "margin-right"),
        ) {
            (Some("start" | "flex-start" | "left"), ..) => "start",
            (Some("end" | "flex-end" | "right"), ..) => "end",
            (_, _, Some(m)) if m == "auto" => "start",
            (_, Some(m), _) if m == "auto" => "end",
            _ => "nowhere",
        };
        check!(
            wrong,
            side == want,
            "the {who} bubble sits at the {side}, not the {want}"
        );
    }
    let expanded = format!("{open} section.voice-chat#voice-chat[data-expanded]");
    let half = ["height", "max-height"].iter().any(|p| {
        get(&path(&expanded), p).is_some_and(|v| v.contains("50vh") || v.contains("50dvh"))
    });
    check!(
        wrong,
        half,
        "scrolled back the chat does not take half the page"
    );
    let class = |r: &Rule| r.last().iter().find(|x| x.starts_with('.')).cloned();
    let scrollers: Vec<String> = raw
        .0
        .iter()
        .filter(|r| {
            ["overflow", "overflow-y", "overflow-block"]
                .iter()
                .any(|p| {
                    value(&r.decls, p).is_some_and(|v| v.contains("auto") || v.contains("scroll"))
                })
        })
        .filter_map(class)
        .collect();
    for r in raw
        .0
        .iter()
        .filter(|r| class(r).is_some_and(|c| scrollers.contains(&c)))
    {
        let ends =
            |p: &str| value(&r.decls, p).is_some_and(|v| !v.contains("safe") && v.ends_with("end"));
        let column = value(&r.decls, "flex-direction").is_some_and(|f| f.starts_with("column"));
        check!(
            wrong,
            !ends("align-content") && !(column && ends("justify-content")),
            "`{}` ends its content where it cannot scroll",
            r.selector
        );
    }
    report(wrong);
}

/// R24 (round 3): no area is painted behind the messages: the chat, its pseudo-elements, its core
/// and its list (compact or expanded) have no background. R45: no halo is left round them: no
/// `--halo` or `--chat-bg`, and no `::before`/`::after` of a bubble, the list, the composer or a
/// status line paints.
#[test]
fn nothing_is_painted_between_the_messages() {
    let raw = Sheet::raw(&[VOICE]);
    let mut wrong = Vec::new();
    for token in ["--halo", "--chat-bg"] {
        let ok = !raw.0.iter().any(|r| r.decls.contains(token));
        check!(wrong, ok, "{VOICE} still uses {token}");
    }
    for r in &raw.0 {
        let s = &r.selector;
        let pseudo = r.last().iter().any(|x| x == "::before" || x == "::after");
        let area = r
            .last()
            .iter()
            .any(|x| matches!(x.as_str(), ".voice-chat" | ".voice-core" | ".voice-list"))
            && !s.contains("voice-page");
        let halo = pseudo
            && [
                ".voice-bubble",
                ".voice-list",
                ".voice-compose",
                ".voice-status",
            ]
            .iter()
            .any(|c| s.contains(c));
        for p in ["background", "background-color", "background-image"] {
            let v = value(&r.decls, p);
            let ok = !(area || halo) || matches!(v, None | Some("none" | "transparent"));
            check!(wrong, ok, "`{s}` paints {p}:{v:?} behind the messages");
        }
    }
    report(wrong);
}

/// R12: the chat lets the page under it be used: only its bubbles, its composer and its tools take
/// the pointer. R45: the gaps (the compact core and list) let it through. R32: the maximize link
/// takes it. R60: `#voice` lets it through to the button in the bar's slot; the button, wherever
/// it is, and the pie's dots take it back.
#[test]
fn only_the_chats_parts_and_the_button_take_the_pointer() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    let open = voice(OPEN);
    let chat = format!("{open} section.voice-chat#voice-chat");
    let core = format!("{chat} div.voice-core");
    let list = format!("{core} ol.voice-list");
    for (what, at, want) in [
        ("#voice at rest", voice(REST), Some("none")),
        ("#voice in the open chat", open.clone(), Some("none")),
        ("the chat", chat.clone(), Some("none")),
        ("the core", core.clone(), None),
        ("the list", list.clone(), None),
        (
            "the agent's bubble",
            format!("{list} li.voice-bubble.iter"),
            Some("auto"),
        ),
        (
            "the user's bubble",
            format!("{list} li.voice-bubble.user"),
            Some("auto"),
        ),
        (
            "the composer",
            format!("{core} div.voice-dock form.voice-compose"),
            Some("auto"),
        ),
        (
            "the close",
            format!("{chat} div.voice-tools button.voice-tool.voice-close"),
            Some("auto"),
        ),
        (
            "the maximize",
            format!("{chat} div.voice-tools a.voice-tool.voice-maximize"),
            Some("auto"),
        ),
        (
            "a dot of the pie",
            format!("{open} div.voice-pie button.voice-dot"),
            Some("auto"),
        ),
        (
            "the button at rest",
            "html body header.bar span.voice-slot a.voice-button".into(),
            Some("auto"),
        ),
        (
            "the button in the chat",
            format!("{open} a.voice-button"),
            Some("auto"),
        ),
    ] {
        let got = css.get(&path(&at), &["pointer-events"]);
        let ok = match want {
            Some(w) => got.as_deref() == Some(w),
            None => got.as_deref() != Some("auto"),
        };
        check!(
            wrong,
            ok,
            "{what}: pointer-events {got:?}, not {}",
            want.unwrap_or("none, inherited")
        );
    }
    report(wrong);
}

/// R45, R55, R62: each message, the composer and the chat's close and maximize are frosted like
/// the bar: a fill of 85% to 90% colour mixed with `transparent`, under a `backdrop-filter` (and
/// `-webkit-`) blur of 32px or more; every other frosted fill of the sheet is 90% colour at most,
/// every blur 32px or more. Task 358, R15: the bubbles are frosted on the chat page too and keep a
/// border under forced colours; R14: the user's bubble is the accent's tint with `--fg` text, the
/// agent's `--bg-2` within a `--line` border, no bubble uses `--on-accent`, and chat.css gives the
/// bubbles no colours of their own.
#[test]
fn the_chats_parts_are_frosted_in_358s_colours() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    let chat = format!("{} section.voice-chat", voice(OPEN));
    let mut parts = vec![
        (
            "the composer".to_string(),
            path(&format!(
                "{chat} div.voice-core div.voice-dock form.voice-compose"
            )),
        ),
        (
            "the close".to_string(),
            path(&format!(
                "{chat} div.voice-tools button.voice-tool.voice-close"
            )),
        ),
        (
            "the maximize".to_string(),
            path(&format!(
                "{chat} div.voice-tools a.voice-tool.voice-maximize"
            )),
        ),
    ];
    for c in [Composer::of(false, false), Composer::of(true, false)] {
        let bubble = |who: &str| {
            let mut b = c.list.clone();
            b.push(El::of(&format!("li.voice-bubble.{who}")));
            b
        };
        let (iter, user) = (bubble("iter"), bubble("user"));
        let at = c.what;
        let fill = css.get(&user, &BG).unwrap_or_default();
        let ok = fill.contains("var(--accent-tint)");
        check!(wrong, ok, "{at}: the user's bubble is {fill}");
        let ink = css.get(&user, &["color"]);
        let ok = ink.as_deref() == Some("var(--fg)");
        check!(wrong, ok, "{at}: the user's text is {ink:?}");
        let fill = css.get(&iter, &BG).unwrap_or_default();
        let ok = fill.contains("var(--bg-2)");
        check!(wrong, ok, "{at}: the agent's bubble is {fill}");
        let border = css
            .get(&iter, &["border", "border-color"])
            .unwrap_or_default();
        let ok = border.contains("var(--line)");
        check!(wrong, ok, "{at}: the agent's border is {border}");
        parts.push((format!("{at}, the agent's bubble"), iter));
        parts.push((format!("{at}, the user's bubble"), user));
    }
    for (what, chain) in &parts {
        let fill = css.get(chain, &BG);
        let share = fill.as_deref().and_then(frost_share);
        let ok = share.is_some_and(|p| (85.0..=90.0).contains(&p));
        check!(wrong, ok, "{what}: its fill {fill:?} is {share:?}% colour");
        for p in BLURS {
            let blur = css.get(chain, &[p]).as_deref().and_then(blur_px);
            let ok = blur.is_some_and(|b| b >= 32.0);
            check!(wrong, ok, "{what}: {p} blurs {blur:?}px");
        }
    }
    let raw = Sheet::raw(&[VOICE]);
    for r in &raw.0 {
        let s = &r.selector;
        for (p, v) in declarations(&r.decls) {
            let mix = BG.contains(&p) && v.contains("color-mix(") && v.contains("transparent");
            let ok = !mix || frost_share(v).is_some_and(|f| f <= 90.0);
            check!(wrong, ok, "`{s}` {p}:{v} is over 90% colour");
            let blur = BLURS.contains(&p) && v.contains("blur(");
            let ok = !blur || blur_px(v).is_some_and(|b| b >= 32.0);
            check!(wrong, ok, "`{s}` {p}:{v} blurs under 32px");
            let ok = !s.contains(".voice-bubble") || !v.contains("--on-accent");
            check!(wrong, ok, "`{s}` uses --on-accent");
        }
    }
    for r in Sheet::raw(&[CHAT]).rules_where(|s| s.contains("voice-bubble")) {
        for p in [
            "background",
            "background-color",
            "color",
            "border",
            "border-color",
        ] {
            check!(
                wrong,
                value(&r.decls, p).is_none(),
                "{CHAT} `{}` gives a bubble its own {p}",
                r.selector
            );
        }
    }
    let forced = Sheet::of(&media(&uncommented(&source(VOICE)), "forced-colors:active").join("\n"));
    let bordered = forced.0.iter().any(|r| {
        r.last().iter().any(|x| x == ".voice-bubble")
            && !r.last().iter().any(|x| x.starts_with(':'))
            && value(&r.decls, "border").is_some_and(|b| b.contains("CanvasText"))
    });
    check!(
        wrong,
        bordered,
        "under forced colours a bubble has no CanvasText border"
    );
    report(wrong);
}

/// R29: the chat's tools sit at its top left (placed by `top` and `left`, never by `right`). R40:
/// the close and the maximize look like the site's `.button` (its border) and turn accent (colour
/// and border) hovered or focused.
#[test]
fn the_chats_tools_sit_top_left_like_buttons() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    let chat = format!("{} section.voice-chat#voice-chat", voice(OPEN));
    let tools = path(&format!("{chat} div.voice-tools"));
    let set = |p: &str| css.get(&tools, &[p]).is_some_and(|v| v != "auto");
    check!(
        wrong,
        set("left") && set("top") && !set("right"),
        "the tools are not placed at the chat's top left"
    );
    let plain = css.get(&path("html body a.button"), &["border"]);
    for tool in [
        "button.voice-tool.voice-close",
        "a.voice-tool.voice-maximize",
    ] {
        let border = css.get(
            &path(&format!("{chat} div.voice-tools {tool}")),
            &["border"],
        );
        check!(
            wrong,
            border == plain,
            "{tool}: border {border:?}, not .button's {plain:?}"
        );
        let hovered = path(&format!(
            "{chat} div.voice-tools {tool}:hover:focus-visible"
        ));
        for p in ["color", "border-color"] {
            let v = css.get(&hovered, &[p]);
            let ok = v.as_deref().is_some_and(|v| v.contains("var(--accent)"));
            check!(wrong, ok, "{tool}, hovered: {p} {v:?}");
        }
    }
    report(wrong);
}

/// Task 510, R4 (was R50 and task 403 R1's one column): the field is wider than the messages: in
/// every window, in the bottom chat and on the chat page, the field's box reaches at least 16px
/// past the message column on each side: its left edge 16px or more left of where the agent's
/// bubbles start, its right edge 16px or more right of where the user's bubbles end. Fails today:
/// the field's edges are the list's (0px past). The chat's tools never cover the user's latest
/// bubble, whose row they share: the widest it gets (its `max-width` of the list's content) leaves
/// their room and one more gap.
#[test]
fn the_field_is_wider_than_the_messages() {
    let mut wrong = Vec::new();
    for w in WINDOWS {
        let css = Sheet::at(&ALL, w);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let g = geometry(&css, &c, w);
            let at = format!("{}, {}", w.name(), c.what);
            check!(
                wrong,
                g.user_right - g.right >= 16.0 - 0.5,
                "{at}: the user's bubbles end {}px from the right, the field only {}px",
                g.user_right,
                g.right
            );
            check!(
                wrong,
                g.agent_left - g.left >= 16.0 - 0.5,
                "{at}: the agent's bubbles start {}px from the left, the field only {}px",
                g.agent_left,
                g.left
            );
        }
        let c = Composer::of(false, false);
        let g = geometry(&css, &c, w);
        let chat = &c.outside[..c.section()];
        let gutter = (w.width - css.px(chat, &["width"], w)) / 2.0;
        let content = w.width - g.agent_left - g.user_right;
        let mut user = c.list.clone();
        user.push(El::of("li.voice-bubble.user"));
        let max = css.len(&user, css.get(&user, &["max-width"]).as_deref(), content);
        let bubble_left = g.agent_left - gutter + content - max.min(content);
        let tools = path(&format!(
            "{} section.voice-chat div.voice-tools",
            voice(OPEN)
        ));
        let mut tool = tools.clone();
        tool.push(El::of("button.voice-tool.voice-close"));
        let gap = css.px(&tools, &["gap"], w);
        let reach = css.px(&tools, &["left"], w) + 2.0 * css.px(&tool, &["width"], w) + gap;
        check!(
            wrong,
            bubble_left >= reach + gap,
            "{}: the tools reach {reach}px into the chat, a long user bubble starts at {bubble_left}px",
            w.name()
        );
    }
    report(wrong);
}

/// Task 510, R5: the field never leaves the window: on a phone (600px or less) the bottom chat's
/// field is 16px from each side of the window, and on the chat page (900px or less, where the day
/// column is the page's) the field is 16px from each side too; wider windows keep it centred (the
/// bottom chat in the window, the chat page's in the day's cell between the days and the ticks).
/// In every window and an 800px one. Fails today: 26px (4px of `--chat-w` and the list's 22px
/// gutter) in the bottom chat; the page holds already and must keep it once the field widens.
#[test]
fn the_field_keeps_a_16px_gutter() {
    let mut wrong = Vec::new();
    for w in WINDOWS.into_iter().chain([window(800.0, false)]) {
        let css = Sheet::at(&ALL, w);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let g = geometry(&css, &c, w);
            let at = format!("{}, {}", w.name(), c.what);
            let narrow = w.width <= if c.page { 900.0 } else { 600.0 };
            if narrow {
                for (side, got) in [("left", g.left), ("right", g.right)] {
                    check!(
                        wrong,
                        (got - 16.0).abs() <= 0.5,
                        "{at}: the field is {got}px from the window's {side}, not 16px"
                    );
                }
                continue;
            }
            let (before, after) = if c.page {
                let var =
                    |n: &str| css.len(&c.outside[..1], Some(format!("var({n})").as_str()), w.width);
                (var("--chat-days-w"), var("--chat-index-w"))
            } else {
                (0.0, 0.0)
            };
            check!(
                wrong,
                ((g.left - before) - (g.right - after)).abs() <= 0.5,
                "{at}: the field is {}px from its cell's left, {}px from its right",
                g.left - before,
                g.right - after
            );
            check!(
                wrong,
                g.left >= 16.0 - 0.5 && g.right >= 16.0 - 0.5,
                "{at}: the field is {}px from the window's left, {}px from its right",
                g.left,
                g.right
            );
        }
    }
    report(wrong);
}

/// Task 403, R1: in text mode the AI button sits inside the field's box at its right end, in the
/// bottom chat (the box: `form.voice-compose`) and on the chat page (the textarea's `div.field`),
/// in every window (R8): the box draws the field (a border, a background) and the textarea in it
/// neither; the button lies inside the box's border, its right edge 12px at most in from the box's
/// inner right edge, inside the one-line box's height and centred on that line (within 1px); and
/// the text stops left of the button, so a long line never runs under it.
#[test]
fn the_ai_button_sits_in_the_fields_box() {
    let mut wrong = Vec::new();
    for w in WINDOWS {
        let css = Sheet::at(&ALL, w);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let at = format!("{}, {}", w.name(), c.what);
            let ok = draws_border(&css, &c.field, w);
            check!(wrong, ok, "{at}: the field's box draws no border");
            let ok = paints(&css, &c.field);
            check!(wrong, ok, "{at}: the field's box paints no background");
            let ok = !draws_border(&css, &c.text, w);
            check!(wrong, ok, "{at}: the textarea draws a border in the box");
            check!(
                wrong,
                !paints(&css, &c.text),
                "{at}: the textarea paints a background in the box"
            );
            let g = geometry(&css, &c, w);
            let [right, bottom, width, height] = g.button;
            let (inner_right, inner_bottom) = (g.right + g.border, g.bottom + g.border);
            let inner_top = g.bottom + g.line - g.border;
            check!(
                wrong,
                (inner_right - 0.5..=inner_right + 12.0).contains(&right),
                "{at}: the button's right edge is {right}px from the window's, the box's inside {inner_right}px: {g:?}"
            );
            check!(
                wrong,
                bottom >= inner_bottom - 0.5 && bottom + height <= inner_top + 0.5,
                "{at}: the button ({bottom}px up, {height}px tall) sticks out of the box's line: {g:?}"
            );
            let (centre, line) = (bottom + height / 2.0, g.bottom + g.line / 2.0);
            check!(
                wrong,
                (centre - line).abs() <= 1.0,
                "{at}: the button's centre is {centre}px up, the line's {line}px: {g:?}"
            );
            check!(
                wrong,
                g.text_end >= right + width - 0.5,
                "{at}: the text stops {}px from the right, the button starts at {}px",
                g.text_end,
                right + width
            );
        }
    }
    report(wrong);
}

/// Task 358, R20: scrolled to its end, the space from the last message to the composer's field is
/// the space between two messages (the list's row gap, within 2px): in the bottom chat (the list
/// runs under the band to the core's bottom, its last item keeping room) and, R31, on the chat page
/// (the log in the flow, the form stuck under it), where the field box's own row gap above the
/// textarea counts unless its head is out of the flow. Task 510, R3: in every window, the list's
/// room following the field's line.
#[test]
fn the_last_message_sits_on_the_field_as_on_a_message() {
    let mut wrong = Vec::new();
    for (w, c) in WINDOWS
        .into_iter()
        .flat_map(|w| [Composer::of(false, false), Composer::of(true, false)].map(|c| (w, c)))
    {
        let css = Sheet::at(&ALL, w);
        let last = c.last();
        let room = css.side_px(&last, "margin", 2, w);
        let gap = css.get(&c.list, &["row-gap", "gap"]).unwrap_or_default();
        let gap = css.len(&c.list, gap.split_whitespace().next(), w.width);
        let g = geometry(&css, &c, w);
        let space = if c.page {
            let form = &c.outside;
            let mut head = c.field.clone();
            head.push(El::of("div.field-head"));
            let out = matches!(
                css.get(&head, &["position"]).as_deref(),
                Some("absolute" | "fixed")
            ) || matches!(
                css.get(&head, &["display"]).as_deref(),
                Some("none" | "contents")
            );
            let grid = matches!(
                css.get(&c.field, &["display"]).as_deref(),
                Some("grid" | "inline-grid" | "flex")
            );
            let field_gap = css
                .get(&c.field, &["row-gap", "gap"])
                .filter(|_| grid && !out);
            css.side_px(&c.list, "margin", 2, w)
                + css.side_px(&c.list, "padding", 2, w)
                + room
                + css.side_px(form, "margin", 0, w)
                + css.side_px(form, "padding", 0, w)
                + css.side_px(&c.field, "margin", 0, w)
                + css.len(
                    &c.field,
                    field_gap
                        .as_deref()
                        .and_then(|g| g.split_whitespace().next()),
                    w.width,
                )
        } else {
            g.list_bottom + room - (g.bottom + g.line)
        };
        check!(
            wrong,
            (space - gap).abs() <= 2.0,
            "{}, {}: {space}px from the last message to the field, {gap}px between two messages",
            w.name(),
            c.what
        );
    }
    report(wrong);
}

/// Task 403, R6: in mic mode the state reads as a status, in the bottom chat and on the chat page,
/// at 1280px and on a touch phone: the state word has the default cursor, no border, no
/// background and muted text; the field's box that stays (the bottom chat's form) draws no border
/// or background and has no text cursor; the button stays where it is in text mode. Task 358, R30:
/// the chat page's field box, hidden in mic mode, is not drawn (`.field[hidden]` wins over
/// `.field{display:grid}`), the shown one is, and nothing draws the bottom chat's hidden textarea.
#[test]
fn in_mic_mode_the_state_reads_as_a_status() {
    let mut wrong = Vec::new();
    for w in [WIDE, TOUCH] {
        let css = Sheet::at(&ALL, w);
        for page in [false, true] {
            let (text, mic) = (Composer::of(page, false), Composer::of(page, true));
            let at = format!("{}, {}, mic mode", w.name(), mic.what);
            let mut word = if page {
                mic.outside.clone()
            } else {
                mic.field.clone()
            };
            word.push(El::of("span.voice-state[data-voice-state][aria-live]"));
            let cursor = css.get(&word, &["cursor"]);
            let ok = cursor.as_deref() == Some("default");
            check!(wrong, ok, "{at}: the state word's cursor is {cursor:?}");
            let ok = !draws_border(&css, &word, w);
            check!(wrong, ok, "{at}: the state word draws a border");
            let ok = !paints(&css, &word);
            check!(wrong, ok, "{at}: the state word paints a background");
            let colour = css.get(&word, &["color"]).unwrap_or_default();
            let ok = colour.contains("--muted");
            check!(wrong, ok, "{at}: the state word is {colour}, not muted");
            let shown = css.get(&text.field, &["display"]);
            check!(
                wrong,
                shown.as_deref() != Some("none"),
                "{at}: in text mode the field's box is not drawn"
            );
            if css.get(&mic.field, &["display"]).as_deref() != Some("none") {
                check!(
                    wrong,
                    !page,
                    "{at}: the hidden field box is drawn under the state word"
                );
                let ok = !draws_border(&css, &mic.field, w);
                check!(wrong, ok, "{at}: the field's box draws its border");
                let ok = !paints(&css, &mic.field);
                check!(wrong, ok, "{at}: the field's box paints its background");
                let cursor = css.get(&mic.field, &["cursor"]);
                let ok = cursor.as_deref() != Some("text");
                check!(wrong, ok, "{at}: the field's box keeps the text cursor");
            }
            let hidden = css.get(&mic.text, &["display"]);
            check!(
                wrong,
                page || matches!(hidden.as_deref(), None | Some("none")),
                "{at}: the hidden textarea is display {hidden:?}"
            );
            let (t, m) = (
                geometry(&css, &text, w).button,
                geometry(&css, &mic, w).button,
            );
            check!(
                wrong,
                t.iter().zip(m).all(|(a, b)| (a - b).abs() <= 0.5),
                "{at}: the button moves with the mode: {t:?}, then {m:?}"
            );
        }
    }
    report(wrong);
}

/// R56: the band of the composer (`.voice-dock`) is the bottom of the message area: it lies over
/// the list's end (sticky, fixed or absolute, pinned by its bottom), draws no line, and its top
/// fades in through a mask over 24px or less; the list's last item keeps the band's height below
/// it and the list no bottom margin. Task 358, R18: in the bottom chat and on the chat page the
/// band shows the page through, blurred (a fill of 40% colour at most, of `--bg`; a blur of 20px or
/// more); R19: its top fades within 6px. R63, as task 446's R2 thins the band to 6px over the
/// field: its mask is opaque by where the input starts (it was 8px above it), at 1280px and 390px.
/// Task 358, R33: in dark mode its blur saturates nothing.
#[test]
fn the_band_is_a_blur_over_the_lists_end() {
    let mut wrong = Vec::new();
    for w in [WIDE, PHONE] {
        let css = Sheet::at(&ALL, w);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let (band, at) = (&c.outside, format!("{}, {}'s band", w.name(), c.what));
            let position = css.get(band, &["position"]);
            let ok = matches!(position.as_deref(), Some("sticky" | "fixed" | "absolute"));
            check!(wrong, ok, "{at}: position {position:?}");
            check!(
                wrong,
                css.get(band, &["bottom", "inset"])
                    .is_some_and(|b| !b.starts_with("auto")),
                "{at}: not pinned by its bottom"
            );
            let fill = css.get(band, &BG);
            let through = match fill.as_deref() {
                None | Some("none" | "transparent") => true,
                Some(f) => f.contains("var(--bg)") && frost_share(f).is_some_and(|s| s <= 40.0),
            };
            check!(wrong, through, "{at}: its fill {fill:?} hides the page");
            for p in BLURS {
                let blur = css.get(band, &[p]).as_deref().and_then(blur_px);
                let ok = blur.is_some_and(|b| b >= 20.0);
                check!(wrong, ok, "{at}: {p} blurs {blur:?}px");
            }
            for p in ["border", "border-top", "box-shadow"] {
                let v = css.get(band, &[p]);
                let ok = matches!(v.as_deref(), None | Some("none" | "0" | "0px"));
                check!(wrong, ok, "{at}: it draws a line: {p}:{v:?}");
            }
            let input = css.side_px(band, "padding", 0, w) + css.side_px(&c.field, "margin", 0, w);
            for p in MASKS {
                let mask = css.get(band, &[p]).unwrap_or_default();
                let lengths = lengths_in(&mask);
                let ok = mask.contains("linear-gradient(") && lengths.iter().all(|l| *l <= 24.0);
                check!(wrong, ok, "{at}: {p} `{mask}` is no fade of 24px or less");
                let opaque = opaque_from_top(&mask);
                check!(
                    wrong,
                    opaque.is_some_and(|o| o > 0.0 && o <= 6.0),
                    "{at}: {p} turns opaque at {opaque:?}px, not within 6px"
                );
                check!(
                    wrong,
                    opaque.is_some_and(|o| o <= input + 0.5),
                    "{at}: {p} is opaque at {opaque:?}px, the input starts {input}px down"
                );
            }
        }
        let c = Composer::of(false, false);
        let g = geometry(&css, &c, w);
        let band = css.side_px(&c.outside, "padding", 0, w)
            + css.side_px(&c.outside, "padding", 2, w)
            + css.side_px(&c.field, "margin", 0, w)
            + css.side_px(&c.field, "margin", 2, w)
            + g.line;
        let last = c.last();
        let room = css.side_px(&last, "margin", 2, w);
        check!(
            wrong,
            room + 1.0 >= band,
            "{}: the last message keeps {room}px below it, the band is {band}px",
            w.name()
        );
        let margin = css.side_px(&c.list, "margin", 2, w);
        check!(
            wrong,
            margin <= 0.0,
            "{}: the list ends {margin}px above the chat's bottom",
            w.name()
        );
    }
    let dark = Sheet::at(&ALL, Window { dark: true, ..WIDE });
    for c in [Composer::of(false, false), Composer::of(true, false)] {
        let mut band = c.outside.clone();
        band[0].0.push("[data-theme=dark]".into());
        for p in BLURS {
            let f = dark.get(&band, &[p]).unwrap_or_default();
            check!(
                wrong,
                blur_px(&f).is_some_and(|b| b >= 20.0),
                "{}, dark: {p} `{f}` is no blur of 20px or more",
                c.what
            );
            check!(
                wrong,
                saturations(&f).iter().all(|s| *s <= 1.0),
                "{}, dark: {p} `{f}` saturates the page",
                c.what
            );
        }
    }
    report(wrong);
}

/// Task 446, R1: while the AI button sits in the field (the open bottom chat, the early
/// `.voice-open`, the chat page) it draws no border and paints no fill of its own, like the folder
/// button of the New project path field: only the field's box draws a border. Its icon is muted;
/// hovered or focused it turns accent over a faint `var(--bg-3)` tint, still with no border; the
/// keyboard's focus keeps a 2px accent outline. Under forced colours the button in the field gets
/// no `ButtonText` border, and its focus still draws an outline. Fails today: `.voice-button` has
/// `.button`'s 1px `--control-line` border and `--bg-2` fill everywhere, an accent border hovered.
#[test]
fn the_button_in_the_field_has_no_border_or_fill() {
    let mut wrong = Vec::new();
    let forced_css: Vec<String> = ALL
        .iter()
        .map(|p| {
            keep_media(&uncommented(&source(p)), |q| {
                applies(q, WIDE) || q.contains("forced-colors:active")
            })
        })
        .collect();
    let forced = Sheet::of(&forced_css.join("\n"));
    for w in [WIDE, TOUCH] {
        let css = Sheet::at(&ALL, w);
        for (what, place) in [
            ("in the open chat", OPEN),
            ("in the early restore", EARLY),
            ("on the chat page", PAGE),
        ] {
            let at = format!("{}, {what}", w.name());
            let b = button(place, "");
            let ok = !draws_border(&css, &b, w);
            let border = css.get(&b, &["border", "border-color"]);
            check!(wrong, ok, "{at}: the button draws a border: {border:?}");
            let ok = !paints(&css, &b);
            check!(wrong, ok, "{at}: the button paints {:?}", css.get(&b, &BG));
            let colour = css.get(&b, &["color"]);
            let ok = colour.as_deref() == Some("var(--muted)");
            check!(wrong, ok, "{at}: its icon is {colour:?}, not muted");
            for state in [":hover", ":focus-visible:focus"] {
                let h = button(place, state);
                let colour = css.get(&h, &["color"]);
                let ok = colour.as_deref() == Some("var(--accent)");
                check!(wrong, ok, "{at}, {state}: its icon is {colour:?}");
                let fill = css.get(&h, &BG);
                let ok = fill.as_deref() == Some("var(--bg-3)");
                check!(
                    wrong,
                    ok,
                    "{at}, {state}: its fill is {fill:?}, not var(--bg-3)"
                );
                let ok = !draws_border(&css, &h, w);
                let border = css.get(&h, &["border", "border-color"]);
                check!(wrong, ok, "{at}, {state}: it draws a border: {border:?}");
            }
            let f = button(place, ":focus-visible:focus");
            let o = css.get(&f, &["outline"]).unwrap_or_default();
            let ok = o.contains("2px") && o.contains("solid") && o.contains("var(--accent)");
            check!(wrong, ok, "{at}, focused: outline {o}");
        }
    }
    for (what, place) in [
        ("in the open chat", OPEN),
        ("in the early restore", EARLY),
        ("on the chat page", PAGE),
    ] {
        let b = button(place, "");
        let border = forced.get(&b, &["border", "border-color"]);
        check!(
            wrong,
            !border.as_deref().is_some_and(|v| v.contains("ButtonText")),
            "forced colours, {what}: the button's border is {border:?}"
        );
        let o = forced
            .get(&button(place, ":focus-visible:focus"), &["outline"])
            .unwrap_or_default();
        check!(
            wrong,
            o.contains("2px") && o.contains("solid"),
            "forced colours, {what}, focused: outline `{o}`"
        );
    }
    report(wrong);
}

/// Task 446, R2: the frosted band hugs the field: it reaches 6px above the field and 6px out of
/// each side of it (its padding and the field's margin; today 10px above and the list's 22px gutter
/// or the page's 16px out), and its mask fades within those 6px (no length over 6px). Under the
/// field it still runs down to the window's bottom: the field stays 14px above it in the bottom
/// chat, 16px on the chat page. In every window (task 403, R8).
#[test]
fn the_band_hugs_the_field() {
    let mut wrong = Vec::new();
    for w in WINDOWS {
        let css = Sheet::at(&ALL, w);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let (band, at) = (&c.outside, format!("{}, {}'s band", w.name(), c.what));
            let out = |s: usize| {
                css.side_px(band, "padding", s, w) + css.side_px(&c.field, "margin", s, w)
            };
            for (side, name) in [(0, "above"), (1, "right of"), (3, "left of")] {
                let o = out(side);
                check!(
                    wrong,
                    (o - 6.0).abs() <= 0.5,
                    "{at}: reaches {o}px {name} the field, not 6px"
                );
            }
            for p in MASKS {
                let mask = css.get(band, &[p]).unwrap_or_default();
                let long: Vec<f64> = lengths_in(&mask).into_iter().filter(|l| *l > 6.0).collect();
                check!(
                    wrong,
                    long.is_empty(),
                    "{at}: {p} `{mask}` fades over {long:?}px, more than 6px"
                );
            }
            let g = geometry(&css, &c, w);
            let want = if c.page { 16.0 } else { 14.0 };
            check!(
                wrong,
                (g.bottom - want).abs() <= 0.5,
                "{at}: the field sits {}px above the window's bottom, not {want}px",
                g.bottom
            );
        }
    }
    report(wrong);
}

/// Task 504, R1: the band's blur is rounded like the field: each of its four corners (the
/// `border-radius` shorthand's, or a corner's long form) is the field's radius plus the band's 6px,
/// in the bottom chat and on the chat page, in every window. Fails today: the band has no
/// `border-radius`, so its blurred area has square corners.
#[test]
fn the_band_is_rounded_like_the_field() {
    let mut wrong = Vec::new();
    let corners = ["top-left", "top-right", "bottom-right", "bottom-left"];
    for w in WINDOWS {
        let css = Sheet::at(&ALL, w);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let at = format!("{}, {}'s band", w.name(), c.what);
            let field = css.px(&c.field, &["border-radius"], w);
            for (i, corner) in corners.iter().enumerate() {
                let long = format!("border-{corner}-radius");
                let v = css.by(&c.outside, |d| {
                    let mut found = None;
                    for (n, v) in declarations(d) {
                        if n == long {
                            found = Some(v.to_string());
                        } else if n == "border-radius" {
                            let round = v.split('/').next().unwrap_or_default();
                            let parts = compounds(round);
                            let pick = match (parts.len(), i) {
                                (1, _) | (2, 0 | 2) | (3, 0) | (4, 0) => 0,
                                (2, _) | (3, 1 | 3) | (4, 1) => 1,
                                (3 | 4, 2) => 2,
                                (4, 3) => 3,
                                _ => continue,
                            };
                            found = parts.get(pick).cloned();
                        }
                    }
                    found
                });
                let got = css.len(&c.outside, v.as_deref(), w.width);
                check!(
                    wrong,
                    (got - (field + 6.0)).abs() <= 0.5,
                    "{at}: its {corner} corner is {v:?} ({got}px), not the field's {field}px + 6px"
                );
            }
        }
    }
    report(wrong);
}

/// The height of a one-line `.control` of the pages' forms (control.css on the body's font,
/// base.css), border included, and how far its text starts in from its border: what task 510
/// holds the chat's field to.
fn page_input(css: &Sheet, w: Window) -> (f64, f64) {
    let control = path("html body div.page main#main form input.control#name[type=text]");
    let body = path("html body");
    let line = one_line(css, &body, w)
        + css.side_px(&control, "padding", 0, w)
        + css.side_px(&control, "padding", 2, w)
        + 2.0 * border_px(css, &control, w);
    (line, css.side_px(&control, "padding", 3, w))
}

/// Task 510, R1 and R2 (after task 446, R4): the field is a page input: one line of it, border
/// included, is a one-line `.control`'s height ([`page_input`], about 41px), in the bottom chat
/// and on the chat page, in every window; mic mode's state word fills the same line; its box is
/// rounded `var(--r-lg)`; the text starts as far in from the box's border as a `.control`'s
/// (12px: the box's and the textarea's left padding) at `var(--t-body)` (the placeholder too: no
/// `::placeholder` rule sizes it apart). R2: the 32px button stays inside the line, centred on it:
/// `(line - 32) / 2` in from the box's bottom and right edges, and `:root`'s `--voice-inset` is
/// that inset. Fails today: a 56px line (task 446's reply box), 16px of text padding, the button
/// 12px in.
#[test]
fn the_field_is_a_page_input() {
    let mut wrong = Vec::new();
    let root = path("html");
    for w in WINDOWS {
        let css = Sheet::at(&ALL, w);
        let (want, start) = page_input(&css, w);
        let inset = (want - 32.0) / 2.0;
        let got = css.len(&root, Some("var(--voice-inset)"), w.width);
        check!(
            wrong,
            (got - inset).abs() <= 0.5,
            "{}: :root --voice-inset is {got}px, not ({want} - 32) / 2 = {inset}px",
            w.name()
        );
        for page in [false, true] {
            let (c, mic) = (Composer::of(page, false), Composer::of(page, true));
            let at = format!("{}, {}", w.name(), c.what);
            let g = geometry(&css, &c, w);
            check!(
                wrong,
                (g.line - want).abs() <= 0.5,
                "{at}: one line of the field is {}px, a page input's {want}px",
                g.line
            );
            let r = css.get(&c.field, &["border-radius"]);
            let ok = r.as_deref() == Some("var(--r-lg)");
            check!(wrong, ok, "{at}: the field's box is rounded {r:?}");
            let pad = css.side_px(&c.field, "padding", 3, w)
                + border_px(&css, &c.text, w)
                + css.side_px(&c.text, "padding", 3, w);
            check!(
                wrong,
                (pad - start).abs() <= 0.5,
                "{at}: the text starts {pad}px in from the box's border, a page input's {start}px"
            );
            let size = (1..=c.text.len()).rev().find_map(|k| {
                let chain = &c.text[..k];
                css.get(chain, &["font-size"]).or_else(|| {
                    css.get(chain, &["font"])
                        .filter(|f| f != "inherit")
                        .and_then(|f| f.split_whitespace().next().map(String::from))
                        .map(|f| f.split('/').next().unwrap_or_default().to_string())
                })
            });
            let ok = size.as_deref() == Some("var(--t-body)");
            check!(wrong, ok, "{at}: the text is {size:?}, not var(--t-body)");
            let [right, bottom, width, height] = g.button;
            check!(
                wrong,
                (right - g.right - inset).abs() <= 0.5 && (bottom - g.bottom - inset).abs() <= 0.5,
                "{at}: the button is {}px in from the right, {}px up from the bottom, not {inset}px",
                right - g.right,
                bottom - g.bottom
            );
            check!(
                wrong,
                (width - 32.0).abs() <= 0.5 && (height - 32.0).abs() <= 0.5,
                "{at}: the button is {width} x {height}px"
            );
            let mut word = if page {
                mic.outside.clone()
            } else {
                mic.field.clone()
            };
            word.push(El::of("span.voice-state[data-voice-state][aria-live]"));
            let tall = css.px(&word, &["min-height"], w)
                + if page {
                    0.0
                } else {
                    2.0 * border_px(&css, &mic.field, w)
                };
            check!(
                wrong,
                (tall - want).abs() <= 0.5,
                "{at}, mic mode: the state word's line is {tall}px, a page input's {want}px"
            );
        }
    }
    for sheet in [VOICE, CHAT, "ui/control.css", "ui/field.css", "base.css"] {
        for r in Sheet::raw(&[sheet]).rules_where(|s| s.contains("placeholder")) {
            check!(
                wrong,
                value(&r.decls, "font-size").is_none() && value(&r.decls, "font").is_none(),
                "{sheet} `{}` sizes the placeholder apart",
                r.selector
            );
        }
    }
    report(wrong);
}

/// Task 504, R2: nothing is drawn over the top of the expanded history: no `::before`/`::after` of
/// the chat, its core or its list has content, a mask, a backdrop filter or a background, and no
/// rule of the expanded chat (`data-expanded`) masks, filters or fills anything but a bubble. The
/// bubbles keep their own blur ([`nothing_above_a_bubble_hides_the_page_from_its_blur`]). Fails
/// today: `.voice-chat[data-expanded] .voice-core::after` is a frosted strip over the list's top
/// 3rem (task 446), with a hard edge where the messages come from.
#[test]
fn nothing_is_drawn_above_the_expanded_history() {
    let mut wrong = Vec::new();
    let paints = |n: &str| {
        n.starts_with("background")
            || n.contains("mask")
            || n.contains("backdrop-filter")
            || n == "filter"
    };
    for r in Sheet::raw(&[VOICE, CHAT]).0 {
        let last = compounds(&r.selector).last().cloned().unwrap_or_default();
        let pseudo = last.contains(":before") || last.contains(":after");
        let ours = [".voice-chat", ".voice-core", ".voice-list"]
            .iter()
            .any(|c| last.contains(c));
        let expanded = r.selector.contains("data-expanded") && !last.contains(".voice-bubble");
        for (n, v) in declarations(&r.decls) {
            let drawn = (n == "content" && !matches!(v, "none" | "normal")) || paints(n);
            check!(
                wrong,
                !(pseudo && ours && drawn),
                "`{}` draws over the chat: {n}:{v}",
                r.selector
            );
            check!(
                wrong,
                !(expanded && paints(n)),
                "`{}` paints over the expanded history: {n}:{v}",
                r.selector
            );
        }
    }
    report(wrong);
}

/// Task 446, R3: a bubble's `backdrop-filter` blurs what is drawn behind it up to its backdrop
/// root, the nearest ancestor with a mask, a filter, a backdrop filter, a clip path, a blend mode
/// or an opacity under 1 (Filter Effects 2). So no element between the page and a bubble of the
/// bottom chat (`#voice`, the chat, its core, its list), collapsed or expanded, light or dark, is
/// one: the page itself is blurred behind the bubble. The browser check is
/// `voice_blur_tests::the_page_behind_a_bubble_reads_blurred`. Fails today: expanded, the list's
/// `mask-image` (R18's fade at its top) makes it the bubbles' backdrop root, so they blur only the
/// list's own transparent content and the page shows sharp through their 88% fill.
#[test]
fn nothing_above_a_bubble_hides_the_page_from_its_blur() {
    let mut wrong = Vec::new();
    let roots = [
        "mask-image",
        "-webkit-mask-image",
        "mask",
        "-webkit-mask",
        "filter",
        "backdrop-filter",
        "-webkit-backdrop-filter",
        "clip-path",
        "mix-blend-mode",
    ];
    for dark in [false, true] {
        let css = Sheet::at(&ALL, Window { dark, ..WIDE });
        for state in ["", "[data-expanded]"] {
            for who in ["iter", "user"] {
                let chain = path(&format!(
                    "{} section.voice-chat#voice-chat{state} div.voice-core ol.voice-list \
                     li.voice-bubble.{who}",
                    voice(OPEN)
                ));
                let at = format!(
                    "{}, {}, the {who} bubble",
                    if dark { "dark" } else { "light" },
                    if state.is_empty() {
                        "collapsed"
                    } else {
                        "expanded"
                    }
                );
                for k in 1..chain.len() {
                    let above = &chain[..k];
                    let name = above[k - 1].0.join("");
                    for p in roots {
                        let v = css.get(above, &[p]);
                        check!(
                            wrong,
                            matches!(v.as_deref(), None | Some("none" | "normal" | "initial")),
                            "{at}: `{name}` is its backdrop root: {p}:{}",
                            v.unwrap_or_default()
                        );
                    }
                    let o = css.get(above, &["opacity"]);
                    let ok = o.as_deref().is_none_or(|o| {
                        o.trim_end_matches('%').parse::<f64>().is_ok_and(|n| {
                            if o.ends_with('%') {
                                n >= 100.0
                            } else {
                                n >= 1.0
                            }
                        })
                    });
                    check!(
                        wrong,
                        ok,
                        "{at}: `{name}` is its backdrop root: opacity {o:?}"
                    );
                }
                let blur = css.get(&chain, &["backdrop-filter"]);
                let ok = blur.as_deref().and_then(blur_px).is_some_and(|b| b > 0.0);
                check!(wrong, ok, "{at}: it blurs nothing: {blur:?}");
            }
        }
    }
    report(wrong);
}

/// R14 (round 2): the chat page's composer sticks to the window's bottom. R36: it is the page's
/// last block (`main` keeps no bottom padding there, the day and the form no bottom margin), and
/// nothing veils the page under the bar (no rule of the page masks it with a fade from the top or
/// sticks a gradient `::before`/`::after` under the bar).
#[test]
fn the_chat_page_ends_at_its_composer() {
    let (css, c) = (Sheet::at(&ALL, WIDE), Composer::of(true, false));
    let mut wrong = Vec::new();
    let form = &c.outside;
    let ok = css.get(form, &["position"]).as_deref() == Some("sticky");
    check!(wrong, ok, "the composer is not sticky");
    let ok = css.get(form, &["bottom"]).as_deref().and_then(px_of) == Some(0.0);
    check!(wrong, ok, "the composer does not stick to the bottom");
    let main = css.side(&c.outside[..4], "padding", 2);
    check!(
        wrong,
        main.as_deref().and_then(px_of) == Some(0.0),
        "main keeps a bottom padding of {main:?} under the composer"
    );
    for (what, chain) in [("the day", &c.outside[..6]), ("the form", &c.outside[..])] {
        let m = css.side(chain, "margin", 2);
        check!(
            wrong,
            m.as_deref()
                .is_none_or(|m| m == "auto" || px_of(m) == Some(0.0)),
            "{what} has a bottom margin {m:?}"
        );
    }
    for r in
        Sheet::raw(&[VOICE]).rules_where(|s| s.contains("voice-page") || s.contains("voice-log"))
    {
        let d = &r.decls;
        let masked = MASKS
            .iter()
            .all(|p| value(d, p).is_some_and(fades_in_from_the_top));
        let veil = r.last().iter().any(|x| x == "::before" || x == "::after")
            && matches!(value(d, "position"), Some("sticky" | "fixed"))
            && value(d, "top").is_some_and(|t| t.contains("--bar-h"))
            && value(d, "background")
                .or(value(d, "background-image"))
                .is_some_and(|b| b.contains("linear-gradient(") && b.contains("transparent"));
        check!(
            wrong,
            !masked && !veil,
            "`{}` veils the page under the bar",
            r.selector
        );
    }
    report(wrong);
}

// ---- the sheets as a whole -------------------------------------------------------------------

/// Task 347, R1, R3: the button is hidden in the palette's preview frame (`.in-preview`); outside
/// a dark block the sheet names no literal colour but in its own custom properties, each given
/// another colour in dark mode; under forced colours the button and the dots keep an edge. R12
/// (round 2): WebKit does not drag the button natively (`-webkit-user-drag:none`).
#[test]
fn the_button_suits_the_preview_dark_mode_forced_colours_and_webkit() {
    let mut wrong = Vec::new();
    let preview =
        Sheet::at(&ALL, WIDE).get(&path("html.in-preview body div.voice#voice"), &["display"]);
    check!(
        wrong,
        preview.as_deref() == Some("none"),
        "in the preview frame #voice is display {preview:?}"
    );
    let css = uncommented(&source(VOICE));
    let dark: Vec<String> = media(&css, "prefers-color-scheme:dark")
        .iter()
        .flat_map(|b| Sheet::of(b).0)
        .flat_map(|r| {
            declarations(&r.decls)
                .into_iter()
                .map(|(n, _)| n.to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    for r in &Sheet::of(&without_media(&css, "prefers-color-scheme:dark")).0 {
        for (n, v) in declarations(&r.decls) {
            if n.contains("mask") || !literal_colour(n, v) {
                continue;
            }
            check!(
                wrong,
                n.starts_with("--") && dark.iter().any(|d| d == n),
                "`{}` {n}:{v}: a colour dark mode cannot change",
                r.selector
            );
        }
    }
    let forced = Sheet::of(&media(&css, "forced-colors:active").join("\n"));
    let edge = forced.0.iter().any(|r| {
        r.selector.contains("voice")
            && ["border", "outline", "border-color"]
                .iter()
                .any(|p| value(&r.decls, p).is_some())
    });
    check!(
        wrong,
        edge,
        "the forced-colors block gives the button no border or outline"
    );
    let dragless = Sheet::of(&css)
        .rules_where(|s| s.starts_with(".voice-button"))
        .any(|r| value(&r.decls, "-webkit-user-drag") == Some("none"));
    check!(
        wrong,
        dragless,
        "no `.voice-button` rule with -webkit-user-drag:none"
    );
    report(wrong);
}

/// Task 347, R2, R3: outside `prefers-reduced-motion:no-preference` nothing animates and no
/// transition moves (`transform`, `translate`, a position or `all`); R21 (adapted by R58): so the
/// button never slides there. R48: a jump (`#voice[data-jump]`, Q's pie too) drops the button's
/// and `#voice`'s transition, over the slide's rules.
#[test]
fn motion_waits_for_no_preference() {
    let mut wrong = Vec::new();
    let still = without_media(
        &uncommented(&source(VOICE)),
        "prefers-reduced-motion:no-preference",
    );
    for r in &Sheet::of(&still).0 {
        let s = &r.selector;
        let a = value(&r.decls, "animation").or(value(&r.decls, "animation-name"));
        check!(
            wrong,
            a.is_none(),
            "`{s}` animates ({a:?}) outside prefers-reduced-motion:no-preference"
        );
        let t = value(&r.decls, "transition").unwrap_or_default();
        let moves = transitioned(t)
            .iter()
            .any(|p| p == "all" || POSITION.contains(&p.as_str()));
        check!(
            wrong,
            !moves,
            "`{s}` moves ({t}) outside prefers-reduced-motion:no-preference"
        );
    }
    let css = Sheet::at(&[VOICE], WIDE);
    let jump = voice(JUMP);
    for chain in [path(&jump), path(&format!("{jump} a.voice-button"))] {
        let t = css.get(&chain, &["transition"]);
        let ok = t.as_deref() == Some("none");
        check!(wrong, ok, "a jump keeps the transition {t:?}");
    }
    report(wrong);
}

/// R21 (task 358): one rounding: Search, the fields (`.control`), the days of the sidebar and the
/// bubbles (both sides, both places, every corner: no tail) are rounded `var(--r-md)`, the AI
/// button too off the bar (task 403, R2); the composers' field boxes are `var(--r-lg)`, a reply
/// box's larger corner (task 446, R4); round things stay round (the pie's dots, the chat's tools:
/// `50%`) and the counts pills (`var(--r-pill)`). At 1280px and 390px.
#[test]
fn one_rounding_everywhere() {
    let (md, lg, pill, round) = ("var(--r-md)", "var(--r-lg)", "var(--r-pill)", "50%");
    let mut wrong = Vec::new();
    for w in [WIDE, PHONE] {
        let css = Sheet::at(&ALL, w);
        let (bottom, page) = (Composer::of(false, false), Composer::of(true, false));
        let chat = format!("{} section.voice-chat div.voice-tools", voice(OPEN));
        let days = format!("html{PAGE_HTML} body div.page main div.chat nav.chat-days ol li a");
        let mut parts = vec![
            (
                "Search".to_string(),
                path("html body header.bar button.search-btn"),
                md,
            ),
            (
                "a field (.control)".into(),
                path("html body form input.control"),
                md,
            ),
            ("the bottom chat's field".into(), bottom.field.clone(), lg),
            ("the chat page's field".into(), page.field.clone(), lg),
            ("a day of the sidebar".into(), path(&days), md),
            (
                "a day's count".into(),
                path(&format!("{days} span.chat-count")),
                pill,
            ),
            (
                "a dot of the pie".into(),
                path(&format!("{} div.voice-pie button.voice-dot", voice(REST))),
                round,
            ),
            (
                "the chat's close".into(),
                path(&format!("{chat} button.voice-tool.voice-close")),
                round,
            ),
            (
                "the chat's maximize".into(),
                path(&format!("{chat} a.voice-tool.voice-maximize")),
                round,
            ),
            (
                "the AI button in the open chat".into(),
                button(OPEN, ""),
                md,
            ),
        ];
        for c in [&bottom, &page] {
            for who in ["iter", "user"] {
                let mut b = c.list.clone();
                b.push(El::of(&format!("li.voice-bubble.{who}")));
                parts.push((format!("{}, the {who} bubble", c.what), b, md));
            }
        }
        for (what, chain, want) in parts {
            let got = css.get(&chain, &["border-radius"]);
            check!(
                wrong,
                got.as_deref() == Some(want),
                "{}, {what}: border-radius {got:?}, not {want}",
                w.name()
            );
        }
    }
    for r in &Sheet::raw(&[VOICE, CHAT]).0 {
        if !r.last().iter().any(|x| x == ".voice-bubble")
            || r.last().iter().any(|x| x.starts_with("::"))
        {
            continue;
        }
        for (n, v) in declarations(&r.decls) {
            let corner = n.starts_with("border-") && n.ends_with("radius");
            check!(
                wrong,
                !corner || v == md,
                "`{}` rounds a corner apart: {n}:{v}",
                r.selector
            );
        }
    }
    report(wrong);
}

/// Task 358, R22: the days sidebar has the page's background (`var(--bg)` or none, never
/// `--bg-2`) and keeps its right border (`var(--line)`). R23: a session's divider is its time
/// alone (no `::before`/`::after` of `.chat-session` or `.voice-started` paints, in any mode). R24:
/// one day is highlighted at a time, as the tables' add row: the shown day unless another is
/// hovered, then the hovered one alone; the background changes `ease-in-out`.
#[test]
fn the_days_sidebar_highlights_one_day() {
    let css = Sheet::at(&ALL, WIDE);
    let mut wrong = Vec::new();
    let days = format!("html{PAGE_HTML} body div.page main div.chat nav.chat-days");
    let fill = css.get(&path(&days), &BG);
    check!(
        wrong,
        matches!(
            fill.as_deref(),
            None | Some("var(--bg)" | "transparent" | "none")
        ),
        "the sidebar is filled with {fill:?}"
    );
    let border = css.get(&path(&days), &["border-right"]).unwrap_or_default();
    let ok = border.contains("var(--line)");
    check!(wrong, ok, "the sidebar's right border is {border}");
    for r in &Sheet::raw(&[VOICE, CHAT]).0 {
        let divider = r
            .last()
            .iter()
            .any(|x| x == ".chat-session" || x == ".voice-started");
        if !divider || !r.last().iter().any(|x| x == "::before" || x == "::after") {
            continue;
        }
        for p in [
            "background",
            "background-color",
            "border",
            "border-top",
            "border-bottom",
            "box-shadow",
        ] {
            let v = value(&r.decls, p);
            check!(
                wrong,
                matches!(v, None | Some("none" | "0" | "transparent")),
                "`{}` draws a line: {p}:{v:?}",
                r.selector
            );
        }
    }
    for (what, current, hovered, other, lit) in [
        ("the shown day, nothing hovered", true, false, false, true),
        ("the shown day, another hovered", true, false, true, false),
        ("the shown day, hovered", true, true, false, true),
        ("another day, hovered", false, true, false, true),
        ("another day, nothing hovered", false, false, false, false),
        ("another day, a third hovered", false, false, true, false),
    ] {
        let ol = if hovered || other {
            ":has(a:is(:hover,:focus-visible))"
        } else {
            ""
        };
        let a = format!(
            "{}{}",
            if current { "[aria-current]" } else { "" },
            if hovered { ":hover:focus-visible" } else { "" }
        );
        let link = path(&format!("{days} ol{ol} li a{a}"));
        let fill = css.get(&link, &BG);
        let shows = !matches!(
            fill.as_deref(),
            None | Some("none" | "transparent" | "var(--bg)" | "inherit" | "initial" | "unset")
        );
        check!(wrong, shows == lit, "{what}: filled {fill:?}");
    }
    let t = css
        .get(&path(&format!("{days} ol li a")), &["transition"])
        .unwrap_or_default();
    check!(
        wrong,
        t.contains("ease-in-out") && (t.contains("background") || t.contains("all")),
        "a day's background changes `{t}`, not ease-in-out"
    );
    report(wrong);
}

/// R61 (round 8): there is no status line, so no rule is left for one (`.voice-status`,
/// `[data-voice-status]`). Task 358, R33: round 3 removed the thinking row, so no rule of the voice
/// or chat sheet names `.voice-thinking`.
#[test]
fn no_rule_is_left_for_retired_parts() {
    let mut wrong = Vec::new();
    for r in &Sheet::raw(&[VOICE, CHAT]).0 {
        let s = &r.selector;
        let dead = ["voice-status", "data-voice-status", "voice-thinking"]
            .iter()
            .any(|d| s.contains(d));
        check!(wrong, !dead, "a rule is left for a retired part: `{s}`");
    }
    report(wrong);
}

/// Task 423, R4: the field's and the button's geometry is declared once, as custom properties that
/// voice.css and chat.css use: no rule of the composer's field, its box or the state word (naming
/// `.voice-compose`, `.voice-page-send` or `.voice-state`) states the text's height
/// (`--voice-text`), the button's room (`--voice-room`) or the line (`--voice-line`) as a literal
/// length, and the AI button is placed in the field (`.voice[data-open]`, `.voice[data-page]`)
/// through them: its `right` uses `var()` and no side of its place states the inset
/// (`--voice-inset`). The values are read from `:root` (task 423's 38, 36, 40 and 4px; task 446's
/// 54, 44, 56 and 12px).
#[test]
fn the_field_geometry_is_declared_once() {
    let mut wrong = Vec::new();
    let (css, root) = (Sheet::at(&ALL, WIDE), path("html"));
    let token = |n: &str| css.len(&root, Some(format!("var({n})").as_str()), WIDE.width);
    let literal = [
        token("--voice-text"),
        token("--voice-room"),
        token("--voice-line"),
    ];
    let inset = token("--voice-inset");
    for sheet in [VOICE, CHAT] {
        for r in &Sheet::raw(&[sheet]).0 {
            let s = &r.selector;
            let field = [".voice-compose", ".voice-page-send", ".voice-state"]
                .iter()
                .any(|c| s.contains(c));
            let place = s.contains(".voice[data-page") || s.contains(".voice[data-open]");
            for (n, v) in declarations(&r.decls) {
                if n.starts_with("--") {
                    continue;
                }
                let px = lengths_in(v);
                for l in px.iter().filter(|l| field && literal.contains(*l)) {
                    wrong.push(format!("{sheet} `{s}` {n}:{v}: {l}px is literal"));
                }
                check!(
                    wrong,
                    !(place && POSITION[..4].contains(&n) && px.contains(&inset)),
                    "{sheet} `{s}` {n}:{v}: the {inset}px inset is literal"
                );
                check!(
                    wrong,
                    !(place && n == "right") || v.contains("var("),
                    "{sheet} `{s}` right:{v} uses no custom property"
                );
            }
        }
    }
    report(wrong);
}

/// The reader reads right.
#[test]
fn the_readers_read_right() {
    let simple = simple_selectors(".voice[data-mode=\"mic\"] a.b:not([x],[y])::after");
    assert_eq!(
        simple.join(" "),
        ".voice [data-mode=mic] a .b :not([x],[y]) ::after"
    );
    assert_eq!(
        compounds(".a > .b  c:is(.d .e)"),
        [".a", ".b", "c:is(.d .e)"]
    );
    assert_eq!(specificity("#a .b:is(.c, #d) e::before"), (2, 1, 2));
    assert_eq!(specificity(":where(#a) .b:not(.c)"), (0, 2, 0));
    let css = Sheet::of(
        ".b{x:1}.a .b{x:2}.b:not([on]){x:3}.c .b{x:4!important}.x .y .b{z:1}.b::after{w:1}\
         .a{--v:5px}:root{--v:3px}[data-m=mic] .b{m:1}[data-m] .b{n:1}",
    );
    for (chain, p, want) in [
        ("html div.a p.b", "x", Some("3")),
        ("html div.a p.b[on]", "x", Some("2")),
        ("html div.c div.a p.b[on]", "x", Some("4")),
        ("html div.y div.x p.b", "z", None),
        ("html div.x div.y p.b", "z", Some("1")),
        ("html div[data-m=\"mic\"] p.b", "m", Some("1")),
        ("html div[data-m=text] p.b", "m", None),
        ("html div[data-m=text] p.b", "n", Some("1")),
        ("html p.b", "w", None),
    ] {
        assert_eq!(css.get(&path(chain), &[p]).as_deref(), want, "{chain} {p}");
    }
    let b = path("html div.a p.b");
    assert_eq!(css.var(&b, "--v").as_deref(), Some("5px"));
    assert_eq!(css.var(&path("html p.b"), "--v").as_deref(), Some("3px"));
    assert_eq!(
        css.len(&b, Some("calc(var(--v) * 2 + var(--w, 1px))"), 0.0),
        11.0
    );
    let hovered = ":not(:has(a:is(:hover,:focus-visible)))";
    assert!(holds(hovered, &El::of("ol")));
    assert!(!holds(
        hovered,
        &El::of("ol:has(a:is(:hover,:focus-visible))")
    ));
    assert!(holds(":root", &El::of("html")) && holds(":is(.a,[b])", &El::of("p[b=1]")));
    for (v, want) in [
        ("calc((100% - 8px) / 2 + 12px)", Some(203.0)),
        ("clamp(20px,5vw,72px)", Some(20.0)),
        ("min(46rem,calc(100% - 24px))", Some(366.0)),
        ("2rem foo", None),
    ] {
        assert_eq!(length(v, 390.0, &|_| None), want, "{v}");
    }
    for (d, side, want) in [
        ("padding:0 4px 14px", 2, "14px"),
        ("padding:0 4px 14px", 3, "4px"),
        ("padding:0 calc(1px + 2px)", 1, "calc(1px + 2px)"),
        ("padding:1px;padding-bottom:3px", 2, "3px"),
    ] {
        assert_eq!(box_side(d, "padding", side).as_deref(), Some(want), "{d}");
    }
    for (query, w, want) in [
        ("(max-width:700px)", PHONE, true),
        ("(max-width:700px)", WIDE, false),
        ("(pointer:coarse)", TOUCH, true),
        ("(pointer:coarse)", PHONE, false),
        ("(forced-colors:active)", WIDE, false),
        ("(max-width:900px),(max-height:600px)", WIDE, false),
    ] {
        assert_eq!(applies(&format!("@media{query}"), w), want, "{query}");
    }
    let forced = ".a{x:1}@media (forced-colors:active){.a{x:2}}";
    let kept = keep_media(forced, |q| applies(q, WIDE));
    assert_eq!(kept, ".a{x:1}@media (forced-colors:active){}");
    assert_eq!(media(forced, "forced-colors: active"), [".a{x:2}"]);
    assert_eq!(uncommented("a/* x */b"), "ab");
    for (v, want) in [
        ("color-mix(in srgb,var(--bg-2) 78%,transparent)", Some(78.0)),
        (
            "color-mix(in srgb, var(--accent), transparent 6%)",
            Some(94.0),
        ),
        ("var(--bg)", None),
    ] {
        assert_eq!(frost_share(v), want, "{v}");
    }
    assert_eq!(blur_px("saturate(1.4) blur(.75rem)"), Some(12.0));
    assert_eq!(
        saturations("blur(8px) saturate(90%) saturate(1.4)"),
        [0.9, 1.4]
    );
    let fade = "linear-gradient(transparent,#000 2px),linear-gradient(90deg,transparent,#000 16px)";
    assert_eq!(opaque_from_top(fade), Some(2.0));
    assert_eq!(
        opaque_from_top("linear-gradient(to top,transparent,#000 4px)"),
        None
    );
    assert!(fades_in_from_the_top(
        "linear-gradient(to bottom,transparent 0,#000 2rem)"
    ));
    assert!(!fades_in_from_the_top("linear-gradient(#000,transparent)"));
    assert_eq!(lengths_in("calc(100% - 1.25rem) 4px h2px"), [20.0, 4.0]);
    assert_eq!(
        transitioned("top .3s ease,width var(--slow)"),
        ["top", "width"]
    );
    let frames = keyframes("@keyframes voice-a{to{x:1}}@keyframes voice-b {}");
    assert_eq!(frames, ["voice-a", "voice-b"]);
    assert!(literal_colour("color", "#fff") && literal_colour("border", "1px solid rgb(0 0 0)"));
    assert!(!literal_colour("color", "var(--fg)") && !literal_colour("color", "#voice"));
}
