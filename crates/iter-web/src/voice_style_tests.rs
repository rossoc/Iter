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

/// R4: the chat is opaque and fades to transparent away from its content through a gradient mask
/// (`mask-image`, with `-webkit-mask-image` for Safari), on itself or its `::before`; it has no
/// border and no box shadow (no rectangle). Round 2 (R13) moved its colour from `var(--bg)` to the
/// chat's own white surface: `the_chat_core_is_white_in_light_and_lifted_in_dark` checks which.
#[test]
fn the_chat_is_opaque_and_fades_out_without_a_rectangle() {
    let chat = chat_rules();
    assert!(!chat.is_empty(), "{SHEET}: no `.voice-chat` rule");
    let background = chat.iter().any(|(_, d)| {
        ["background", "background-color"]
            .iter()
            .any(|p| value(d, p).is_some_and(|v| v != "none" && v != "transparent"))
    });
    assert!(background, "{SHEET}: the chat has no background: {chat:?}");
    for property in ["mask-image", "-webkit-mask-image"] {
        let mask = chat.iter().find_map(|(_, d)| {
            value(d, property).or(value(d, property.trim_end_matches("-image")))
        });
        assert!(
            mask.is_some_and(|m| m.contains("gradient(")),
            "{SHEET}: the chat has no {property} gradient: {chat:?}"
        );
    }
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

/// The rules of the chat's opaque core (`.voice-core`, alone or under a state of the chat).
fn core_rules() -> Vec<(String, String)> {
    rules_where(|s| s.ends_with(".voice-core"))
}

/// The core's background, as written.
fn core_background() -> String {
    let core = rules_where(|s| s == ".voice-core");
    core.iter()
        .find_map(|(_, d)| value(d, "background").or(value(d, "background-color")))
        .unwrap_or_else(|| panic!("{SHEET}: no `.voice-core` rule with a background: {core:?}"))
        .to_string()
}

/// R13 (round 2): the chat is visibly white. Its opaque core (`.voice-core`, which holds the list,
/// the composer and the status) has a background that is pure white in the light theme (`#fff`,
/// not the page's off-white `--bg`) and, in the dark theme, a lifted surface: another colour,
/// lighter than the dark `--bg`. Fails today: no `.voice-core`; the chat is `var(--bg)`.
#[test]
fn the_chat_core_is_white_in_light_and_lifted_in_dark() {
    let background = core_background();
    let light = resolve(&background, false);
    assert!(
        matches!(
            light.to_ascii_lowercase().as_str(),
            "#fff" | "#ffffff" | "white"
        ),
        "{SHEET}: the core is {background} = {light} in light mode, not white"
    );
    let dark = resolve(&background, true);
    let page = resolve("var(--bg)", true);
    assert_ne!(
        dark.to_ascii_lowercase(),
        light.to_ascii_lowercase(),
        "{SHEET}: the core stays {light} in dark mode"
    );
    let lifted = match (luminance(&dark), luminance(&page)) {
        (Some(core), Some(page)) => core > page,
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
        "{SHEET}: in dark mode the core is {dark}, not lighter than the page's --bg ({page})"
    );
}

/// R13 (round 2): the core is fully opaque in both states and only what lies beyond it fades:
/// no rule for `.voice-core` (compact or `[data-expanded]`) masks it, makes it see-through or
/// draws an edge (border, box shadow); and the faded layer (the masked `.voice-chat` rule or a
/// pseudo-element of the chat or the core) is the core's colour, so the fade is white too.
/// Fails today: no `.voice-core`; the fade is `var(--bg)`.
#[test]
fn only_what_lies_beyond_the_core_fades() {
    let background = core_background();
    let core = core_rules();
    for (selector, d) in &core {
        for p in ["mask", "mask-image", "-webkit-mask", "-webkit-mask-image"] {
            assert_eq!(value(d, p), None, "`{selector}` masks the core: {d}");
        }
        if let Some(o) = value(d, "opacity") {
            assert!(
                o.parse::<f64>().is_ok_and(|o| o >= 1.0),
                "`{selector}` makes the core see-through: {d}"
            );
        }
        for p in ["background", "background-color"] {
            if let Some(v) = value(d, p) {
                assert_eq!(v, background, "`{selector}` changes the core's colour: {d}");
            }
        }
        assert!(
            matches!(value(d, "border"), None | Some("0" | "none")),
            "`{selector}` draws a border round the core: {d}"
        );
        assert!(
            matches!(value(d, "box-shadow"), None | Some("none")),
            "`{selector}` draws a shadow round the core: {d}"
        );
    }
    let fades = rules_where(|s| {
        (s.starts_with(".voice-chat") && !s.contains(' '))
            || s.starts_with(".voice-core::")
            || s.ends_with(" .voice-core::before")
            || s.ends_with(" .voice-core::after")
    });
    let masked: Vec<&(String, String)> = fades
        .iter()
        .filter(|(_, d)| {
            ["mask-image", "-webkit-mask-image", "mask", "-webkit-mask"]
                .iter()
                .any(|p| value(d, p).is_some_and(|m| m.contains("gradient(")))
        })
        .collect();
    assert!(
        !masked.is_empty(),
        "{SHEET}: nothing round the core fades: {fades:?}"
    );
    for (selector, d) in masked {
        let colour = value(d, "background").or(value(d, "background-color"));
        let colour = colour.or_else(|| {
            // a state rule that only changes the mask keeps the colour of the base rule
            let base = selector.split('[').next().unwrap_or(selector);
            let base = format!(
                "{base}{}",
                selector.find("::").map_or("", |i| &selector[i..])
            );
            fades
                .iter()
                .find(|(s, _)| *s == base)
                .and_then(|(_, d)| value(d, "background").or(value(d, "background-color")))
        });
        assert_eq!(
            colour,
            Some(background.as_str()),
            "`{selector}`: the fade is not the core's colour ({background}): {d}"
        );
    }
}

/// R16 (round 2): the core takes the pointer as a whole (`pointer-events:auto` on `.voice-core`
/// in the compact chat), so a wheel or a drag between the bubbles expands the chat; the chat
/// itself (its faded rim) still lets the pointer through. Fails today: only the bubbles take it.
#[test]
fn the_core_takes_the_pointer_and_the_rim_does_not() {
    let core = core_rules();
    assert!(
        core.iter()
            .any(|(s, d)| !s.contains("[data-expanded]")
                && value(d, "pointer-events") == Some("auto")),
        "{SHEET}: no `.voice-core{{pointer-events:auto}}`: {core:?}"
    );
    assert_eq!(
        value(&rule(".voice-chat"), "pointer-events"),
        Some("none"),
        ".voice-chat (its rim) catches the pointer"
    );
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
/// `20px` (the button's radius) plus the most any state draws round it: the `::after` ring's
/// negative inset, or a box shadow of a `.voice-button` rule or a keyframe (the listening breath
/// included). The badge's box (`.voice-badge` top/right/bottom/left and size, inside the 40px
/// button) has no point nearer the button's centre than that. Fails today: it hangs on the ring.
#[test]
fn the_badge_sits_outside_the_activity_ring() {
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
    let ring = 20.0 + reach;
    let get = |p: &str| last_value(&css, ".voice-badge", p).and_then(|v| px_of(&v));
    let width = get("width")
        .or(get("min-width"))
        .expect(".voice-badge: a width or min-width in px");
    let height = get("height")
        .or(get("min-height"))
        .expect(".voice-badge: a height in px");
    let left = match (get("left"), get("right")) {
        (Some(l), _) => l,
        (None, Some(r)) => 40.0 - r - width,
        _ => panic!(".voice-badge: placed by neither left nor right"),
    };
    let top = match (get("top"), get("bottom")) {
        (Some(t), _) => t,
        (None, Some(b)) => 40.0 - b - height,
        _ => panic!(".voice-badge: placed by neither top nor bottom"),
    };
    let dx = (left - 20.0).max(0.0).max(20.0 - (left + width));
    let dy = (top - 20.0).max(0.0).max(20.0 - (top + height));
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
