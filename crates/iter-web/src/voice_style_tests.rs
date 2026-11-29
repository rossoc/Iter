//! The AI button's and chat's rules, read from `ui/voice.css` as `focus_border_tests` reads the
//! controls' sheets. Task 351 (R3, R4, R6, R9, R12): the button rests at the top right and moves
//! into the open chat; the chat is fixed at the bottom, centred, opaque and faded by a mask, with
//! no border or shadow, agent bubbles left and user bubbles right, half the page when expanded,
//! taking the pointer only on its content; each activity animates, or shows still under reduced
//! motion. Kept from task 347 (R1, R3): hidden in the palette's preview frame, no colour that dark
//! mode cannot change, a forced-colors fallback, motion only for those who did not ask for less,
//! no native drag. 347's bottom-right and panel tests are replaced by the 351 ones.

use super::focus_border_tests::{rules, selectors, source, value};

const SHEET: &str = "ui/voice.css";

/// The declarations of the rule of `SHEET` whose selector list holds exactly `selector`.
fn rule(selector: &str) -> String {
    rules(&source(SHEET))
        .into_iter()
        .find(|(list, _)| selectors(list).iter().any(|s| s == selector))
        .map(|(_, d)| d)
        .unwrap_or_else(|| panic!("{SHEET}: no rule `{selector}`"))
}

/// The bodies of the `@media` blocks of `css` whose query contains `query` (spaces ignored).
fn media(css: &str, query: &str) -> Vec<String> {
    let wanted = query.replace(' ', "");
    let mut out = Vec::new();
    for (at, _) in css.match_indices("@media") {
        let Some(open) = css[at..].find('{').map(|i| at + i) else {
            continue;
        };
        if !css[at..open].replace(' ', "").contains(&wanted) {
            continue;
        }
        let mut depth = 0;
        for (i, c) in css[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        out.push(css[open + 1..open + i].to_string());
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// `css` with the `@media` blocks whose query contains `query` cut out.
fn without_media(css: &str, query: &str) -> String {
    let mut rest = css.to_string();
    for body in media(css, query) {
        rest = rest.replacen(&body, "", 1);
    }
    rest
}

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

/// A literal colour: `#abc`, `#aabbcc`, `rgb(`, `rgba(`, `hsl(`, `hsla(`, or a named one in a
/// colour property.
fn literal_colours(css: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (i, _) in css.match_indices('#') {
        let hex: String = css[i + 1..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        let after = css[i + 1 + hex.len()..].chars().next().unwrap_or(';');
        if matches!(hex.len(), 3 | 4 | 6 | 8) && !after.is_alphanumeric() && after != '-' {
            found.push(format!("#{hex}"));
        }
    }
    for f in ["rgb(", "rgba(", "hsl(", "hsla("] {
        if css.contains(f) {
            found.push(f.to_string());
        }
    }
    for (_, declarations) in rules(css) {
        for property in [
            "color",
            "background",
            "background-color",
            "border-color",
            "fill",
        ] {
            if let Some(v) = value(&declarations, property)
                && matches!(v, "white" | "black" | "red" | "blue" | "gray" | "grey")
            {
                found.push(format!("{property}:{v}"));
            }
        }
    }
    found
}

// ---- task 351: the button at rest and in the chat, the faded chat, the activity ---------------

/// The rules of `SHEET` (comments removed) with a selector for which `pick` holds, as
/// `(selector, declarations)`, one per matching selector.
fn rules_where(pick: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    rules(&uncommented(&source(SHEET)))
        .into_iter()
        .flat_map(|(list, d)| {
            selectors(&list)
                .into_iter()
                .filter(|s| pick(s))
                .map(move |s| (s, d.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The first value of `property` among `found`, with its selector.
fn first_value(found: &[(String, String)], property: &str) -> Option<(String, String)> {
    found
        .iter()
        .find_map(|(s, d)| value(d, property).map(|v| (s.clone(), v.to_string())))
}

/// R3 (351; replaces 347's bottom-right test): with the chat closed `.voice` rests fixed at the
/// top right, in the bar's corner (pinned by `top` and `right`, not by `bottom` or `left`), above
/// the toasts (`z-index` over 40). Fails today: it sits at the bottom right.
#[test]
fn the_button_rests_fixed_at_the_top_right_above_the_toasts() {
    let voice = rule(".voice");
    assert_eq!(value(&voice, "position"), Some("fixed"), ".voice: {voice}");
    for side in ["right", "top"] {
        let v = value(&voice, side).unwrap_or_else(|| panic!(".voice sets no {side}: {voice}"));
        assert_ne!(v, "auto", ".voice: {side}:auto");
    }
    for side in ["left", "bottom", "inset"] {
        assert!(
            matches!(value(&voice, side), None | Some("auto")),
            ".voice is pinned by {side}: {voice}"
        );
    }
    let z: i32 = value(&voice, "z-index")
        .unwrap_or_else(|| panic!(".voice sets no z-index: {voice}"))
        .parse()
        .expect("a number");
    assert!(z > 40, ".voice z-index {z} is under the toasts (40)");
}

/// R3: the bar leaves room for the resting button: a `.bar` rule (in `ui/frame.css` or this
/// sheet) sets `padding-right` (or `padding-inline-end`), so the button never covers the search
/// button. Fails today: the bar's padding is the same on both sides.
#[test]
fn the_bar_leaves_room_for_the_resting_button() {
    let found = [SHEET, "ui/frame.css"].iter().any(|sheet| {
        rules(&uncommented(&source(sheet)))
            .into_iter()
            .any(|(list, d)| {
                selectors(&list).iter().any(|s| s == ".bar")
                    && ["padding-right", "padding-inline-end"]
                        .iter()
                        .any(|p| value(&d, p).is_some_and(|v| v != "0" && v != "0px"))
            })
    });
    assert!(
        found,
        "no `.bar{{padding-right:...}}` in {SHEET} or ui/frame.css: the resting button covers the bar's end"
    );
}

/// R3: with the chat open (`#voice[data-open]`, set by `voice.js`) the button sits at the bottom
/// right, inside the chat: a rule under `.voice[data-open]` pins it by `bottom` and `right`.
/// Fails today: no `[data-open]` rule.
#[test]
fn the_open_chat_takes_the_button_to_its_bottom_right() {
    let open = rules_where(|s| s.starts_with(".voice[data-open]"));
    assert!(!open.is_empty(), "{SHEET}: no `.voice[data-open]` rule");
    let bottom = first_value(&open, "bottom");
    assert!(
        bottom.as_ref().is_some_and(|(_, v)| v != "auto"),
        "{SHEET}: no `.voice[data-open]` rule pins the button by its bottom: {open:?}"
    );
    let top = first_value(&open, "top");
    assert!(
        top.as_ref().is_some_and(|(_, v)| v == "auto")
            || open
                .iter()
                .any(|(s, d)| { s.contains(".voice-button") && value(d, "position").is_some() }),
        "{SHEET}: with the chat open the button still hangs from the top: {open:?}"
    );
    assert!(
        first_value(&open, "right").is_some(),
        "{SHEET}: no `.voice[data-open]` rule places the button at the right: {open:?}"
    );
}

/// The rules for the chat itself and its faded background (`.voice-chat`, its `::before` or
/// `::after`).
fn chat_rules() -> Vec<(String, String)> {
    rules_where(|s| {
        matches!(
            s,
            ".voice-chat" | ".voice-chat::before" | ".voice-chat::after"
        )
    })
}

/// R4: the chat is fixed at the bottom, centred (`left:50%` and a `translateX(-50%)`, or equal
/// `left` and `right`), and never reaches the top (no `inset`, no `top:0`). Fails today: there is
/// no `.voice-chat`.
#[test]
fn the_chat_is_fixed_at_the_bottom_and_centred() {
    let chat = rule(".voice-chat");
    assert_eq!(
        value(&chat, "position"),
        Some("fixed"),
        ".voice-chat: {chat}"
    );
    assert!(
        value(&chat, "bottom").is_some_and(|v| v != "auto"),
        ".voice-chat is not pinned by its bottom: {chat}"
    );
    assert_eq!(
        value(&chat, "inset"),
        None,
        ".voice-chat covers the page: {chat}"
    );
    assert!(
        !matches!(value(&chat, "top"), Some("0" | "0px")),
        ".voice-chat reaches the top: {chat}"
    );
    let left = value(&chat, "left");
    let right = value(&chat, "right");
    let translated = value(&chat, "transform")
        .or(value(&chat, "translate"))
        .is_some_and(|t| t.contains("-50%"));
    let centred = (left == Some("50%") && translated)
        || (left.is_some() && left == right)
        || value(&chat, "inset-inline").is_some();
    assert!(centred, ".voice-chat is not centred: {chat}");
}

/// R4: the chat draws no rectangle: no border and no box shadow on it or its pseudo-elements.
/// Round 3 (R24) adapted it (it was `the_chat_is_opaque_and_fades_out_without_a_rectangle`): the
/// opaque, faded white moved from one layer behind the chat to a halo round each message, so the
/// background and the mask are asked of the halo (`each_message_has_a_horizontal_halo`), not here.
#[test]
fn the_chat_draws_no_rectangle() {
    let chat = chat_rules();
    assert!(!chat.is_empty(), "{SHEET}: no `.voice-chat` rule");
    let plain = rule(".voice-chat");
    assert!(
        matches!(value(&plain, "border"), None | Some("0" | "none")),
        ".voice-chat has a border: {plain}"
    );
    for (selector, d) in &chat {
        assert!(
            matches!(value(d, "box-shadow"), None | Some("none")),
            "`{selector}` draws a rectangular shadow: {d}"
        );
    }
}

/// R4: the agent's bubble sits at the start (left) and the user's at the end (right):
/// `justify-self`/`align-self` `start`/`flex-start` or `margin-right:auto` for `.voice-bubble.iter`,
/// the mirror for `.voice-bubble.user`. Fails today: no bubbles.
#[test]
fn the_agent_speaks_on_the_left_and_the_user_on_the_right() {
    fn side(selector: &str) -> Option<&'static str> {
        let found = rules_where(|s| s == selector);
        for (_, d) in &found {
            for p in [
                "justify-self",
                "align-self",
                "margin-left",
                "margin-right",
                "margin-inline-start",
                "margin-inline-end",
            ] {
                match (p, value(d, p)) {
                    ("justify-self" | "align-self", Some("start" | "flex-start" | "left")) => {
                        return Some("start");
                    }
                    ("justify-self" | "align-self", Some("end" | "flex-end" | "right")) => {
                        return Some("end");
                    }
                    ("margin-right" | "margin-inline-end", Some("auto")) => return Some("start"),
                    ("margin-left" | "margin-inline-start", Some("auto")) => return Some("end"),
                    _ => {}
                }
            }
        }
        None
    }
    assert_eq!(
        side(".voice-bubble.iter"),
        Some("start"),
        "{SHEET}: the agent's bubble is not on the left"
    );
    assert_eq!(
        side(".voice-bubble.user"),
        Some("end"),
        "{SHEET}: the user's bubble is not on the right"
    );
}

/// R6: scrolled back (`.voice-chat[data-expanded]`, set by `voice.js`) the chat takes the bottom
/// half of the page: its `height` (or `max-height`) is `50vh` (or `50dvh`). Fails today: no rule.
#[test]
fn the_expanded_chat_takes_half_the_page() {
    let expanded = rules_where(|s| s.starts_with(".voice-chat[data-expanded]"));
    let half = expanded.iter().any(|(_, d)| {
        ["height", "max-height"]
            .iter()
            .any(|p| value(d, p).is_some_and(|v| v.contains("50vh") || v.contains("50dvh")))
    });
    assert!(
        half,
        "{SHEET}: no `.voice-chat[data-expanded]{{height:50vh}}`: {expanded:?}"
    );
}

/// R12: the chat lets the page under it be used: `.voice-chat` (and so its faded area) has
/// `pointer-events:none`, and only its bubbles, its composer and its buttons take the pointer
/// back (`pointer-events:auto`). Fails today: no chat; 347's panel catches every click on it.
#[test]
fn only_the_chats_content_takes_the_pointer() {
    let chat = rule(".voice-chat");
    assert_eq!(
        value(&chat, "pointer-events"),
        Some("none"),
        ".voice-chat catches the pointer over the page: {chat}"
    );
    let auto = rules_where(|_| true)
        .into_iter()
        .filter(|(_, d)| value(d, "pointer-events") == Some("auto"))
        .map(|(s, _)| s)
        .collect::<Vec<_>>();
    for (what, wanted) in [
        ("the bubbles", &[".voice-bubble"][..]),
        ("the composer", &[".voice-compose"][..]),
        (
            "the buttons",
            &["button", ".voice-close", ".voice-collapse"][..],
        ),
    ] {
        assert!(
            auto.iter()
                .any(|s| s.contains(".voice") && wanted.iter().any(|w| s.contains(w))),
            "{SHEET}: {what} do not take the pointer back (pointer-events:auto): {auto:?}"
        );
    }
}

/// The names of the `@keyframes` of `css`.
fn keyframes(css: &str) -> Vec<String> {
    css.match_indices("@keyframes")
        .filter_map(|(at, k)| {
            let rest = &css[at + k.len()..];
            let name = rest[..rest.find('{')?].trim();
            (!name.is_empty()).then(|| name.to_string())
        })
        .collect()
}

/// R9: the button shows what the agent does (`#voice[data-activity]`): listening, thinking and
/// talking each animate, inside `prefers-reduced-motion:no-preference`, with its own `@keyframes`
/// of this sheet (three different ones); idle never animates. Fails today: no activity rules.
#[test]
fn each_activity_has_its_own_animation() {
    let css = uncommented(&source(SHEET));
    let defined = keyframes(&css);
    let moving: Vec<(String, String)> = media(&css, "prefers-reduced-motion:no-preference")
        .iter()
        .flat_map(|b| rules(b))
        .collect();
    let mut names = Vec::new();
    for activity in ["listening", "thinking", "talking"] {
        let marker = format!("[data-activity=\"{activity}\"]");
        let animation = moving.iter().find_map(|(list, d)| {
            selectors(list)
                .iter()
                .any(|s| s.contains(&marker))
                .then(|| value(d, "animation").or(value(d, "animation-name")))
                .flatten()
        });
        let animation = animation.unwrap_or_else(|| {
            panic!("{SHEET}: no animation for {marker} inside prefers-reduced-motion:no-preference")
        });
        let name = defined
            .iter()
            .find(|k| animation.split([' ', ',']).any(|w| w == k.as_str()))
            .unwrap_or_else(|| {
                panic!("{SHEET}: {marker} animates with `{animation}`, no @keyframes of this sheet: {defined:?}")
            });
        names.push(name.clone());
    }
    let mut distinct = names.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        3,
        "{SHEET}: listening, thinking and talking share an animation: {names:?}"
    );
    for (list, d) in rules(&css) {
        if list.contains("[data-activity=\"idle\"]") {
            assert!(
                value(&d, "animation").is_none() && value(&d, "animation-name").is_none(),
                "{SHEET}: idle animates: {list}"
            );
        }
    }
}

/// R9: for those who asked for less motion each activity still shows, as a static colour or ring:
/// outside `prefers-reduced-motion:no-preference` a rule for each of listening, thinking and
/// talking sets a `box-shadow`, `outline`, `border-color`, `background` or `color`. Fails today:
/// no activity rules.
#[test]
fn each_activity_shows_without_motion() {
    let css = uncommented(&source(SHEET));
    let still = without_media(&css, "prefers-reduced-motion:no-preference");
    for activity in ["listening", "thinking", "talking"] {
        let marker = format!("[data-activity=\"{activity}\"]");
        let shows = rules(&still).into_iter().any(|(list, d)| {
            selectors(&list).iter().any(|s| s.contains(&marker))
                && [
                    "box-shadow",
                    "outline",
                    "border-color",
                    "background",
                    "background-color",
                    "color",
                ]
                .iter()
                .any(|p| value(&d, p).is_some())
        });
        assert!(
            shows,
            "{SHEET}: with reduced motion {marker} shows nothing (no static colour or ring)"
        );
    }
}

/// R1: inside the palette's preview frame (`.in-preview`, set by `search.js`) the button and its
/// panel are hidden, as the bar and the palette are.
#[test]
fn the_voice_button_is_hidden_in_the_preview_frame() {
    let mut hidden = false;
    for sheet in [SHEET, "ui/search.css"] {
        for (list, declarations) in rules(&source(sheet)) {
            if selectors(&list).iter().any(|s| s == ".in-preview .voice")
                && value(&declarations, "display") == Some("none")
            {
                hidden = true;
            }
        }
    }
    assert!(
        hidden,
        "no `.in-preview .voice{{display:none}}` in {SHEET} or ui/search.css"
    );
}

/// The custom properties (`--name: value`) a stylesheet text defines, with their values.
fn custom_properties(css: &str) -> Vec<(String, String)> {
    rules(css)
        .into_iter()
        .flat_map(|(_, d)| {
            d.split(';')
                .filter_map(|decl| {
                    let (name, value) = decl.split_once(':')?;
                    let name = name.trim();
                    name.starts_with("--")
                        .then(|| (name.to_string(), value.trim().to_string()))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `css` without its custom property declarations (`--name: value` up to `;` or `}`); a `var(--x)`
/// stays.
fn strip_custom_properties(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(at) = rest.find("--") {
        let before = rest[..at].trim_end();
        let starts_declaration = before.is_empty() || before.ends_with(['{', ';']);
        if !starts_declaration {
            out.push_str(&rest[..at + 2]);
            rest = &rest[at + 2..];
            continue;
        }
        out.push_str(&rest[..at]);
        let end = rest[at..].find([';', '}']).map_or(rest.len(), |i| at + i);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// R1, R3: outside a `prefers-color-scheme:dark` block the sheet's rules name no literal colour,
/// only variables; a variable of its own given a literal colour (as `toast.css` does) is given
/// another inside a dark-mode block. So nothing stays light in the dark.
#[test]
fn the_voice_sheet_has_no_colour_dark_mode_cannot_change() {
    let css = without_masks(&uncommented(&source(SHEET)));
    let light = without_media(&css, "prefers-color-scheme:dark");
    let own: Vec<(String, String)> = custom_properties(&light);
    let found = literal_colours(&strip_custom_properties(&light));
    assert!(
        found.is_empty(),
        "{SHEET}: literal colours outside a dark-mode block: {found:?}"
    );
    let dark: Vec<String> = media(&css, "prefers-color-scheme:dark")
        .iter()
        .flat_map(|b| custom_properties(b))
        .map(|(n, _)| n)
        .collect();
    for (name, v) in &own {
        if !literal_colours(&format!(".x{{color:{v}}}")).is_empty() {
            assert!(
                dark.contains(name),
                "{SHEET}: {name} is {v} in light mode and nothing in dark mode"
            );
        }
    }
}

/// `css` without its mask declarations (`mask`, `mask-image` and their `-webkit-` forms, up to `;`
/// or `}`): a mask's colours are only its alpha (351's chat fades through one), not a colour the
/// page shows.
fn without_masks(css: &str) -> String {
    let mut out = css.to_string();
    for property in [
        "-webkit-mask-image:",
        "-webkit-mask:",
        "mask-image:",
        "mask:",
    ] {
        while let Some(at) = out.find(property) {
            let end = out[at..].find([';', '}']).map_or(out.len(), |i| at + i);
            out.replace_range(at..end, "");
        }
    }
    out
}

/// The readers of the checks above find what they should (passes today).
#[test]
fn the_sheet_readers_read_right() {
    assert_eq!(
        strip_custom_properties(":root{--a:#fff;--b: #000}.x{color:var(--a)}"),
        ":root{;}.x{color:var(--a)}"
    );
    assert_eq!(
        literal_colours(".a{color:#fff}.b{background:rgb(0,0,0)}"),
        ["#fff", "rgb("]
    );
    assert!(literal_colours(".a{color:var(--fg);border:1px solid var(--line)}").is_empty());
    assert!(literal_colours("#voice-panel{color:var(--fg)}").is_empty());
    assert_eq!(
        without_media(
            ".a{x:1}@media (prefers-color-scheme:dark){.a{color:#000}}",
            "prefers-color-scheme:dark"
        ),
        ".a{x:1}@media (prefers-color-scheme:dark){}"
    );
    assert_eq!(
        media(
            "@media (forced-colors:active){.voice{border:1px solid}}",
            "forced-colors: active"
        ),
        [".voice{border:1px solid}"]
    );
    assert_eq!(uncommented("a/* x */b"), "ab");
    assert_eq!(
        without_masks(
            ".a{mask-image:linear-gradient(#000,transparent);-webkit-mask-image:radial-gradient(#000 1%,transparent);color:var(--fg)}"
        ),
        ".a{;;color:var(--fg)}"
    );
    assert_eq!(
        keyframes("@keyframes voice-a{to{x:1}}@keyframes voice-b {}"),
        ["voice-a", "voice-b"]
    );
}

/// R1, R3: in forced-colors mode (where backgrounds are dropped) the round button and the dots
/// keep a visible edge: the sheet has a `forced-colors:active` block that gives them a border or an
/// outline.
#[test]
fn the_voice_sheet_has_a_forced_colors_fallback() {
    let css = uncommented(&source(SHEET));
    let blocks = media(&css, "forced-colors:active");
    assert!(
        !blocks.is_empty(),
        "{SHEET}: no @media (forced-colors:active) block"
    );
    let edges = blocks.iter().flat_map(|b| rules(b)).any(|(list, d)| {
        list.contains("voice")
            && (value(&d, "border").is_some()
                || value(&d, "outline").is_some()
                || value(&d, "border-color").is_some())
    });
    assert!(
        edges,
        "{SHEET}: the forced-colors block gives the button no border: {blocks:?}"
    );
}

/// R2, R3: the pie's fan and the panel's opening may move, but only inside
/// `prefers-reduced-motion:no-preference`: outside it no `animation` and no `transition` that
/// moves (base.css already zeroes transitions under `reduce`, not animations).
#[test]
fn the_voice_motion_respects_reduced_motion() {
    let css = uncommented(&source(SHEET));
    let still = without_media(&css, "prefers-reduced-motion:no-preference");
    for (selector, declarations) in rules(&still) {
        for property in ["animation", "animation-name"] {
            assert_eq!(
                value(&declarations, property),
                None,
                "{SHEET}: `{selector}` animates outside prefers-reduced-motion:no-preference"
            );
        }
        if let Some(t) = value(&declarations, "transition") {
            assert!(
                !t.contains("transform") && !t.contains("all"),
                "{SHEET}: `{selector}` moves ({t}) outside prefers-reduced-motion:no-preference"
            );
        }
    }
}

/// R12 (round 2): WebKit drags a link (and its icon) natively on a press-and-move unless the CSS
/// says `-webkit-user-drag: none`; the voice button's rule says it. Fails today: it does not.
#[test]
fn the_button_is_not_dragged_natively() {
    let css = uncommented(&source(SHEET));
    let found = rules(&css).into_iter().any(|(list, declarations)| {
        selectors(&list)
            .iter()
            .any(|s| s.starts_with(".voice-button"))
            && value(&declarations, "-webkit-user-drag") == Some("none")
    });
    assert!(
        found,
        "{SHEET}: no `.voice-button` rule with -webkit-user-drag:none"
    );
}

// ---- task 351, round 2: a white core, the pie under the bar, the badge off the ring ------------

/// A length in px as a number: `0`, `12px`, `-5.5px`; `None` for anything else.
fn px_of(v: &str) -> Option<f64> {
    let v = v.trim();
    if v == "0" {
        return Some(0.0);
    }
    v.strip_suffix("px")?.trim().parse().ok()
}

/// `SHEET` (comments removed) without its narrow-screen blocks: the desktop cascade.
fn desktop() -> String {
    without_media(&uncommented(&source(SHEET)), "max-width")
}

/// The value of `property` the last rule for exactly `selector` (among `css`'s) gives it.
fn last_value(css: &str, selector: &str, property: &str) -> Option<String> {
    rules(css)
        .into_iter()
        .filter(|(list, _)| selectors(list).iter().any(|s| s == selector))
        .filter_map(|(_, d)| value(&d, property).map(str::to_string))
        .next_back()
}

/// The custom properties `sheet` gives, in light mode (`dark` false) or dark mode, the last
/// definition of each winning; in dark mode the light ones stand where dark gives none.
fn tokens(sheet: &str, dark: bool) -> Vec<(String, String)> {
    let css = uncommented(&source(sheet));
    let mut out = custom_properties(&without_media(&css, "prefers-color-scheme:dark"));
    if dark {
        out.extend(
            media(&css, "prefers-color-scheme:dark")
                .iter()
                .flat_map(|b| custom_properties(b)),
        );
    }
    out
}

/// `colour` with `var(--x)` replaced by what `--x` is, in this sheet first and then in `base.css`,
/// until a value that is not a plain `var(...)`.
fn resolve(colour: &str, dark: bool) -> String {
    let mut v = colour.trim().to_string();
    for _ in 0..6 {
        let Some(inner) = v.strip_prefix("var(").and_then(|r| r.strip_suffix(')')) else {
            return v;
        };
        let name = inner.split(',').next().unwrap_or(inner).trim().to_string();
        let found = [SHEET, "base.css"].iter().find_map(|sheet| {
            tokens(sheet, dark)
                .into_iter()
                .filter(|(n, _)| *n == name)
                .map(|(_, v)| v)
                .next_back()
        });
        v = found.unwrap_or_else(|| panic!("{name} is defined in neither {SHEET} nor base.css"));
    }
    v
}

/// The relative luminance of a `#rgb` / `#rrggbb` colour (`white` too).
fn luminance(colour: &str) -> Option<f64> {
    let c = colour.trim().to_ascii_lowercase();
    let hex = if c == "white" {
        "ffffff".to_string()
    } else {
        c.strip_prefix('#')?.to_string()
    };
    let hex = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex,
        _ => return None,
    };
    let channel = |i: usize| -> Option<f64> {
        let v = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).ok()?) / 255.0;
        Some(if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        })
    };
    Some(0.2126 * channel(0)? + 0.7152 * channel(2)? + 0.0722 * channel(4)?)
}

// ---- round 3 (R24) replaces round 2's single white core (R13, R16) ------------------------------
//
// Round 2's `the_chat_core_is_white_in_light_and_lifted_in_dark`, `only_what_lies_beyond_the_core_fades`
// and `the_core_takes_the_pointer_and_the_rim_does_not` asked for one opaque white core behind the
// list and the composer, faded at its rim. The user saw a large white area above the latest
// message; R24 replaces it with a white halo hugging each message. They are replaced by
// `each_message_has_a_horizontal_halo`, `the_halo_is_white_in_light_and_lifted_in_dark`,
// `no_white_area_spreads_above_the_messages` and `the_halos_take_the_pointer_and_the_gaps_do_not`.

/// The top-level comma-separated parts of a value (`a, f(b, c), d` is three).
fn top_level_parts(v: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0usize, 0);
    for (i, c) in v.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(v[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(v[start..].trim());
    out
}

/// The arguments of the first `linear-gradient(...)` in `v`, split at the top level.
fn linear_gradient(v: &str) -> Option<Vec<String>> {
    let at = v.find("linear-gradient(")? + "linear-gradient(".len();
    let mut depth = 1usize;
    let end = v[at..].char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + i);
                }
            }
            _ => {}
        }
        None
    })?;
    Some(
        top_level_parts(&v[at..end])
            .into_iter()
            .map(str::to_string)
            .collect(),
    )
}

/// Whether `v` holds a linear gradient that runs left to right (or right to left).
fn horizontal_gradient(v: &str) -> bool {
    linear_gradient(v).is_some_and(|parts| {
        parts.first().is_some_and(|d| {
            matches!(
                d.as_str(),
                "to right" | "to left" | "90deg" | "270deg" | "-90deg"
            )
        })
    })
}

/// How far a pseudo-element reaches out of its box, from its `inset` or `top`/`right`/`bottom`/
/// `left` in px: `(left, right, top, bottom)`, positive outwards; `None` where unset or not px.
fn pseudo_reach(d: &str) -> [Option<f64>; 4] {
    let mut sides = [None; 4];
    if let Some(inset) = value(d, "inset") {
        let v: Vec<Option<f64>> = inset.split_whitespace().map(px_of).collect();
        let (t, r, b, l) = match v.as_slice() {
            [a] => (*a, *a, *a, *a),
            [a, b] => (*a, *b, *a, *b),
            [a, b, c] => (*a, *b, *c, *b),
            [a, b, c, e] => (*a, *b, *c, *e),
            _ => (None, None, None, None),
        };
        sides = [l, r, t, b];
    }
    for (i, p) in ["left", "right", "top", "bottom"].iter().enumerate() {
        if let Some(v) = value(d, p) {
            sides[i] = px_of(v);
        }
    }
    sides.map(|s| s.map(|v| -v))
}

/// The shadows of a `box-shadow` as `(x, y, blur, spread, the rest)`.
fn shadows(v: &str) -> Vec<(f64, f64, f64, f64, String)> {
    top_level_parts(v)
        .into_iter()
        .filter(|p| !p.contains("inset"))
        .map(|p| {
            let words: Vec<&str> = p.split_whitespace().collect();
            let lengths: Vec<f64> = words.iter().filter_map(|w| px_of(w)).collect();
            let rest: Vec<&str> = words.into_iter().filter(|w| px_of(w).is_none()).collect();
            let get = |i: usize| lengths.get(i).copied().unwrap_or(0.0);
            (get(0), get(1), get(2), get(3), rest.join(" "))
        })
        .collect()
}

/// A message's halo, as found: the rule's selector and the declaration that gives its colour.
struct Halo {
    selector: String,
    colour: String,
}

/// The halos round the messages, and why each candidate that is not one fails. A halo is on a
/// rule for a bubble (`.voice-bubble`, a side of it or its row `.voice-list > li`):
/// - a `::before`/`::after` with a horizontal `linear-gradient` background (or a background under
///   a horizontal gradient mask) that reaches 4-24px out at the left and the right, and less above
///   and below than at the sides; or
/// - a `box-shadow` on the bubble with shadows cast to both sides (x offsets of both signs, each
///   larger than its y offset), none reaching more than 24px.
fn halos() -> (Vec<Halo>, Vec<String>) {
    let (mut found, mut not) = (Vec::new(), Vec::new());
    let candidates = rules_where(|s| {
        s.contains(".voice-bubble")
            || s.contains(".voice-list > li")
            || s.contains(".voice-list>li")
    });
    for (selector, d) in candidates {
        let pseudo = selector.ends_with("::before") || selector.ends_with("::after");
        if pseudo {
            let background = value(&d, "background").or(value(&d, "background-image"));
            let mask = ["mask-image", "-webkit-mask-image", "mask", "-webkit-mask"]
                .iter()
                .find_map(|p| value(&d, p));
            let Some(background) = background else {
                continue;
            };
            if !horizontal_gradient(background) && !mask.is_some_and(horizontal_gradient) {
                not.push(format!("{selector}: not a horizontal gradient"));
                continue;
            }
            let [l, r, t, b] = pseudo_reach(&d);
            let (Some(l), Some(r)) = (l, r) else {
                not.push(format!("{selector}: no left/right reach in px"));
                continue;
            };
            let side = l.min(r);
            let up = t.unwrap_or(0.0).max(b.unwrap_or(0.0));
            if !(4.0..=24.0).contains(&side) || up >= side {
                not.push(format!(
                    "{selector}: reaches {l}px/{r}px at the sides and {up}px above or below"
                ));
                continue;
            }
            found.push(Halo {
                selector,
                colour: background.to_string(),
            });
        } else if let Some(shadow) = value(&d, "box-shadow") {
            let cast = shadows(shadow);
            let coloured: Vec<_> = cast.iter().filter(|s| s.4.contains("var(--")).collect();
            let left = coloured.iter().any(|s| s.0 < 0.0 && s.0.abs() > s.1.abs());
            let right = coloured.iter().any(|s| s.0 > 0.0 && s.0.abs() > s.1.abs());
            let reach = shadow_reach(shadow);
            if left && right && reach <= 24.0 {
                found.push(Halo {
                    selector,
                    colour: shadow.to_string(),
                });
            } else {
                not.push(format!(
                    "{selector}: box-shadow {shadow} is not cast to both sides within 24px"
                ));
            }
        }
    }
    (found, not)
}

/// R24 (round 3): each message has its own opaque halo hugging it horizontally: a pseudo-element
/// with a horizontal gradient a few px wider than the bubble at each side (and less above and
/// below), or shadows cast to both sides, on a rule for the bubbles. Fails today: the white is one
/// layer behind the whole chat (`.voice-chat::before`), the bubbles have none.
#[test]
fn each_message_has_a_horizontal_halo() {
    let (found, not) = halos();
    assert!(
        !found.is_empty(),
        "{SHEET}: no bubble has a horizontal halo; candidates: {not:?}"
    );
}

/// The first `var(--x)` of a value, as `var(--x)`.
fn first_var(v: &str) -> Option<String> {
    let at = v.find("var(--")?;
    let end = at + v[at..].find(')')?;
    Some(v[at..=end].to_string())
}

/// R24 (round 3; replaces round 2's `the_chat_core_is_white_in_light_and_lifted_in_dark`): the
/// halo's colour (the first `var(--x)` of its gradient or shadow, resolved in this sheet and then
/// base.css) is pure white in the light theme and, in the dark theme, a lifted surface: another
/// colour, lighter than the dark `--bg`. Fails today: no halo.
#[test]
fn the_halo_is_white_in_light_and_lifted_in_dark() {
    let (found, not) = halos();
    let halo = found
        .first()
        .unwrap_or_else(|| panic!("{SHEET}: no halo; candidates: {not:?}"));
    let colour = first_var(&halo.colour).unwrap_or_else(|| {
        panic!(
            "{SHEET}: `{}`'s colour names no variable: {}",
            halo.selector, halo.colour
        )
    });
    let light = resolve(&colour, false);
    assert!(
        matches!(
            light.to_ascii_lowercase().as_str(),
            "#fff" | "#ffffff" | "white"
        ),
        "{SHEET}: the halo is {colour} = {light} in light mode, not white"
    );
    let dark = resolve(&colour, true);
    let page = resolve("var(--bg)", true);
    let lifted = match (luminance(&dark), luminance(&page)) {
        (Some(halo), Some(page)) => halo > page,
        _ => {
            dark.starts_with("color-mix(")
                && dark.contains("var(--bg)")
                && ["#fff", "white", "var(--fg)"]
                    .iter()
                    .any(|w| dark.contains(w))
        }
    };
    assert!(
        lifted,
        "{SHEET}: in dark mode the halo is {dark}, not lighter than the page's --bg ({page})"
    );
}

/// R24 (round 3; replaces round 2's `only_what_lies_beyond_the_core_fades`): no white area spreads
/// above the latest message: the chat, its `::before`/`::after`, its core and its list (compact or
/// expanded) have no background. Fails today: `.voice-chat::before` and `.voice-core` are white.
#[test]
fn no_white_area_spreads_above_the_messages() {
    let areas = rules_where(|s| {
        let s = s.trim_end_matches("::before").trim_end_matches("::after");
        let last = s.rsplit(' ').next().unwrap_or(s);
        let base = last.split('[').next().unwrap_or(last);
        matches!(base, ".voice-chat" | ".voice-core" | ".voice-list") && !s.contains("voice-page")
    });
    for (selector, d) in &areas {
        for p in ["background", "background-color", "background-image"] {
            if let Some(v) = value(d, p) {
                assert!(
                    matches!(v, "none" | "transparent"),
                    "`{selector}` paints an area behind the chat ({p}:{v}), not a halo round each message"
                );
            }
        }
    }
}

/// R24 (round 3; replaces round 2's `the_core_takes_the_pointer_and_the_rim_does_not`): what is
/// white takes the pointer and the rest lets it through to the page: the compact core and list
/// (transparent now) do not set `pointer-events:auto`, the chat keeps `pointer-events:none`, and no
/// halo sets `pointer-events:none` (the bubble's own `auto` covers its halo). Fails today: the
/// core takes the pointer.
#[test]
fn the_halos_take_the_pointer_and_the_gaps_do_not() {
    assert_eq!(
        value(&rule(".voice-chat"), "pointer-events"),
        Some("none"),
        ".voice-chat catches the pointer"
    );
    for (selector, d) in rules_where(|s| {
        (s.ends_with(".voice-core") || s.ends_with(".voice-list")) && !s.contains("[data-expanded]")
    }) {
        assert_ne!(
            value(&d, "pointer-events"),
            Some("auto"),
            "`{selector}` takes the pointer over the page where nothing is drawn"
        );
    }
    let (found, not) = halos();
    assert!(!found.is_empty(), "{SHEET}: no halo; candidates: {not:?}");
    for halo in found {
        let d = rule_of(&halo.selector);
        assert_ne!(
            value(&d, "pointer-events"),
            Some("none"),
            "`{}`: the halo lets the pointer through",
            halo.selector
        );
    }
}

/// The declarations of the last rule of `SHEET` (comments removed) for exactly `selector`.
fn rule_of(selector: &str) -> String {
    rules_where(|s| s == selector)
        .into_iter()
        .map(|(_, d)| d)
        .next_back()
        .unwrap_or_default()
}

/// The bar's height on a wide screen (`--bar-h` in base.css), in px.
fn bar_height() -> f64 {
    let css = uncommented(&source("base.css"));
    let wide = without_media(&css, "max-width");
    custom_properties(&wide)
        .into_iter()
        .find(|(n, _)| n == "--bar-h")
        .and_then(|(_, v)| px_of(&v))
        .expect("base.css: --bar-h in px")
}

/// R15 (round 2): around the resting button (`data-place="top"`, the default) the pie fans out
/// below the bar, so no dot covers Search or the nav: for each of chat, talk and open, the top of
/// `.voice` plus the pie's and the dot's own `top` (the top place's rules over the default ones)
/// is at least the bar's height. Fails today: Chat sits level with the button, over Search.
#[test]
fn the_top_pie_fans_out_below_the_bar() {
    let css = desktop();
    let bar = bar_height();
    let at = |selectors: &[&str], what: &str| -> f64 {
        let v = selectors
            .iter()
            .filter_map(|s| last_value(&css, s, "top"))
            .next_back()
            .unwrap_or_else(|| "0".into());
        px_of(&v).unwrap_or_else(|| panic!("{SHEET}: {what} top is {v}, not in px"))
    };
    let voice = at(&[".voice"], ".voice");
    let pie = at(
        &[".voice-pie", ".voice-pie[data-place=\"top\"]"],
        "the pie's",
    );
    for feature in ["chat", "talk", "open"] {
        let dot = format!(".voice-dot[data-voice-feature=\"{feature}\"]");
        let top_place = format!(".voice-pie[data-place=\"top\"] {dot}");
        let y = voice + pie + at(&[dot.as_str(), top_place.as_str()], &dot);
        assert!(
            y >= bar,
            "{SHEET}: the {feature} dot's top is {y}px from the window's top, inside the {bar}px bar"
        );
    }
}

/// How far a box shadow reaches out of its box: offset, blur and spread (`inset` ones none).
fn shadow_reach(shadow: &str) -> f64 {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    for (i, c) in shadow.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&shadow[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&shadow[start..]);
    parts
        .iter()
        .filter(|p| !p.contains("inset"))
        .map(|p| {
            let l: Vec<f64> = p.split_whitespace().filter_map(px_of).collect();
            match l.as_slice() {
                [x, y, blur, spread, ..] => x.abs().max(y.abs()) + blur + spread,
                [x, y, blur] => x.abs().max(y.abs()) + blur,
                _ => 0.0,
            }
        })
        .fold(0.0, f64::max)
}

/// R15 (round 2): the badge sits outside the activity ring at every state. The ring reaches
/// the button's radius plus the most any state draws round it: the `::after` ring's
/// negative inset, or a box shadow of a `.voice-button` rule or a keyframe (the listening breath
/// included). The badge's box (`.voice-badge` top/right/bottom/left and size, inside the resting
/// button) has no point nearer the button's centre than that. Round 3 (R26) adapted it: the
/// resting button's width is read from the sheet (24px now, was a fixed 40px); a scale on the
/// button scales the badge and the ring with it, so it does not change the answer.
#[test]
fn the_badge_sits_outside_the_activity_ring() {
    let size = button_size("").0;
    let half = size / 2.0;
    let css = desktop();
    let mut reach: f64 = 0.0;
    if let Some(inset) = last_value(&css, ".voice-button::after", "inset").and_then(|v| px_of(&v)) {
        reach = reach.max(-inset);
    }
    for (list, d) in rules(&css) {
        let keyframe = list
            .split(',')
            .all(|s| matches!(s.trim(), "from" | "to") || s.trim().ends_with('%'));
        let button = selectors(&list)
            .iter()
            .any(|s| s.contains("voice-button") && !s.contains("voice-badge"));
        if (keyframe || button)
            && let Some(shadow) = value(&d, "box-shadow")
        {
            reach = reach.max(shadow_reach(shadow));
        }
    }
    let ring = half + reach;
    let get = |p: &str| last_value(&css, ".voice-badge", p).and_then(|v| px_of(&v));
    let width = get("width")
        .or(get("min-width"))
        .expect(".voice-badge: a width or min-width in px");
    let height = get("height")
        .or(get("min-height"))
        .expect(".voice-badge: a height in px");
    let left = match (get("left"), get("right")) {
        (Some(l), _) => l,
        (None, Some(r)) => size - r - width,
        _ => panic!(".voice-badge: placed by neither left nor right"),
    };
    let top = match (get("top"), get("bottom")) {
        (Some(t), _) => t,
        (None, Some(b)) => size - b - height,
        _ => panic!(".voice-badge: placed by neither top nor bottom"),
    };
    let dx = (left - half).max(0.0).max(half - (left + width));
    let dy = (top - half).max(0.0).max(half - (top + height));
    let nearest = (dx * dx + dy * dy).sqrt();
    assert!(
        nearest >= ring,
        "{SHEET}: the badge ({left},{top} {width}x{height}) comes within {nearest:.1}px of the button's centre, inside the ring ({ring}px)"
    );
}

/// R14 (round 2): the `/voice` page's composer sticks to the bottom of the window
/// (`.voice-page-send{position:sticky;bottom:0}`), so the newest messages show above it. Passes
/// today; it guards the composer while R14 moves the scroll.
#[test]
fn the_voice_page_composer_sticks_to_the_bottom() {
    let send = rule(".voice-page-send");
    assert_eq!(
        value(&send, "position"),
        Some("sticky"),
        ".voice-page-send: {send}"
    );
    assert!(
        value(&send, "bottom").is_some_and(|b| px_of(b) == Some(0.0)),
        ".voice-page-send is not stuck to the bottom: {send}"
    );
}

/// The round 2 readers read right (passes today).
#[test]
fn the_round_2_readers_read_right() {
    assert_eq!(px_of("-5px"), Some(-5.0));
    assert_eq!(px_of("0"), Some(0.0));
    assert_eq!(px_of("2rem"), None);
    assert_eq!(
        shadow_reach("0 0 0 9px var(--accent-tint),var(--shadow-lift)"),
        9.0
    );
    assert_eq!(shadow_reach("0 2px 6px rgb(0 0 0 / 10%)"), 8.0);
    assert_eq!(shadow_reach("inset 0 0 0 3px red"), 0.0);
    assert!(luminance("#fff").unwrap() > luminance("#24283b").unwrap());
    assert_eq!(luminance("var(--x)"), None);
}

// ---- task 351, round 3: no hard cut, the slide, the halo, the small button, the pop-up --------

/// Whether a mask value is a linear gradient that runs downwards from transparent at the top (no
/// direction, `to bottom` or `180deg`, its first stop `transparent`).
fn fades_in_from_the_top(mask: &str) -> bool {
    let Some(parts) = linear_gradient(mask) else {
        return false;
    };
    let mut stops = parts.iter();
    let mut first = stops.next().map(String::as_str);
    if let Some(d) = first
        && (d.starts_with("to ") || d.ends_with("deg"))
    {
        if !matches!(d, "to bottom" | "180deg") {
            return false;
        }
        first = stops.next().map(String::as_str);
    }
    first.is_some_and(|s| s.starts_with("transparent"))
}

/// The mask of a rule (`mask-image` or `mask`, and the `-webkit-` ones), each of the two.
fn masks(d: &str) -> (Option<&str>, Option<&str>) {
    (
        value(d, "mask-image").or(value(d, "mask")),
        value(d, "-webkit-mask-image").or(value(d, "-webkit-mask")),
    )
}

/// R18 (round 3): no hard cut in the expanded history: its scroller (`.voice-list` /
/// `[data-voice-list]` under `.voice-chat[data-expanded]`) is masked by a linear gradient that is
/// transparent at the top, with `-webkit-mask-image` for Safari, so messages fade where they
/// scroll away. Fails today: the list is cut at the chat's edge.
#[test]
fn the_expanded_history_fades_at_its_top() {
    let expanded = rules_where(|s| {
        s.contains("[data-expanded]") && (s.contains("voice-list") || s.contains("data-voice-list"))
    });
    let faded = expanded.iter().any(|(_, d)| {
        let (mask, webkit) = masks(d);
        mask.is_some_and(fades_in_from_the_top) && webkit.is_some_and(fades_in_from_the_top)
    });
    assert!(
        faded,
        "{SHEET}: no `.voice-chat[data-expanded] .voice-list` with mask-image and -webkit-mask-image linear-gradient(transparent, ...): {expanded:?}"
    );
}

/// R18 (round 3): on the `/voice` page the messages fade under the top bar instead of being cut
/// by it: a rule for the page (`voice-page`, `voice-log` or `.voice[data-page="voice"]`'s page)
/// either masks the scroller with a gradient transparent at the top, or draws a `::before`/
/// `::after` stuck under the bar (`position:sticky|fixed`, `top` from `--bar-h`) whose background
/// is a gradient to transparent. Fails today: the bar cuts the bubbles.
#[test]
fn the_voice_page_fades_under_the_bar() {
    let page = rules_where(|s| s.contains("voice-page") || s.contains("voice-log"));
    let faded = page.iter().any(|(s, d)| {
        let (mask, webkit) = masks(d);
        let masked =
            mask.is_some_and(fades_in_from_the_top) && webkit.is_some_and(fades_in_from_the_top);
        let veil = (s.ends_with("::before") || s.ends_with("::after"))
            && matches!(value(d, "position"), Some("sticky" | "fixed"))
            && value(d, "top").is_some_and(|t| t.contains("--bar-h"))
            && value(d, "background")
                .or(value(d, "background-image"))
                .is_some_and(|b| b.contains("linear-gradient(") && b.contains("transparent"));
        masked || veil
    });
    assert!(
        faded,
        "{SHEET}: nothing fades the /voice page's messages under the bar: {page:?}"
    );
}

/// R19 (round 3): on the `/voice` page (`#voice[data-page="voice"]`, rendered by `voice.rs` when
/// the page has no bottom chat) the button stays at the bottom right: a `.voice[data-page="voice"]`
/// rule pins it by `bottom` and `right`, with `top:auto`. Fails today: it rests at the top right.
#[test]
fn the_voice_page_keeps_the_button_bottom_right() {
    let page = rules_where(|s| s == ".voice[data-page=\"voice\"]");
    assert!(
        !page.is_empty(),
        "{SHEET}: no `.voice[data-page=\"voice\"]` rule"
    );
    assert!(
        first_value(&page, "bottom").is_some_and(|(_, v)| v != "auto"),
        "{SHEET}: on /voice the button is not pinned by its bottom: {page:?}"
    );
    assert!(
        first_value(&page, "top").is_some_and(|(_, v)| v == "auto"),
        "{SHEET}: on /voice the button still hangs from the top: {page:?}"
    );
    assert!(
        first_value(&page, "right").is_some(),
        "{SHEET}: on /voice the button is not placed at the right: {page:?}"
    );
}

/// The properties a `transition` value names (`all` included).
fn transitioned(t: &str) -> Vec<String> {
    top_level_parts(t)
        .into_iter()
        .filter_map(|p| p.split_whitespace().next().map(str::to_string))
        .collect()
}

const POSITION: [&str; 7] = [
    "top",
    "right",
    "bottom",
    "left",
    "inset",
    "transform",
    "translate",
];

/// The position properties that can carry the button down from the bar to the chat.
const VERTICAL: [&str; 5] = ["top", "bottom", "inset", "transform", "translate"];

/// Whether `selector` is the AI button's box: `.voice` (in a state or not) or its `.voice-button`.
fn is_the_button(selector: &str) -> bool {
    let s = selector.trim();
    (s.starts_with(".voice") && !s.contains(' ') && !s.starts_with(".voice-"))
        || s.ends_with(".voice-button")
}

/// R21 (round 3): the button slides from the bar into the open chat and back, only for those who
/// did not ask for less motion. Inside `prefers-reduced-motion:no-preference` a rule for `.voice`
/// (or its `.voice-button`) transitions a position property that the open chat really moves: the
/// `.voice[data-open]` rule for the same element sets it to something other than `auto`, and the
/// resting rule does too (a `transform`/`translate` may be unset at rest). It must carry the
/// button down (`top`, `bottom`, `inset`, `transform` or `translate`), not only sideways. Outside that block no
/// rule for the button transitions its position. Fails today: the button jumps (and `top:auto`
/// cannot be animated).
#[test]
fn the_button_slides_into_the_chat_only_with_motion() {
    let css = desktop();
    let moving: Vec<(String, String)> = media(&css, "prefers-reduced-motion:no-preference")
        .iter()
        .flat_map(|b| rules(b))
        .flat_map(|(list, d)| selectors(&list).into_iter().map(move |s| (s, d.clone())))
        .filter(|(s, _)| is_the_button(s))
        .collect();
    let mut slides = Vec::new();
    for (selector, d) in &moving {
        let Some(t) = value(d, "transition") else {
            continue;
        };
        let on_button = selector.ends_with(".voice-button");
        let (rest, open) = if on_button {
            (".voice-button", ".voice[data-open] .voice-button")
        } else {
            (".voice", ".voice[data-open]")
        };
        for p in transitioned(t) {
            // the move from the bar down to the chat: a horizontal slide alone does not count
            let props: Vec<&str> = VERTICAL
                .iter()
                .copied()
                .filter(|q| p == "all" || *q == p)
                .collect();
            for q in props {
                let opened = last_value(&css, open, q).is_some_and(|v| v != "auto");
                let resting = match last_value(&css, rest, q) {
                    Some(v) => v != "auto",
                    None => matches!(q, "transform" | "translate"),
                };
                if opened && resting {
                    slides.push(format!("{selector}: {q}"));
                }
            }
        }
    }
    assert!(
        !slides.is_empty(),
        "{SHEET}: no transition inside prefers-reduced-motion:no-preference moves the button between its two places: {moving:?}"
    );
    let still = without_media(&css, "prefers-reduced-motion:no-preference");
    for (list, d) in rules(&still) {
        for s in selectors(&list) {
            if !is_the_button(&s) {
                continue;
            }
            if let Some(t) = value(&d, "transition") {
                let moves = transitioned(t)
                    .iter()
                    .any(|p| p == "all" || POSITION.contains(&p.as_str()));
                assert!(
                    !moves,
                    "{SHEET}: `{s}` slides ({t}) outside prefers-reduced-motion:no-preference"
                );
            }
        }
    }
}

/// The sheets that may hold the bar's and Search's rules.
const BAR_SHEETS: [&str; 3] = [SHEET, "ui/frame.css", "ui/search.css"];

const OFFSETS: [&str; 6] = [
    "padding-right",
    "padding-inline-end",
    "margin-right",
    "margin-inline-end",
    "transform",
    "translate",
];

/// R21 (round 3): the bar's Search takes the space the button frees when the chat opens, and
/// slides into it: a rule for `.bar` or `.search-btn` under the open chat (a selector with
/// `data-open`, e.g. `body:has(.voice[data-open]) .bar`) changes its offset (`padding-right`,
/// `margin-right`, their inline forms, `transform` or `translate`), and inside
/// `prefers-reduced-motion:no-preference` the same element (`.bar` or `.search-btn`) transitions
/// that property (or `all`); outside it, it does not. Fails today: the bar keeps the button's room
/// with the chat open.
#[test]
fn search_slides_into_the_freed_space() {
    let mut changed = Vec::new();
    for sheet in BAR_SHEETS {
        for (list, d) in rules(&uncommented(&source(sheet))) {
            for s in selectors(&list) {
                let target = if s.ends_with(".bar") {
                    ".bar"
                } else if s.ends_with(".search-btn") {
                    ".search-btn"
                } else {
                    continue;
                };
                if !s.contains("data-open") {
                    continue;
                }
                for p in OFFSETS {
                    if value(&d, p).is_some() {
                        changed.push((target, p));
                    }
                }
            }
        }
    }
    assert!(
        !changed.is_empty(),
        "no `.bar` or `.search-btn` rule under `[data-open]` in {BAR_SHEETS:?} gives Search the button's room"
    );
    let mut slides = false;
    for sheet in BAR_SHEETS {
        let css = uncommented(&source(sheet));
        for block in media(&css, "prefers-reduced-motion:no-preference") {
            for (list, d) in rules(&block) {
                let Some(t) = value(&d, "transition") else {
                    continue;
                };
                let names = transitioned(t);
                for s in selectors(&list) {
                    slides |= changed.iter().any(|(target, p)| {
                        s == *target && names.iter().any(|n| n == "all" || n == p)
                    });
                }
            }
        }
        for (list, d) in rules(&without_media(&css, "prefers-reduced-motion:no-preference")) {
            let Some(t) = value(&d, "transition") else {
                continue;
            };
            let names = transitioned(t);
            for s in selectors(&list) {
                let jumps = changed
                    .iter()
                    .any(|(target, p)| s == *target && names.iter().any(|n| n == "all" || n == p));
                assert!(
                    !jumps,
                    "{sheet}: `{s}` slides ({t}) outside prefers-reduced-motion:no-preference"
                );
            }
        }
    }
    assert!(
        slides,
        "no transition of {changed:?} on `.bar`/`.search-btn` inside prefers-reduced-motion:no-preference in {BAR_SHEETS:?}"
    );
}

/// R25 (round 3): while a pop-up form is open (`frame.rs` makes `#voice` inert), the chat is not
/// shown at all: `.voice[inert] .voice-chat` (or the whole `.voice[inert]`) is `display:none`.
/// Fails today: the chat stays on screen, inert, over the pop-up's page.
#[test]
fn a_pop_up_hides_the_chat() {
    let hidden = rules_where(|s| {
        let s = s.replace(" > ", ">").replace('#', ".");
        matches!(
            s.as_str(),
            ".voice[inert] .voice-chat" | ".voice[inert]>.voice-chat" | ".voice[inert]"
        )
    })
    .iter()
    .any(|(_, d)| value(d, "display") == Some("none"));
    assert!(
        hidden,
        "{SHEET}: no `.voice[inert] .voice-chat{{display:none}}`: the chat shows under a pop-up"
    );
}

/// The sheet the button's size is read from: `SHEET` without the narrow-screen, coarse-pointer
/// and forced-colors blocks (comments removed).
fn sized_css() -> String {
    let mut css = desktop();
    for q in ["pointer:coarse", "forced-colors"] {
        css = without_media(&css, q);
    }
    css
}

/// A length in px, through `var(--x)` (with its fallback) looked up in `scopes`' rules of `css`,
/// the last scope that defines it winning.
fn length_in(css: &str, v: &str, scopes: &[String]) -> Option<f64> {
    let mut v = v.trim().to_string();
    for _ in 0..6 {
        if let Some(px) = px_of(&v) {
            return Some(px);
        }
        let inner = v.strip_prefix("var(")?.strip_suffix(')')?;
        let (name, fallback) = match inner.split_once(',') {
            Some((n, f)) => (n.trim().to_string(), Some(f.trim().to_string())),
            None => (inner.trim().to_string(), None),
        };
        let found = scopes
            .iter()
            .filter_map(|s| last_value(css, s, &name))
            .next_back();
        v = found.or(fallback)?;
    }
    None
}

/// A scale factor from `scale: n` or `transform: ... scale(n) ...`, through `var(--x)`.
fn scale_in(css: &str, d: &str, scopes: &[String]) -> Option<f64> {
    if let Some(v) = value(d, "scale") {
        return v
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok().or_else(|| length_in(css, n, scopes)));
    }
    let t = value(d, "transform")?;
    let at = t.find("scale(")? + "scale(".len();
    let arg = &t[at..at + t[at..].find(')')?];
    let arg = arg.split(',').next()?.trim();
    arg.parse().ok()
}

/// The AI button's box in `state` (`""` at rest, or a selector of `#voice` in a state, such as
/// `.voice[data-open]`): its CSS width and height in px and its scale, from the rules for
/// `.voice-button` (at rest, then in the state), custom properties resolved from `:root`,
/// `.voice`, the button and the state's rules; a `100%` width is `.voice`'s (in the state).
fn button_size(state: &str) -> (f64, f64, f64) {
    let css = sized_css();
    let mut scopes: Vec<String> = [":root", ".voice", ".voice-button", ".voice .voice-button"]
        .map(String::from)
        .to_vec();
    if !state.is_empty() {
        scopes.push(state.to_string());
        for joint in [" ", ">", " > "] {
            scopes.push(format!("{state}{joint}.voice-button"));
        }
    }
    let side = |property: &str| -> f64 {
        let mut raw = None;
        for s in scopes.iter().filter(|s| s.contains("voice-button")) {
            if let Some(v) = last_value(&css, s, property) {
                raw = Some(v);
            }
        }
        let mut raw = raw.unwrap_or_else(|| panic!("{SHEET}: the button has no {property}"));
        if raw == "100%" {
            for s in scopes
                .iter()
                .filter(|s| !s.contains("voice-button") && *s != ":root")
            {
                if let Some(v) = last_value(&css, s, property) {
                    raw = v;
                }
            }
        }
        length_in(&css, &raw, &scopes).unwrap_or_else(|| {
            panic!("{SHEET}: the button's {property} in `{state}` is {raw}, not a length in px")
        })
    };
    let mut scale = 1.0;
    for s in scopes.iter().filter(|s| *s != ":root") {
        for (list, d) in rules(&css) {
            if selectors(&list).iter().any(|x| x == s)
                && let Some(k) = scale_in(&css, &d, &scopes)
            {
                scale = k;
            }
        }
    }
    (side("width"), side("height"), scale)
}

/// The site mark's size (`.brand .mark` in `ui/frame.css`), in px.
fn mark_size() -> f64 {
    let frame = uncommented(&source("ui/frame.css"));
    last_value(&frame, ".brand .mark", "width")
        .and_then(|v| px_of(&v))
        .expect("ui/frame.css: `.brand .mark` has a width in px")
}

/// R26 (round 3): at rest in the bar the AI button is the size of the site's mark (24px, as
/// `.brand .mark`): its width and height times its scale. It stays a comfortable target: the
/// button, or a `::before`/`::after` of it that reaches out (negative px inset) and does not let
/// the pointer through, is at least 32px across; on a coarse pointer a `.voice-button` rule uses
/// `--touch`. Fails today: it is 40px.
#[test]
fn the_resting_button_is_the_size_of_the_mark() {
    let mark = mark_size();
    let (w, h, scale) = button_size("");
    for (what, side) in [("width", w), ("height", h)] {
        assert!(
            (side * scale - mark).abs() < 0.5,
            "{SHEET}: at rest the button's {what} is {side}px x {scale} = {}px, not the mark's {mark}px",
            side * scale
        );
    }
    let css = sized_css();
    let mut hit = w.min(h) * scale;
    for pseudo in [".voice-button::before", ".voice-button::after"] {
        let d = rules(&css)
            .into_iter()
            .filter(|(l, _)| selectors(l).iter().any(|s| s == pseudo))
            .map(|(_, d)| d)
            .collect::<Vec<_>>()
            .join(";");
        if d.is_empty() || value(&d, "pointer-events") == Some("none") {
            continue;
        }
        let [l, r, t, b] = pseudo_reach(&d);
        let out = [l, r, t, b].map(|x| x.unwrap_or(0.0).max(0.0));
        let across = (w * scale + out[0] + out[1]).min(h * scale + out[2] + out[3]);
        hit = hit.max(across);
    }
    assert!(
        hit >= 32.0,
        "{SHEET}: the resting button's hit area is {hit}px across, under 32px"
    );
    let coarse = media(&uncommented(&source(SHEET)), "pointer:coarse")
        .iter()
        .flat_map(|b| rules(b))
        .any(|(list, d)| list.contains("voice-button") && d.contains("--touch"));
    assert!(
        coarse,
        "{SHEET}: no `@media (pointer:coarse)` rule gives the button `--touch`"
    );
}

/// R26 (round 3): the button keeps its full size, 48px, where it is not in the bar: in the open
/// chat (`.voice[data-open]`), at the centre of the Q pie (`.voice[data-place="cursor"]`) and on
/// the `/voice` page (`.voice[data-page="voice"]`); and the slide of R21 animates the size too
/// (inside `prefers-reduced-motion:no-preference` the button's transition names `width`,
/// `height`, `scale`, `transform` or `all`). Fails today: it is 40px everywhere.
#[test]
fn the_button_keeps_its_full_size_off_the_bar() {
    for state in [
        ".voice[data-open]",
        ".voice[data-place=\"cursor\"]",
        ".voice[data-page=\"voice\"]",
    ] {
        let (w, h, scale) = button_size(state);
        for (what, side) in [("width", w), ("height", h)] {
            assert!(
                (side * scale - 48.0).abs() < 0.5,
                "{SHEET}: in `{state}` the button's {what} is {side}px x {scale} = {}px, not 48px",
                side * scale
            );
        }
    }
    let css = desktop();
    let grows = media(&css, "prefers-reduced-motion:no-preference")
        .iter()
        .flat_map(|b| rules(b))
        .any(|(list, d)| {
            selectors(&list).iter().any(|s| is_the_button(s))
                && value(&d, "transition").is_some_and(|t| {
                    transitioned(t).iter().any(|p| {
                        matches!(
                            p.as_str(),
                            "width" | "height" | "scale" | "transform" | "all"
                        )
                    })
                })
        });
    assert!(
        grows,
        "{SHEET}: the button's size does not animate with its slide (no transition of width, height, scale or transform)"
    );
}

/// R20 (round 3): at the Q pie the button itself is the pie's centre: a `.voice[data-place=
/// "cursor"]` rule (for `#voice` or its button) places it from the mouse's `--voice-x` and
/// `--voice-y`, as the pie is. Fails today: the button stays in the bar, the pie's centre is empty.
#[test]
fn the_q_pie_has_the_button_in_its_middle() {
    let at_cursor = rules_where(|s| s.starts_with(".voice[data-place=\"cursor\"]"));
    let placed = at_cursor.iter().any(|(_, d)| {
        let all = ["left", "top", "inset", "translate", "transform"]
            .iter()
            .filter_map(|p| value(d, p))
            .collect::<Vec<_>>()
            .join(" ");
        all.contains("--voice-x") && all.contains("--voice-y")
    });
    assert!(
        placed,
        "{SHEET}: no `.voice[data-place=\"cursor\"]` rule puts the button at --voice-x/--voice-y: {at_cursor:?}"
    );
}

/// The round 3 readers read right (passes today).
#[test]
fn the_round_3_readers_read_right() {
    assert!(fades_in_from_the_top(
        "linear-gradient(transparent,#000 3rem)"
    ));
    assert!(fades_in_from_the_top(
        "linear-gradient(to bottom,transparent 0,#000 2rem)"
    ));
    assert!(!fades_in_from_the_top(
        "linear-gradient(to right,transparent,#000)"
    ));
    assert!(!fades_in_from_the_top("linear-gradient(#000,transparent)"));
    assert!(horizontal_gradient(
        "linear-gradient(to right,transparent,var(--chat-bg) 12px,var(--chat-bg) calc(100% - 12px),transparent)"
    ));
    assert!(!horizontal_gradient("linear-gradient(transparent,#fff)"));
    assert_eq!(
        pseudo_reach("inset:-4px -14px"),
        [Some(14.0), Some(14.0), Some(4.0), Some(4.0)]
    );
    assert_eq!(
        pseudo_reach("top:-2px;left:-12px;right:-12px;bottom:0"),
        [Some(12.0), Some(12.0), Some(2.0), Some(0.0)]
    );
    assert_eq!(
        transitioned("top .3s ease,right .3s ease, width var(--slow)"),
        ["top", "right", "width"]
    );
    assert_eq!(
        first_var("linear-gradient(to right,transparent,var(--chat-bg) 12px)").as_deref(),
        Some("var(--chat-bg)")
    );
    let scopes = [":root".to_string()];
    assert_eq!(
        length_in(":root{--s:24px}", "var(--s)", &scopes),
        Some(24.0)
    );
    assert_eq!(length_in("", "var(--t, 48px)", &scopes), Some(48.0));
    assert_eq!(
        scale_in("", "transform:translate(1px,2px) scale(.5)", &scopes),
        Some(0.5)
    );
    assert!(is_the_button(".voice[data-open]") && is_the_button(".voice .voice-button"));
    assert!(!is_the_button(".voice-chat") && !is_the_button(".voice-pie .voice-dot"));
    assert_eq!(shadows("-12px 0 8px var(--chat-bg)")[0].0, -12.0);
}
