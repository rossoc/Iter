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

/// R58 (round 6; replaces R3's `the_button_rests_fixed_at_the_top_right`, which asked `.voice`
/// to rest `position:fixed` at the top right, drawn over the bar's corner): at rest the button is
/// an element of the bar's own row, in its slot after Search (`.voice-slot`, rendered by
/// `frame.rs`; voice_tests' `the_resting_button_has_its_slot_in_the_bar_after_search`), so it
/// scrolls and overscrolls with the bar. The sheets (this one or `ui/frame.css`) have a
/// `.voice-slot` rule that is neither `fixed` nor `absolute`, and no rule for the button in the
/// slot (a selector naming `.voice-slot`) makes it `fixed` or `absolute`; there is one that places
/// it (`position:static` or `relative`, or `inset`/`top` reset). Fails today: there is no slot.
#[test]
fn at_rest_the_button_sits_in_the_bars_row() {
    let sheets = [SHEET, "ui/frame.css"];
    let mut slot = Vec::new();
    let mut in_slot = Vec::new();
    for sheet in sheets {
        for (list, d) in rules(&uncommented(&source(sheet))) {
            for s in selectors(&list) {
                let last = simple_selectors(last_compound(&s));
                if last.iter().any(|x| x == ".voice-slot") {
                    slot.push((s.clone(), d.clone()));
                } else if s.contains(".voice-slot") && last.iter().any(|x| x == ".voice-button") {
                    in_slot.push((s.clone(), d.clone()));
                }
            }
        }
    }
    assert!(
        !slot.is_empty(),
        "no `.voice-slot` rule in {sheets:?}: the resting button has no place in the bar's row"
    );
    for (s, d) in slot.iter().chain(in_slot.iter()) {
        assert!(
            !matches!(value(d, "position"), Some("fixed" | "absolute")),
            "`{s}` takes the resting button out of the bar's row: {d}"
        );
    }
    assert!(
        in_slot
            .iter()
            .any(|(_, d)| matches!(value(d, "position"), Some("static" | "relative"))),
        "no rule for `.voice-slot .voice-button` gives it a place in the row (position static or relative): {in_slot:?}"
    );
}

/// R58 (round 6; replaces R3's `the_bar_leaves_room_for_the_resting_button`, which asked the bar
/// for a `padding-right` reserve under the fixed button): the button is in the bar's row now, so
/// the bar keeps no reserve: the last `.bar` rule's right padding (`padding-right`,
/// `padding-inline-end` or the shorthand, in `ui/frame.css` or this sheet) equals its left one.
/// Checked on a wide window and a narrow one (the narrow blocks kept). Fails today: 64px on the
/// right, 20px (12px narrow) on the left.
#[test]
fn the_bar_keeps_no_room_for_a_fixed_button() {
    for narrow in [false, true] {
        let mut right = None;
        let mut left = None;
        for sheet in ["ui/frame.css", SHEET] {
            let css = uncommented(&source(sheet));
            let css = if narrow {
                css
            } else {
                without_media(&css, "max-width")
            };
            for (list, d) in rules(&css) {
                if !selectors(&list).iter().any(|s| s == ".bar") {
                    continue;
                }
                if let Some(v) = box_side(&d, "padding", 1) {
                    right = Some(v);
                }
                if let Some(v) = value(&d, "padding-inline-end") {
                    right = Some(v.to_string());
                }
                if let Some(v) = box_side(&d, "padding", 3) {
                    left = Some(v);
                }
                if let Some(v) = value(&d, "padding-inline-start") {
                    left = Some(v.to_string());
                }
            }
        }
        assert_eq!(
            right, left,
            "`.bar` keeps a right padding of {right:?} (its left is {left:?}; narrow: {narrow}): a reserve for a button drawn over its corner"
        );
    }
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

/// R60 (round 7, run 20's defect): at rest the button is in the bar's slot (R58), but `#voice`
/// stays a fixed box over that slot, after the bar in the DOM, so it was what lay under the
/// pointer: a click or tap on the resting button hit `#voice`, never the button (no pie, no
/// hover). So `.voice` lets the pointer through (`pointer-events:none`), and what it holds takes
/// it back: the button wherever it is (`.voice-button`, unconditionally) and the pie's dots; the
/// chat's own parts are `only_the_chats_content_takes_the_pointer`'s. Fails before R60: `.voice`
/// has no `pointer-events`.
#[test]
fn the_voice_box_lets_the_pointer_through_to_the_slotted_button() {
    let voice = rule(".voice");
    assert_eq!(
        value(&voice, "pointer-events"),
        Some("none"),
        "{SHEET}: the fixed `.voice` box lies over the bar's slot and takes the resting button's clicks: {voice}"
    );
    let button = rule(".voice-button");
    assert!(
        rules_where(|s| s == ".voice-button")
            .iter()
            .any(|(_, d)| value(d, "pointer-events") == Some("auto")),
        "{SHEET}: `.voice-button` does not take the pointer back (pointer-events:auto): {button}"
    );
    let dot = rule(".voice-dot");
    assert_eq!(
        value(&dot, "pointer-events"),
        Some("auto"),
        "{SHEET}: the pie's dots do not take the pointer back: {dot}"
    );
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
///
/// Round 3 (R28, sketch `icons`) adapted it: one motion per state, carried by the state's icon
/// (the spokes of the thinking loader, the bars of the talking icon, the listening breath), so the
/// animation may hang on the activity's rule or on its icon (`[data-voice-icon="<state>"]`, or the
/// moving paths `.wave`/`.lv` inside `.voice`); the button's bounce (`voice-talk`) and the orbiting
/// arc (`voice-orbit`) are retired. The keyframe names were never pinned here. Round 4 (R39)
/// adapted it again: listening and talking share the one right-to-left wave.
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
        let icon = format!("[data-voice-icon=\"{activity}\"]");
        let animation = moving.iter().find_map(|(list, d)| {
            selectors(list)
                .iter()
                .any(|s| s.contains(&marker) || s.contains(&icon))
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
    // round 4 (R39): listening and talking move as one wave, so they may share it; thinking's
    // chase stays its own (it asked three different animations)
    assert!(
        names[1] != names[0] && names[1] != names[2],
        "{SHEET}: thinking shares its animation with listening or talking: {names:?}"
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
/// no activity rules. Round 4 (R37) adapted it: the rings go, each state is named by its own
/// still icon, so a rule for the activity that shows its icon (`display`) counts too.
#[test]
fn each_activity_shows_without_motion() {
    let css = uncommented(&source(SHEET));
    let still = without_media(&css, "prefers-reduced-motion:no-preference");
    for activity in ["listening", "thinking", "talking"] {
        let marker = format!("[data-activity=\"{activity}\"]");
        let shows = rules(&still).into_iter().any(|(list, d)| {
            selectors(&list).iter().any(|s| s.contains(&marker))
                && [
                    "display",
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

// ---- round 4 (R45) replaces round 3's halos (R24) and the colour under them (R33) ---------------
//
// Round 3's `each_message_has_a_horizontal_halo` and `the_halo_is_white_in_light_and_lifted_in_dark`
// asked for an opaque `--chat-bg` halo (a `::before` with a horizontal gradient) round each
// message; R33 would have sampled the colour under it. The user dropped both for R45: each
// message, the composer and the chat's two tools are frosted like the bar (a translucent
// `color-mix(.. transparent)` fill under `backdrop-filter: .. blur(..)`). They are replaced by
// `each_message_is_frosted_like_the_bar` and `no_halo_is_left_round_the_messages`;
// `the_halos_take_the_pointer_and_the_gaps_do_not` became `the_frosted_parts_take_the_pointer_and_the_gaps_do_not`.

/// The frosted parts of the chat (R45): the agent's and the user's bubbles, the composer, and
/// the chat's two tools, each named by the classes its rules may use.
const FROSTED: [(&str, &[&str]); 5] = [
    ("the agent's bubble", &["voice-bubble"]),
    ("the user's bubble", &["voice-bubble"]),
    ("the composer", &["voice-compose", "voice-text"]),
    ("the close", &["voice-tool", "voice-close"]),
    ("the maximize", &["voice-tool", "voice-maximize"]),
];

/// The value of the first of `properties` that the rules for one of `classes` (as the last
/// compound of a selector, no pseudo-element, the side `iter`/`user` of a bubble kept apart)
/// give, in order, the last one winning; `side` is `Some("iter"|"user")` for a bubble.
fn frosted_value(classes: &[&str], side: Option<&str>, properties: &[&str]) -> Option<String> {
    let css = look_css();
    let mut found = None;
    for (list, d) in rules(&css) {
        for s in selectors(&list) {
            let last = last_compound(&s);
            let simples = simple_selectors(last);
            if simples
                .iter()
                .any(|x| x.starts_with("::") || x.starts_with(':'))
            {
                continue;
            }
            if !simples.iter().any(|x| {
                classes
                    .iter()
                    .any(|c| *x == format!(".{c}") || *x == format!("#{c}"))
            }) {
                continue;
            }
            let other = match side {
                Some("iter") => ".user",
                Some("user") => ".iter",
                _ => "\u{0}",
            };
            if simples.iter().any(|x| x == other) {
                continue;
            }
            for p in properties {
                if let Some(v) = value(&d, p) {
                    found = Some(v.to_string());
                }
            }
        }
    }
    found
}

/// R45 (round 4): each message (the agent's and the user's bubbles), the composer and the chat's
/// × and maximize are frosted like the bar (`ui/frame.css` `.bar`): their own fill is translucent,
/// a `color-mix(...)` with `transparent`, under `backdrop-filter` with `blur(` (and the same as
/// `-webkit-backdrop-filter`, for Safari). Fails today: the bubbles are opaque, nothing is
/// blurred. Task 358 (R14) changed the user's colour from `--accent` to `--accent-tint` (fails at
/// fe77535).
#[test]
fn each_message_is_frosted_like_the_bar() {
    let mut wrong = Vec::new();
    for (what, classes) in FROSTED {
        let side = match what {
            "the agent's bubble" => Some("iter"),
            "the user's bubble" => Some("user"),
            _ => None,
        };
        let fill = frosted_value(classes, side, &["background", "background-color"]);
        if !fill
            .as_deref()
            .is_some_and(|f| f.contains("color-mix(") && f.contains("transparent"))
        {
            wrong.push(format!(
                "{what}: its fill is {fill:?}, not a color-mix(.., transparent)"
            ));
        }
        for p in ["backdrop-filter", "-webkit-backdrop-filter"] {
            let filter = frosted_value(classes, side, &[p]);
            if !filter.as_deref().is_some_and(|f| f.contains("blur(")) {
                wrong.push(format!("{what}: {p} is {filter:?}, no blur("));
            }
        }
    }
    let user = frosted_value(
        &["voice-bubble"],
        Some("user"),
        &["background", "background-color"],
    );
    // task 358 (R14): the user's bubble is the accent's tint (`--accent-tint`), no longer the
    // accent itself; `the_bubbles_wear_the_colours_of_358` says the rest
    if !user
        .as_deref()
        .is_some_and(|f| f.contains("var(--accent-tint)"))
    {
        wrong.push(format!(
            "the user's bubble is not a frosted accent tint: {user:?}"
        ));
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R45 (round 4): no halo is left: no `::before`/`::after` of a bubble, its row, the composer or
/// the status line paints a background, and `voice.css` uses neither `--halo` nor `--chat-bg`.
/// Fails today: every message has a `--chat-bg` `::before`.
#[test]
fn no_halo_is_left_round_the_messages() {
    let css = uncommented(&source(SHEET));
    for token in ["--halo", "--chat-bg"] {
        assert!(!css.contains(token), "{SHEET} still uses {token}");
    }
    for (selector, d) in rules_where(|s| {
        (s.ends_with("::before") || s.ends_with("::after"))
            && [
                ".voice-bubble",
                ".voice-list",
                ".voice-compose",
                ".voice-status",
            ]
            .iter()
            .any(|c| s.contains(c))
    }) {
        for p in ["background", "background-color", "background-image"] {
            assert!(
                matches!(value(&d, p), None | Some("none" | "transparent")),
                "`{selector}` still paints a halo ({p}): {d}"
            );
        }
    }
}

/// R45 (round 4; replaces round 3's `the_halos_take_the_pointer_and_the_gaps_do_not`, whose
/// halos are gone): what is frosted takes the pointer and the rest lets it through to the page:
/// the chat keeps `pointer-events:none`, the compact core and list do not set `auto`, and the
/// bubbles and the composer themselves take it (`pointer-events:auto`, R16's rule on the frosted
/// parts). Passes today; it guards the pointer while the halos go.
#[test]
fn the_frosted_parts_take_the_pointer_and_the_gaps_do_not() {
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
    for (what, classes) in [
        ("the bubbles", &["voice-bubble"][..]),
        ("the composer", &["voice-compose"][..]),
    ] {
        assert_eq!(
            frosted_value(classes, None, &["pointer-events"]).as_deref(),
            Some("auto"),
            "{SHEET}: {what} do not take the pointer"
        );
    }
}

/// The first `var(--x)` of a value, as `var(--x)`.
fn first_var(v: &str) -> Option<String> {
    let at = v.find("var(--")?;
    let end = at + v[at..].find(')')?;
    Some(v[at..=end].to_string())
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

/// R36 (round 4; replaces round 3's `the_voice_page_fades_under_the_bar`, R18's /voice part): on
/// the `/voice` page there is no veil or fade under the top bar, whose own translucent backdrop
/// does it as on every other page: no rule for the page (`voice-page`, `voice-log`) masks the
/// scroller with a gradient transparent at the top or draws a `::before`/`::after` stuck under the
/// bar with a gradient. (The expanded bottom chat keeps its top fade:
/// `the_expanded_history_fades_at_its_top`.) Fails today: `.voice-page::before` is a veil.
#[test]
fn the_voice_page_has_no_veil_under_the_bar() {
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
        !faded,
        "{SHEET}: a veil or fade under the bar on /voice: {page:?}"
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

/// Whether `selector` is the AI button's box: `.voice` (in a state or not) or its `.voice-button`.
fn is_the_button(selector: &str) -> bool {
    let s = selector.trim();
    (s.starts_with(".voice") && !s.contains(' ') && !s.starts_with(".voice-"))
        || s.ends_with(".voice-button")
}

/// R21 (round 3), adapted by R58 (round 6): the button moves between the bar and the open chat
/// only for those who did not ask for less motion. Round 3 also asked a CSS transition of `top`
/// (or `bottom`, `transform`...) on `.voice` inside `prefers-reduced-motion:no-preference`; with the
/// button in the bar's row (R58) the move is a FLIP run by `voice.js` (voice_js_tests'
/// `the_button_rests_in_the_bar_and_flips_only_for_the_user`, which also asks for no FLIP under
/// reduced motion), so that half is dropped. Kept: outside that block no rule for the button
/// (`.voice` or its `.voice-button`) transitions its position. Passes today; a guard.
#[test]
fn the_button_slides_into_the_chat_only_with_motion() {
    let css = desktop();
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

/// R58 (round 6; replaces R21's `search_slides_into_the_freed_space`, which asked the bar to
/// give Search the button's room under `[data-open]` and to slide it there): the button's slot
/// stays in the bar's row (or collapses by itself), so Search no longer moves when the chat opens:
/// no rule under the open chat (a selector with `data-open` or the early `voice-open`) changes the
/// offset of `.bar` or `.search-btn` (`padding-right`, `margin-right`, their inline forms,
/// `transform`, `translate`). Fails today: `body:has(.voice[data-open]) .bar` sets
/// `padding-right:20px`.
#[test]
fn nothing_in_the_bar_moves_when_the_chat_opens() {
    let mut moves = Vec::new();
    for sheet in BAR_SHEETS {
        for (list, d) in rules(&uncommented(&source(sheet))) {
            for s in selectors(&list) {
                if !(s.ends_with(".bar") || s.ends_with(".search-btn")) {
                    continue;
                }
                if !(s.contains("data-open") || s.contains("voice-open")) {
                    continue;
                }
                for p in OFFSETS {
                    if let Some(v) = value(&d, p) {
                        moves.push(format!("{sheet}: `{s}` {p}:{v}"));
                    }
                }
            }
        }
    }
    assert!(
        moves.is_empty(),
        "Search moves when the chat opens:\n{}",
        moves.join("\n")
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
///
/// Round 4 (R42) adapted it: at rest the button is a bar control as tall as Search
/// (`at_rest_the_button_is_as_tall_as_search`), so it is no longer exactly the mark's 24px; it
/// keeps its relation to the mark by never being smaller than it.
#[test]
fn the_resting_button_is_the_size_of_the_mark() {
    let mark = mark_size();
    let (w, h, scale) = button_size("");
    for (what, side) in [("width", w), ("height", h)] {
        assert!(
            side * scale >= mark - 0.5,
            "{SHEET}: at rest the button's {what} is {side}px x {scale} = {}px, smaller than the mark's {mark}px",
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
///
/// Adapted by R59 (round 6): in the open chat and on `/voice` the button is as tall as the input's
/// one line, 40px (`the_button_is_as_tall_as_the_input_line`); the 48px is kept at the Q pie's
/// centre only.
#[test]
fn the_button_keeps_its_full_size_off_the_bar() {
    for state in [".voice[data-place=\"cursor\"]"] {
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

// ---- task 351, round 3, second part: the icon of each state, the close top left, maximize ------

/// The state the button's icon is chosen in (R28).
#[derive(Clone, Copy, Debug)]
struct IconState {
    activity: &'static str,
    draft: bool,
    hover: bool,
    /// Round 8 (R64): the button in the open chat (`#voice[data-open]`, the button inside
    /// `.voice`), or at rest in the bar's slot (`.voice-slot`, not inside `.voice`).
    open: bool,
}

/// `text` split at its top-level (outside brackets) commas.
fn arguments(text: &str) -> Vec<String> {
    selectors(text)
}

/// The simple selectors of a compound or a descendant chain (`.voice[data-activity="x"]
/// .voice-button:hover`): `[...]`, `:name(...)`, `:name`, `::name`, `.class`, `#id`, a type,
/// with the combinators dropped.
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
            if c == ':' && i < chars.len() && chars[i] == ':' {
                i += 1;
            }
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '-' || chars[i] == '_')
            {
                i += 1;
            }
            if i < chars.len() && chars[i] == '(' {
                let mut depth = 0;
                while i < chars.len() {
                    match chars[i] {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
        }
        out.push(chars[start..i.min(chars.len())].iter().collect());
    }
    out
}

/// Whether `selector` picks the icon `role` of the button in `state`, and its specificity, read
/// the way the sheet is meant to write it: `[data-activity="x"]`, `[data-draft]`, `[data-open]`,
/// `:hover`/`:focus-visible`/`:focus-within`, `[data-voice-icon]`/`[data-voice-icon="role"]`,
/// `:not()`, `:is()`, `:where()`; classes, ids and types are taken as the structure; any other
/// attribute (`[data-place]`, `[inert]`, ...) is another context, and a pseudo-element is not the
/// icon. `None` when it does not pick it. Round 8 (R64): `[data-open]` holds only in the open
/// chat; `.voice` (the button inside `#voice`) only there too, `.voice-slot` (the button in the
/// bar) only at rest; `.voice-open`, `.palette-open` and `.in-preview` (on `<html>`) never.
fn picks(selector: &str, state: IconState, role: &str) -> Option<(u32, u32, u32)> {
    let mut spec = (0, 0, 0);
    for simple in simple_selectors(selector) {
        let (holds, s) = simple_holds(&simple, state, role)?;
        if !holds {
            return None;
        }
        spec = (spec.0 + s.0, spec.1 + s.1, spec.2 + s.2);
    }
    Some(spec)
}

/// One simple selector of [`picks`]: whether it holds, and its specificity; `None` for a
/// pseudo-element.
fn simple_holds(simple: &str, state: IconState, role: &str) -> Option<(bool, (u32, u32, u32))> {
    let class = (0, 1, 0);
    if simple.starts_with("::") {
        return None;
    }
    if let Some(inner) = simple.strip_prefix('[') {
        let inner = inner.trim_end_matches(']');
        let (name, wanted) = match inner.split_once('=') {
            Some((n, v)) => (n.trim(), Some(v.trim().trim_matches(['"', '\'']))),
            None => (inner.trim(), None),
        };
        let holds = match (name, wanted) {
            ("data-activity", Some(v)) => v == state.activity,
            ("data-activity", None) => true,
            ("data-draft", _) => state.draft,
            ("data-open", _) => state.open,
            ("data-voice-icon", Some(v)) => v == role,
            ("data-voice-icon", None) => true,
            _ => false,
        };
        return Some((holds, class));
    }
    if let Some(rest) = simple.strip_prefix(':') {
        let (name, args) = match rest.split_once('(') {
            Some((n, a)) => (n, Some(a.strip_suffix(')').unwrap_or(a))),
            None => (rest, None),
        };
        let any = |args: &str| {
            arguments(args)
                .iter()
                .filter_map(|a| picks(a, state, role))
                .max()
        };
        return Some(match (name, args) {
            ("hover" | "focus-visible" | "focus-within" | "focus", _) => (state.hover, class),
            ("not", Some(a)) => {
                let inner = arguments(a)
                    .iter()
                    .filter_map(|x| {
                        simple_selectors(x)
                            .iter()
                            .map(|s| simple_holds(s, state, role).map(|h| h.0))
                            .collect::<Option<Vec<bool>>>()
                            .map(|all| all.iter().all(|h| *h))
                    })
                    .any(|h| h);
                (!inner, class)
            }
            ("is", Some(a)) => match any(a) {
                Some(s) => (true, s),
                None => (false, class),
            },
            ("where", Some(a)) => (any(a).is_some(), (0, 0, 0)),
            ("has", _) => (false, class),
            _ => (true, class),
        });
    }
    if simple.starts_with('.') {
        let holds = match simple {
            ".voice" => state.open,
            ".voice-slot" => !state.open,
            ".voice-open" | ".palette-open" | ".in-preview" => false,
            _ => true,
        };
        return Some((holds, class));
    }
    if simple.starts_with('#') {
        return Some((simple != "#voice" || state.open, (1, 0, 0)));
    }
    Some((true, (0, 0, 1)))
}

/// The icons of the button that show in `state`: the cascade (specificity, then order) of
/// `display`, `opacity` and `visibility` over the rules of the sheet whose last part names an icon
/// (`data-voice-icon` or `.voice-icon`), outside forced-colors and reduced motion (a device that
/// hovers is assumed: `(hover:hover)` blocks count).
fn icons_shown(sheet: &str, state: IconState) -> Vec<&'static str> {
    let css = uncommented(sheet);
    let css = without_media(&css, "forced-colors");
    let css = without_media(&css, "prefers-reduced-motion:reduce");
    let found: Vec<(String, String)> = rules(&css)
        .into_iter()
        .flat_map(|(list, d)| {
            selectors(&list)
                .into_iter()
                .map(move |s| (s, d.clone()))
                .collect::<Vec<_>>()
        })
        .filter(|(s, _)| {
            let tail = s
                .rsplit(|c: char| c.is_whitespace() || c == '>')
                .next()
                .unwrap_or("");
            tail.contains("data-voice-icon") || tail.contains(".voice-icon")
        })
        .collect();
    let roles = [
        "idle",
        "thinking",
        "talking",
        "pause",
        "play",
        "listening",
        "send",
    ];
    roles
        .into_iter()
        .filter(|role| {
            let winner = |property: &str| {
                let mut best: Option<((u32, u32, u32), String)> = None;
                for (s, d) in &found {
                    if let (Some(spec), Some(v)) = (picks(s, state, role), value(d, property))
                        && best.as_ref().is_none_or(|(b, _)| spec >= *b)
                    {
                        best = Some((spec, v.trim_end_matches("!important").trim().to_string()));
                    }
                }
                best.map(|(_, v)| v)
            };
            winner("display").as_deref() != Some("none")
                && winner("opacity")
                    .and_then(|o| o.trim_end_matches('%').parse::<f64>().ok())
                    .is_none_or(|o| o > 0.0)
                && winner("visibility").as_deref() != Some("hidden")
        })
        .collect()
}

/// R28 (round 3, sketch `icons`): the button shows exactly one icon (`[data-voice-icon]` inside
/// it), the first that matches: a draft (`#voice[data-draft]`) → send; paused → play; talking or
/// listening with hover or keyboard focus → pause (what a click does); then talking, listening,
/// thinking, idle. Every activity is read with and without a draft and with and without hover; a
/// hidden icon is `display:none`, `opacity:0` or `visibility:hidden` (a fade between them is
/// fine). Fails today: the button has one icon and no rule names one.
#[test]
fn the_button_shows_the_icon_of_its_state() {
    let wrong = icon_state_errors(&source(SHEET));
    assert!(
        wrong.is_empty(),
        "{SHEET}: the button's icon does not follow its state:\n{}",
        wrong.join("\n")
    );
}

/// The states in which `sheet` shows other icons than the one wanted (see
/// [`the_button_shows_the_icon_of_its_state`]).
fn icon_state_errors(sheet: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    for activity in ["idle", "thinking", "talking", "listening", "paused"] {
        for draft in [false, true] {
            for hover in [false, true] {
                let state = IconState {
                    activity,
                    draft,
                    hover,
                    open: true,
                };
                let wanted = if draft {
                    "send"
                } else if activity == "paused" {
                    "play"
                } else if hover && matches!(activity, "talking" | "listening") {
                    "pause"
                } else if hover && activity == "idle" {
                    // task 358 (R25, round 3): in text mode with an empty composer a click
                    // starts the mic: play on hover
                    "play"
                } else {
                    activity
                };
                let shown = icons_shown(sheet, state);
                if shown != [wanted] {
                    wrong.push(format!("{state:?}: shows {shown:?}, not [{wanted:?}]"));
                }
            }
        }
    }
    wrong
}

/// The `@keyframes` an animation value of `d` names, among `defined`.
fn animated_with(d: &str, defined: &[String]) -> Option<String> {
    let a = value(d, "animation").or(value(d, "animation-name"))?;
    defined
        .iter()
        .find(|k| a.split([' ', ',']).any(|w| w == k.as_str()))
        .cloned()
}

/// R28 (round 3, sketch `icons`): the icons carry the motion, only inside
/// `prefers-reduced-motion:no-preference` (outside it nothing animates: held by
/// `the_voice_motion_respects_reduced_motion`): the thinking loader's spokes chase
/// (`[data-voice-icon="thinking"] ...`) and the bars (`.wave`) move, two different `@keyframes` of
/// this sheet.
///
/// Round 4 (R39, its correction, sketch `icons` "The wave, right to left") adapted it: it asked
/// the talking bars and the listening level lines (`.lv`, `.l1`..`.l4`) to move out of step, each
/// with its own timing. Now both icons' bars `.w1`..`.w6` (the mic's two stubs included) move as
/// one wave travelling right to left: a `.wave` animation reaches both the talking and the
/// listening icon, every bar has the same `animation-duration`, the `animation-delay`s strictly
/// decrease from `.w1` (left) to `.w6` (right), each step under half the period, and nothing stops
/// the `.stub`s. Fails today: the bars have their own durations and delays, and the listening icon
/// has no `.wave`.
#[test]
fn the_icons_move_only_with_motion() {
    if let Err(why) = icon_motion(&source(SHEET)) {
        panic!("{SHEET}: {why}");
    }
}

/// The times (`1.2s`, `-.15s`, `150ms`) of an `animation` shorthand or a time property, in s.
fn times(v: &str) -> Vec<f64> {
    v.split([' ', ','])
        .filter_map(|w| {
            if let Some(ms) = w.strip_suffix("ms") {
                ms.parse::<f64>().ok().map(|t| t / 1000.0)
            } else {
                w.strip_suffix('s').and_then(|t| t.parse().ok())
            }
        })
        .collect()
}

/// Why `sheet`'s icons do not move as [`the_icons_move_only_with_motion`] wants, if they do not.
fn icon_motion(sheet: &str) -> Result<(), String> {
    let css = without_media(&uncommented(sheet), "prefers-reduced-motion:reduce");
    let defined = keyframes(&css);
    let flat = |css: &str| -> Vec<(String, String)> {
        rules(css)
            .into_iter()
            .flat_map(|(list, d)| {
                selectors(&list)
                    .into_iter()
                    .map(move |s| (s, d.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let moving = flat(&media(&css, "prefers-reduced-motion:no-preference").join("\n"));
    let all = flat(&css);
    let in_voice = |s: &str| s.contains("voice");
    let has = |s: &str, class: &str| simple_selectors(s).iter().any(|x| x == class);
    let spokes = moving
        .iter()
        .filter(|(s, _)| s.contains("[data-voice-icon=\"thinking\"]"))
        .find_map(|(_, d)| animated_with(d, &defined))
        .ok_or("the thinking loader has no animation of this sheet inside no-preference")?;
    let mut wave = None;
    for icon in ["talking", "listening"] {
        let marker = format!("[data-voice-icon=\"{icon}\"]");
        let found = moving
            .iter()
            .filter(|(s, _)| {
                in_voice(s)
                    && has(s, ".wave")
                    && (s.contains(&marker) || !s.contains("data-voice-icon"))
            })
            .find_map(|(_, d)| animated_with(d, &defined))
            .ok_or(format!(
                "the {icon} icon's bars (.wave) have no animation of this sheet inside no-preference"
            ))?;
        wave = Some(found);
    }
    let wave = wave.unwrap_or_default();
    if spokes == wave {
        return Err(format!(
            "the spokes and the bars share an animation: {spokes}"
        ));
    }
    // each bar's duration and delay, the later rule winning: `.wave` first, then its own `.wN`
    let mut timing = vec![(None::<f64>, 0.0f64); 6];
    for (s, d) in &all {
        if !in_voice(s) {
            continue;
        }
        let bars: Vec<usize> = (1..=6)
            .filter(|n| {
                has(s, &format!(".w{n}"))
                    || (has(s, ".wave") && !(1..=6).any(|m| has(s, &format!(".w{m}"))))
            })
            .map(|n| n - 1)
            .collect();
        for b in bars {
            if let Some(a) = value(d, "animation") {
                let t = times(a);
                if let Some(first) = t.first() {
                    timing[b].0 = Some(*first);
                }
                timing[b].1 = t.get(1).copied().unwrap_or(0.0);
            }
            if let Some(v) = value(d, "animation-duration") {
                timing[b].0 = times(v).first().copied();
            }
            if let Some(v) = value(d, "animation-delay") {
                timing[b].1 = times(v).first().copied().unwrap_or(0.0);
            }
        }
    }
    let period = timing[0].0.ok_or("the bar .w1 has no duration")?;
    if timing.iter().any(|(t, _)| *t != Some(period)) {
        return Err(format!("the bars do not share one duration: {timing:?}"));
    }
    for k in 0..5 {
        let step = timing[k].1 - timing[k + 1].1;
        if step <= 0.0 {
            return Err(format!(
                "the delay of .w{} is not more negative than .w{}'s, so the crest does not run right to left: {timing:?}",
                k + 2,
                k + 1
            ));
        }
        if step >= period / 2.0 {
            return Err(format!(
                "the step from .w{} to .w{} is half the period or more: {timing:?}",
                k + 1,
                k + 2
            ));
        }
    }
    for (s, d) in &all {
        if in_voice(s)
            && has(s, ".stub")
            && [value(d, "animation"), value(d, "animation-name")].contains(&Some("none"))
        {
            return Err(format!("`{s}` stops the mic's stubs"));
        }
    }
    Ok(())
}

/// R29 (round 3): the close (×) sits at the chat's top left: the rule that places it (`.voice-
/// close`, `[data-voice-close]` or the tools row `.voice-tools`) sets `top` and `left` (or
/// `inset-inline-start`), and none of them pins it by `right`. Fails today: the tools sit at the
/// top right.
#[test]
fn the_close_sits_at_the_chats_top_left() {
    let placing = rules_where(|s| {
        s.ends_with(".voice-tools")
            || s.ends_with(".voice-close")
            || s.ends_with("[data-voice-close]")
    });
    let set = |p: &str| {
        placing
            .iter()
            .filter_map(|(_, d)| value(d, p))
            .filter(|v| *v != "auto")
            .count()
            > 0
    };
    assert!(
        set("left") || set("inset-inline-start"),
        "{SHEET}: the close is not placed from the left: {placing:?}"
    );
    assert!(
        set("top"),
        "{SHEET}: the close is not placed from the top: {placing:?}"
    );
    assert!(
        !set("right") && !set("inset-inline-end"),
        "{SHEET}: the close is still pinned to the right: {placing:?}"
    );
}

/// R32 (round 3): the maximize link takes the pointer back in the chat that lets it through
/// (`.voice-chat{pointer-events:none}`): a `pointer-events:auto` rule names it (`.voice-maximize`,
/// `[data-voice-maximize]`, the chat's tools `.voice-tool`, or the chat's links `.voice-chat a`).
/// Fails today: only the chat's buttons take it back.
#[test]
fn the_maximize_link_takes_the_pointer() {
    let auto: Vec<String> = rules_where(|_| true)
        .into_iter()
        .filter(|(_, d)| value(d, "pointer-events") == Some("auto"))
        .map(|(s, _)| s)
        .collect();
    let takes = auto.iter().any(|s| {
        s.contains("voice-maximize")
            || s.contains("data-voice-maximize")
            || s.ends_with(".voice-tool")
            || (s.contains(".voice-chat") && s.ends_with(" a"))
    });
    assert!(
        takes,
        "{SHEET}: the maximize link does not take the pointer (pointer-events:auto): {auto:?}"
    );
}

/// The icon readers read right (passes today).
#[test]
fn the_icon_readers_read_right() {
    assert_eq!(
        simple_selectors(
            ".voice[data-activity=\"talking\"] .voice-button:hover [data-voice-icon=\"pause\"]"
        ),
        [
            ".voice",
            "[data-activity=\"talking\"]",
            ".voice-button",
            ":hover",
            "[data-voice-icon=\"pause\"]"
        ]
    );
    let talking_hover = IconState {
        activity: "talking",
        draft: false,
        hover: true,
        open: true,
    };
    let s = ".voice[data-activity=\"talking\"] .voice-button:hover [data-voice-icon=\"pause\"]";
    assert_eq!(picks(s, talking_hover, "pause"), Some((0, 5, 0)));
    assert_eq!(picks(s, talking_hover, "talking"), None);
    assert_eq!(
        picks(
            s,
            IconState {
                hover: false,
                ..talking_hover
            },
            "pause"
        ),
        None
    );
    let not_draft = ".voice:not([data-draft]) [data-voice-icon=\"idle\"]";
    assert!(picks(not_draft, talking_hover, "idle").is_some());
    assert!(
        picks(
            not_draft,
            IconState {
                draft: true,
                ..talking_hover
            },
            "idle"
        )
        .is_none()
    );
    assert!(
        picks(
            ".voice:is([data-activity=\"talking\"],[data-activity=\"listening\"]) [data-voice-icon=\"talking\"]",
            talking_hover,
            "talking"
        )
        .is_some()
    );
    assert!(picks(".voice-icon::after", talking_hover, "idle").is_none());
    // a sheet written as the sketch `icons` says passes both icon tests; the present one fails
    assert_eq!(icon_state_errors(ICON_SHEET), Vec::<String>::new());
    assert_eq!(icon_motion(ICON_SHEET), Ok(()));
    let no_pause = ICON_SHEET.replace(
        "[data-voice-icon=\"pause\"]{display:flex}",
        "[data-voice-icon=\"pause\"]{}",
    );
    assert_eq!(
        icon_state_errors(&no_pause).len(),
        2,
        "pause on hover, talking and listening"
    );
    let no_draft = ICON_SHEET.replace(
        ".voice[data-draft] [data-voice-icon",
        ".voice [data-voice-icon",
    );
    assert!(!icon_state_errors(&no_draft).is_empty(), "send wins");
    let in_step = ICON_SHEET
        .replace("-.15s", "-.1s")
        .replace("-.3s", "-.1s")
        .replace("-.45s", "-.1s")
        .replace("-.6s", "-.1s")
        .replace("-.75s", "-.1s");
    assert!(icon_motion(&in_step).is_err(), "bars in step");
    let left_to_right = ICON_SHEET
        .replace(".w2{animation-delay:-.15s}", ".w2{animation-delay:-.75s}")
        .replace(".w6{animation-delay:-.75s}", ".w6{animation-delay:-.15s}");
    assert!(
        icon_motion(&left_to_right).is_err(),
        "the crest runs the wrong way"
    );
    let own_pace = ICON_SHEET.replace(
        ".w3{animation-delay:-.3s}",
        ".w3{animation-delay:-.3s;animation-duration:.9s}",
    );
    assert!(icon_motion(&own_pace).is_err(), "a bar at its own pace");
    let talking_only = ICON_SHEET.replace(",[data-voice-icon=\"listening\"]) .wave", ") .wave");
    assert!(
        icon_motion(&talking_only).is_err(),
        "the listening bars still"
    );
    assert_eq!(times("voice-wave 1.2s ease -150ms infinite"), [1.2, -0.15]);
}

/// A sheet that shows the button's icons as the sketch `icons` says (the readers' check).
const ICON_SHEET: &str = r#"
.voice-icon{display:none}
.voice:not([data-draft])[data-activity="idle"] [data-voice-icon="idle"],
.voice:not([data-draft])[data-activity="thinking"] [data-voice-icon="thinking"],
.voice:not([data-draft])[data-activity="talking"] [data-voice-icon="talking"],
.voice:not([data-draft])[data-activity="listening"] [data-voice-icon="listening"],
.voice:not([data-draft])[data-activity="paused"] [data-voice-icon="play"],
.voice[data-draft] [data-voice-icon="send"]{display:flex}
@media (hover:hover){
.voice:not([data-draft]):is([data-activity="talking"],[data-activity="listening"]) .voice-button:hover [data-voice-icon="pause"]{display:flex}
.voice:not([data-draft]):is([data-activity="talking"],[data-activity="listening"]) .voice-button:hover :is([data-voice-icon="talking"],[data-voice-icon="listening"]){opacity:0}
.voice:not([data-draft])[data-activity="idle"] .voice-button:hover [data-voice-icon="play"]{display:flex}
.voice:not([data-draft])[data-activity="idle"] .voice-button:hover [data-voice-icon="idle"]{opacity:0}
}
@media (prefers-reduced-motion:no-preference){
.voice [data-voice-icon="thinking"] path{animation:voice-spoke .8s linear infinite}
.voice :is([data-voice-icon="talking"],[data-voice-icon="listening"]) .wave{animation:voice-wave 1.2s cubic-bezier(.37,0,.63,1) infinite}
}
.voice .w2{animation-delay:-.15s}
.voice .w3{animation-delay:-.3s}
.voice .w4{animation-delay:-.45s}
.voice .w5{animation-delay:-.6s}
.voice .w6{animation-delay:-.75s}
@keyframes voice-spoke{0%{opacity:1}100%{opacity:.2}}
@keyframes voice-wave{0%,100%{transform:scaleY(var(--lo))}50%{transform:scaleY(var(--hi))}}
"#;

// ---- task 351, round 4: the button with the bar, the composer's row, scroll-back, /voice -------

/// The sheet the look is read from: `SHEET` (comments removed) on a wide light screen with a
/// fine pointer: no narrow-screen, coarse-pointer, forced-colors, dark or reduced-motion blocks.
fn look_css() -> String {
    let mut css = desktop();
    for q in [
        "pointer:coarse",
        "forced-colors",
        "prefers-color-scheme:dark",
        "prefers-reduced-motion:reduce",
    ] {
        css = without_media(&css, q);
    }
    css
}

/// The last compound of a selector (after its last combinator outside brackets).
fn last_compound(selector: &str) -> &str {
    let mut depth = 0usize;
    let mut start = 0;
    for (i, c) in selector.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            c if depth == 0 && (c.is_whitespace() || matches!(c, '>' | '+' | '~')) => {
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    &selector[start..]
}

/// Where `#voice` is: at rest in the bar (all false), in the open chat, at Q's pie (`cursor`),
/// on the `/voice` page, under a pop-up (`inert`); `hover` for a hovered or focused control.
/// Round 6: `palette` while the search palette is open (`.palette-open` on `<html>`, R52), `early`
/// while the early restore's `.voice-open` is on `<html>` (R53), `jump` while `#voice[data-jump]`.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    open: bool,
    cursor: bool,
    page: bool,
    inert: bool,
    hover: bool,
    palette: bool,
    early: bool,
    jump: bool,
}

/// One simple selector of [`place_picks`]: whether it holds in `place`, and its specificity;
/// `None` for a pseudo-element. The activity is idle and there is no draft.
fn place_holds(simple: &str, place: Place) -> Option<(bool, (u32, u32, u32))> {
    let class = (0, 1, 0);
    if simple.starts_with("::") {
        return None;
    }
    if let Some(inner) = simple.strip_prefix('[') {
        let inner = inner.trim_end_matches(']');
        let (name, wanted) = match inner.split_once('=') {
            Some((n, v)) => (n.trim(), Some(v.trim().trim_matches(['"', '\'']))),
            None => (inner.trim(), None),
        };
        let holds = match (name, wanted) {
            ("data-open", _) => place.open,
            ("data-place", Some("cursor")) => place.cursor,
            ("data-page", _) => place.page,
            ("inert", _) => place.inert,
            ("data-jump", _) => place.jump,
            ("data-activity", None) => true,
            ("data-activity", Some(v)) => v == "idle",
            _ => false,
        };
        return Some((holds, class));
    }
    if let Some(rest) = simple.strip_prefix(':') {
        let (name, args) = match rest.split_once('(') {
            Some((n, a)) => (n, Some(a.strip_suffix(')').unwrap_or(a))),
            None => (rest, None),
        };
        let any = |args: &str| {
            arguments(args)
                .iter()
                .filter_map(|a| place_picks(a, place))
                .max()
        };
        return Some(match (name, args) {
            ("hover" | "focus-visible" | "focus" | "focus-within", _) => (place.hover, class),
            ("not", Some(a)) => (any(a).is_none(), class),
            ("is", Some(a)) => match any(a) {
                Some(s) => (true, s),
                None => (false, class),
            },
            ("where", Some(a)) => (any(a).is_some(), (0, 0, 0)),
            ("has", _) => (false, class),
            _ => (true, class),
        });
    }
    if simple.starts_with('.') {
        let holds = match simple {
            ".in-preview" => false,
            ".palette-open" => place.palette,
            ".voice-open" => place.early,
            // task 403: on the chat page and at Q's pie the button is in #voice, not in the bar's
            // slot (in the open chat the slot says `data-open`, which its rules read)
            ".voice-slot" => !(place.page || place.cursor),
            _ => true,
        };
        return Some((holds, class));
    }
    if simple.starts_with('#') {
        return Some((true, (1, 0, 0)));
    }
    Some((true, (0, 0, 1)))
}

/// Whether `selector` picks its element with `#voice` in `place`, and its specificity.
fn place_picks(selector: &str, place: Place) -> Option<(u32, u32, u32)> {
    let mut spec = (0, 0, 0);
    for simple in simple_selectors(selector) {
        let (holds, s) = place_holds(&simple, place)?;
        if !holds {
            return None;
        }
        spec = (spec.0 + s.0, spec.1 + s.1, spec.2 + s.2);
    }
    Some(spec)
}

/// The value the cascade of `css` gives the first found of `properties` on the element of class
/// `class` (the last compound of a selector names `.class`, no pseudo-element) with `#voice` in
/// `place`: the highest specificity wins, then the later rule.
fn cascade(css: &str, class: &str, place: Place, properties: &[&str]) -> Option<String> {
    let wanted = format!(".{class}");
    let mut best: Option<((u32, u32, u32), String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            let simples = simple_selectors(last_compound(&s));
            if !simples.contains(&wanted) || simples.iter().any(|x| x.starts_with("::")) {
                continue;
            }
            let Some(spec) = place_picks(&s, place) else {
                continue;
            };
            for p in properties {
                if let Some(v) = value(&d, p)
                    && best.as_ref().is_none_or(|(b, _)| spec >= *b)
                {
                    best = Some((spec, v.to_string()));
                }
            }
        }
    }
    best.map(|(_, v)| v)
}

const REST: Place = Place {
    open: false,
    cursor: false,
    page: false,
    inert: false,
    hover: false,
    palette: false,
    early: false,
    jump: false,
};
const OPEN: Place = Place { open: true, ..REST };
const CURSOR: Place = Place {
    cursor: true,
    ..REST
};
const PAGE: Place = Place { page: true, ..REST };
const INERT: Place = Place {
    inert: true,
    ..REST
};
const HOVER: Place = Place {
    hover: true,
    ..REST
};

/// What lengths are measured against: the window's width and the font size of `em`.
#[derive(Clone, Copy)]
struct Units {
    width: f64,
    em: f64,
}

const WIDE: Units = Units {
    width: 1280.0,
    em: 16.0,
};
const PHONE: Units = Units {
    width: 390.0,
    em: 16.0,
};

/// `v` with every `var(--x[, fallback])` replaced by `(value)`, `vars` giving the values.
fn substitute(v: &str, vars: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut v = v.to_string();
    for _ in 0..32 {
        let Some(at) = v.find("var(") else {
            return Some(v);
        };
        let open = at + "var(".len();
        let mut depth = 1;
        let close = v[open..].char_indices().find_map(|(i, c)| {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(open + i);
                    }
                }
                _ => {}
            }
            None
        })?;
        let inner = &v[open..close];
        let (name, fallback) = match inner.split_once(',') {
            Some((n, f)) => (n.trim(), Some(f.trim().to_string())),
            None => (inner.trim(), None),
        };
        let found = vars(name).or(fallback)?;
        v.replace_range(at..=close, &format!("({found})"));
    }
    None
}

/// A CSS length expression in px: numbers with `px`, `%` (of the width), `vw`, `vh`, `rem`, `em`
/// or none, `+ - * /`, brackets, `calc()`, `min()`, `max()`, `clamp()`; `vars` gives the custom
/// properties. `None` when it cannot be read.
fn length(v: &str, units: Units, vars: &dyn Fn(&str) -> Option<String>) -> Option<f64> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        u: Units,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }
        fn expr(&mut self) -> Option<f64> {
            let mut v = self.term()?;
            loop {
                self.ws();
                match self.s.get(self.i) {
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
                self.ws();
                match self.s.get(self.i) {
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
        fn args(&mut self) -> Option<Vec<f64>> {
            let mut out = vec![self.expr()?];
            loop {
                self.ws();
                match self.s.get(self.i) {
                    Some(b',') => {
                        self.i += 1;
                        out.push(self.expr()?);
                    }
                    Some(b')') => {
                        self.i += 1;
                        return Some(out);
                    }
                    _ => return None,
                }
            }
        }
        fn factor(&mut self) -> Option<f64> {
            self.ws();
            let c = *self.s.get(self.i)?;
            if c == b'-' {
                self.i += 1;
                return Some(-self.factor()?);
            }
            if c == b'(' {
                self.i += 1;
                let v = self.expr()?;
                self.ws();
                (self.s.get(self.i) == Some(&b')')).then_some(())?;
                self.i += 1;
                return Some(v);
            }
            if c.is_ascii_alphabetic() {
                let start = self.i;
                while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                    self.i += 1;
                }
                let name = std::str::from_utf8(&self.s[start..self.i])
                    .ok()?
                    .to_string();
                (self.s.get(self.i) == Some(&b'(')).then_some(())?;
                self.i += 1;
                let a = self.args()?;
                return match (name.as_str(), a.as_slice()) {
                    ("calc", [x]) => Some(*x),
                    ("min", _) => a.iter().copied().reduce(f64::min),
                    ("max", _) => a.iter().copied().reduce(f64::max),
                    ("clamp", [lo, x, hi]) => Some(x.max(*lo).min(*hi)),
                    _ => None,
                };
            }
            let start = self.i;
            while self.i < self.s.len()
                && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.')
            {
                self.i += 1;
            }
            let n: f64 = std::str::from_utf8(&self.s[start..self.i])
                .ok()?
                .parse()
                .ok()?;
            let ustart = self.i;
            while self.i < self.s.len()
                && (self.s[self.i].is_ascii_alphabetic() || self.s[self.i] == b'%')
            {
                self.i += 1;
            }
            Some(match std::str::from_utf8(&self.s[ustart..self.i]).ok()? {
                "" | "px" => n,
                "%" | "vw" => n * self.u.width / 100.0,
                "vh" | "dvh" | "svh" => n * 8.0,
                "rem" => n * 16.0,
                "em" => n * self.u.em,
                _ => return None,
            })
        }
    }
    let text = substitute(v, vars)?;
    let mut p = P {
        s: text.as_bytes(),
        i: 0,
        u: units,
    };
    let out = p.expr()?;
    p.ws();
    (p.i == p.s.len()).then_some(out)
}

/// The custom properties of `css`'s rules for one of `scopes` (exact selectors) and of base.css's
/// `:root`/`html` (wide, or with its narrow blocks too when `narrow`), the later winning, this
/// sheet's after base.css's.
fn vars_of(css: &str, scopes: &[&str], narrow: bool) -> impl Fn(&str) -> Option<String> + use<> {
    let base = uncommented(&source("base.css"));
    let base = without_media(&base, "prefers-color-scheme:dark");
    let base = if narrow {
        base
    } else {
        without_media(&base, "max-width")
    };
    let mut found: Vec<(String, String)> = Vec::new();
    for (sheet, scopes) in [(base, &[":root", "html"][..]), (css.to_string(), scopes)] {
        for (list, d) in rules(&sheet) {
            if selectors(&list)
                .iter()
                .any(|s| scopes.contains(&s.as_str()))
            {
                for decl in d.split(';') {
                    if let Some((n, v)) = decl.split_once(':')
                        && n.trim().starts_with("--")
                    {
                        found.push((n.trim().to_string(), v.trim().to_string()));
                    }
                }
            }
        }
    }
    move |name: &str| {
        found
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .next_back()
    }
}

/// The scopes `#voice`'s custom properties come from in `place`.
fn voice_scopes(place: Place) -> Vec<&'static str> {
    let mut s = vec![":root", ".voice"];
    if place.open {
        s.push(".voice[data-open]");
    }
    if place.cursor {
        s.push(".voice[data-place=\"cursor\"]");
    }
    if place.page {
        s.push(".voice[data-page=\"voice\"]");
    }
    s
}

/// A side of a box property (`padding`/`margin`) from its long form or its shorthand: `side` is
/// 0 top, 1 right, 2 bottom, 3 left. `None` when unset.
fn box_side(d: &str, property: &str, side: usize) -> Option<String> {
    let long = format!("{property}-{}", ["top", "right", "bottom", "left"][side]);
    let mut found = None;
    for decl in d.split(';') {
        let Some((n, v)) = decl.split_once(':') else {
            continue;
        };
        let (n, v) = (n.trim(), v.trim());
        if n == long {
            found = Some(v.to_string());
        } else if n == property {
            let mut parts = Vec::new();
            let (mut depth, mut start) = (0usize, 0);
            for (i, c) in v.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    c if c.is_whitespace() && depth == 0 => {
                        if i > start {
                            parts.push(&v[start..i]);
                        }
                        start = i + 1;
                    }
                    _ => {}
                }
            }
            if start < v.len() {
                parts.push(&v[start..]);
            }
            let pick = match (parts.len(), side) {
                (1, _) => 0,
                (2, 0 | 2) | (3, 0) | (4, 0) => 0,
                (2, _) | (3, 1 | 3) | (4, 1) => 1,
                (3, 2) | (4, 2) => 2,
                (4, 3) => 3,
                _ => continue,
            };
            found = parts.get(pick).map(|p| p.to_string());
        }
    }
    found
}

/// The length the last rule of `css` for exactly one of `selectors` gives the side `side` of
/// `property` (0 when none does).
fn side_px(
    css: &str,
    selectors_: &[&str],
    property: &str,
    side: usize,
    units: Units,
    vars: &dyn Fn(&str) -> Option<String>,
) -> f64 {
    let mut raw = None;
    for (list, d) in rules(css) {
        if selectors(&list)
            .iter()
            .any(|s| selectors_.contains(&s.as_str()))
            && let Some(v) = box_side(&d, property, side)
        {
            raw = Some(v);
        }
    }
    raw.map_or(0.0, |v| {
        length(&v, units, vars)
            .unwrap_or_else(|| panic!("{selectors_:?} {property}: `{v}` is not a length"))
    })
}

/// The last value `css` gives `property` on exactly one of `selectors_`, as a length.
fn px_on(
    css: &str,
    selectors_: &[&str],
    property: &str,
    units: Units,
    vars: &dyn Fn(&str) -> Option<String>,
) -> Option<f64> {
    let mut raw = None;
    for (list, d) in rules(css) {
        if selectors(&list)
            .iter()
            .any(|s| selectors_.contains(&s.as_str()))
            && let Some(v) = value(&d, property)
        {
            raw = Some(v.to_string());
        }
    }
    raw.map(|v| {
        length(&v, units, vars)
            .unwrap_or_else(|| panic!("{selectors_:?} {property}: `{v}` is not a length"))
    })
}

/// R44 (round 4): at rest the AI button belongs to the bar: `#voice`'s `z-index` at rest is no
/// higher than the bar's (`ui/frame.css` `.bar`) and under a pop-up's `.modal` (30), so a pop-up
/// covers and blurs it with the bar; under a pop-up (`#voice[inert]`) it stays under 30 too. In
/// the open chat, at Q's pie and on `/voice` it stacks over the page and the toasts (over 40).
/// Fails today: `.voice` is 45 at rest.
#[test]
fn at_rest_the_button_stacks_with_the_bar() {
    let css = look_css();
    let bar: i32 = rules(&uncommented(&source("ui/frame.css")))
        .into_iter()
        .filter(|(l, _)| selectors(l).iter().any(|s| s == ".bar"))
        .filter_map(|(_, d)| value(&d, "z-index").and_then(|z| z.parse().ok()))
        .next_back()
        .expect("ui/frame.css: .bar has a z-index");
    let z = |place: Place| -> i32 {
        cascade(&css, "voice", place, &["z-index"])
            .unwrap_or_else(|| panic!("{SHEET}: #voice has no z-index in {place:?}"))
            .parse()
            .expect("a z-index number")
    };
    let rest = z(REST);
    assert!(
        rest <= bar && rest < 30,
        "{SHEET}: at rest #voice is z-index {rest}, over the bar ({bar}) or a pop-up (30)"
    );
    let inert = z(INERT);
    assert!(
        inert < 30,
        "{SHEET}: under a pop-up #voice is z-index {inert}, drawn over it (30)"
    );
    for (what, place) in [
        ("the open chat", OPEN),
        ("Q's pie", CURSOR),
        ("/voice", PAGE),
    ] {
        let above = z(place);
        assert!(
            above > 40,
            "{SHEET}: in {what} #voice is z-index {above}, under the toasts (40)"
        );
    }
}

/// The resting look of `.button` (`ui/button.css`).
fn button_look(property: &str) -> String {
    rules(&uncommented(&source("ui/button.css")))
        .into_iter()
        .filter(|(l, _)| selectors(l).iter().any(|s| s == ".button"))
        .filter_map(|(_, d)| value(&d, property).map(str::to_string))
        .next_back()
        .unwrap_or_else(|| panic!("ui/button.css: .button has no {property}"))
}

/// Search's own rule (`.search-btn` in `ui/search.css`, or this sheet or frame.css), last wins.
fn search_value(property: &str) -> Option<String> {
    ["ui/search.css", "ui/frame.css", SHEET]
        .iter()
        .flat_map(|sheet| rules(&uncommented(&source(sheet))))
        .filter(|(l, _)| selectors(l).iter().any(|s| s == ".search-btn"))
        .filter_map(|(_, d)| value(&d, property).map(str::to_string))
        .next_back()
}

/// R42 (round 4): at rest in the bar the AI button looks like the bar's other controls, not a blue
/// disc: its background and border are `.button`'s (`ui/button.css`), its colour `.button`'s or
/// `--muted`, its corner radius Search's (`.search-btn`, not a circle next to a pill), and hovered
/// or focused it turns accent (colour or border). In the open chat, at Q's pie and on `/voice` it
/// keeps the accent fill. Fails today: at rest it is a round accent disc.
#[test]
fn at_rest_the_button_looks_like_the_bars_controls() {
    let css = look_css();
    let get = |place: Place, p: &[&str]| cascade(&css, "voice-button", place, p);
    let mut wrong = Vec::new();
    let background = get(REST, &["background", "background-color"]);
    if background.as_deref() != Some(button_look("background").as_str()) {
        wrong.push(format!(
            "background {background:?}, not .button's {}",
            button_look("background")
        ));
    }
    let border = get(REST, &["border"]);
    if border.as_deref() != Some(button_look("border").as_str()) {
        wrong.push(format!(
            "border {border:?}, not .button's {}",
            button_look("border")
        ));
    }
    let colour = get(REST, &["color"]);
    if !colour
        .as_deref()
        .is_some_and(|c| c == button_look("color") || c == "var(--muted)")
    {
        wrong.push(format!("colour {colour:?}, not .button's or --muted"));
    }
    let radius = get(REST, &["border-radius"]);
    let search = search_value("border-radius");
    if radius.is_none() || radius != search || radius.as_deref() == Some("50%") {
        wrong.push(format!("border-radius {radius:?}, not Search's {search:?}"));
    }
    let hovered = [
        get(HOVER, &["color"]),
        get(HOVER, &["border-color", "border"]),
    ];
    if !hovered
        .iter()
        .any(|v| v.as_deref().is_some_and(|v| v.contains("var(--accent)")))
    {
        wrong.push(format!(
            "hovered or focused it does not turn accent: {hovered:?}"
        ));
    }
    for (what, place) in [
        ("the open chat", OPEN),
        ("Q's pie", CURSOR),
        ("/voice", PAGE),
    ] {
        let fill = get(place, &["background", "background-color"]);
        if !fill.as_deref().is_some_and(|f| f.contains("var(--accent)")) {
            wrong.push(format!("in {what} its fill is {fill:?}, not the accent"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}: the resting button:\n{}",
        wrong.join("\n")
    );
}

/// R42 (round 4): at rest the AI button is as tall as Search beside it: both heights are stated
/// (`height` or `min-height`; Search's in `ui/search.css`) and equal. Fails today: Search states
/// no height (it is as tall as its text and padding), and the button is 24px.
#[test]
fn at_rest_the_button_is_as_tall_as_search() {
    let css = look_css();
    let vars = vars_of(&css, &voice_scopes(REST), false);
    let search = search_value("height")
        .or_else(|| search_value("min-height"))
        .unwrap_or_else(|| panic!("ui/search.css: .search-btn states no height to match"));
    let search = length(&search, WIDE, &vars).unwrap_or_else(|| panic!("Search's height {search}"));
    let (_, h, scale) = button_size("");
    assert!(
        (h * scale - search).abs() < 0.5,
        "{SHEET}: at rest the button is {}px tall, Search {search}px",
        h * scale
    );
}

/// R43 (round 4; replaces round 2's `the_badge_sits_outside_the_activity_ring`, R15, whose ring
/// is gone and whose red count beside the button is now a dot on it): the waiting badge is a small
/// accent dot at the button's top right corner, overlapping its edge: `background:var(--accent)`,
/// as wide as tall and at most 10px, round, `position:absolute` pinned by `top` and `right` within
/// a few px of the corner (between -6px and 2px), not by `left`. Fails today: a red count, left of
/// the button.
#[test]
fn the_waiting_badge_is_a_small_accent_dot() {
    let css = look_css();
    let get = |p: &[&str]| cascade(&css, "voice-badge", REST, p);
    let mut wrong = Vec::new();
    let fill = get(&["background", "background-color"]);
    if fill.as_deref() != Some("var(--accent)") {
        wrong.push(format!("background {fill:?}, not var(--accent)"));
    }
    let px = |p: &[&str]| get(p).and_then(|v| px_of(&v));
    let (w, h) = (
        px(&["width"]).or(px(&["min-width"])),
        px(&["height"]).or(px(&["min-height"])),
    );
    if !(w.is_some() && w == h && w.is_some_and(|w| w <= 10.0)) {
        wrong.push(format!("{w:?} x {h:?}, not a square of at most 10px"));
    }
    let radius = get(&["border-radius"]);
    if !matches!(radius.as_deref(), Some("50%" | "var(--r-pill)")) {
        wrong.push(format!("border-radius {radius:?}, not round"));
    }
    if get(&["position"]).as_deref() != Some("absolute") {
        wrong.push("not position:absolute".into());
    }
    for side in ["top", "right"] {
        let at = px(&[side]);
        if !at.is_some_and(|v| (-6.0..=2.0).contains(&v)) {
            wrong.push(format!("{side} {at:?}, not at the corner (-6px to 2px)"));
        }
    }
    if get(&["left"]).is_some_and(|l| l != "auto") {
        wrong.push("pinned by left".into());
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}: the badge:\n{}",
        wrong.join("\n")
    );
}

/// R40 (round 4): the chat's × and maximize stay visible on any background: they are styled as
/// the site's `.button` (its border), with R45's frosted fill (checked by
/// `each_message_is_frosted_like_the_bar`), and turn accent (colour and border) on hover and
/// focus. Fails today: no border, and only the colour changes on hover.
#[test]
fn the_chats_tools_look_like_buttons() {
    let css = look_css();
    let mut wrong = Vec::new();
    for class in ["voice-close", "voice-maximize"] {
        let get = |place: Place, p: &[&str]| {
            cascade(&css, class, place, p).or_else(|| cascade(&css, "voice-tool", place, p))
        };
        let border = get(REST, &["border"]);
        if border.as_deref() != Some(button_look("border").as_str()) {
            wrong.push(format!(
                ".{class}: border {border:?}, not .button's {}",
                button_look("border")
            ));
        }
        for p in ["color", "border-color"] {
            let v = get(HOVER, &[p]);
            if !v.as_deref().is_some_and(|v| v.contains("var(--accent)")) {
                wrong.push(format!(
                    ".{class}: hovered or focused, {p} is {v:?}, not the accent"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R35 (round 4): the expanded history scrolls up in a real browser: no scroller of the sheet
/// (a class with `overflow`/`overflow-y` `auto` or `scroll`) pushes its content to its end with
/// `align-content:end`/`flex-end` or, in a column, `justify-content:end`/`flex-end`, without
/// `safe`: the overflow then goes where it cannot be scrolled (`scrollHeight == clientHeight`,
/// run 10's defect). `safe end` or a `margin-top:auto` spacer are fine. Fails today:
/// `.voice-list{align-content:end;overflow:auto}`.
#[test]
fn no_scroller_ends_its_content_where_it_cannot_scroll() {
    let css = uncommented(&source(SHEET));
    let class_of = |s: &str| {
        simple_selectors(last_compound(s))
            .into_iter()
            .find(|x| x.starts_with('.'))
    };
    let mut scrollers = Vec::new();
    for (list, d) in rules(&css) {
        let scrolls = ["overflow", "overflow-y", "overflow-block"]
            .iter()
            .any(|p| value(&d, p).is_some_and(|v| v.contains("auto") || v.contains("scroll")));
        if scrolls {
            scrollers.extend(selectors(&list).iter().filter_map(|s| class_of(s)));
        }
    }
    let mut wrong = Vec::new();
    for (list, d) in rules(&css) {
        for s in selectors(&list) {
            if !class_of(&s).is_some_and(|c| scrollers.contains(&c)) {
                continue;
            }
            let ends =
                |v: &str| !v.contains("safe") && (v.ends_with("end") || v.ends_with("flex-end"));
            if value(&d, "align-content").is_some_and(ends) {
                wrong.push(format!(
                    "`{s}`: align-content:{}",
                    value(&d, "align-content").unwrap_or("")
                ));
            }
            if value(&d, "justify-content").is_some_and(ends)
                && value(&d, "flex-direction").is_some_and(|f| f.starts_with("column"))
            {
                wrong.push(format!(
                    "`{s}`: justify-content:{} in a column",
                    value(&d, "justify-content").unwrap_or("")
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}: a scroller ends its content where it cannot scroll: {wrong:?}"
    );
}

/// R36 (round 4): on `/voice` the composer is the page's last block, with no white space under
/// it: the page's `<main>` loses its bottom padding there (a rule whose last compound is `main`,
/// in a context naming the chat page, e.g. `main:has(.voice-page)`, sets `padding-bottom` or the
/// shorthand's bottom to 0), and neither `.voice-page` nor `.voice-page-send` has a bottom
/// margin. Fails today: `main`'s 96px stay under the composer.
#[test]
fn the_voice_page_ends_at_its_composer() {
    let mut zeroed = false;
    for sheet in [SHEET, "ui/frame.css", "ui/layout.css"] {
        for (list, d) in rules(&uncommented(&source(sheet))) {
            for s in selectors(&list) {
                let main = simple_selectors(last_compound(&s))
                    .first()
                    .is_some_and(|x| x == "main");
                if main
                    && (s.contains("voice") || s.contains("chat"))
                    && box_side(&d, "padding", 2).is_some_and(|v| px_of(&v) == Some(0.0))
                {
                    zeroed = true;
                }
            }
        }
    }
    assert!(
        zeroed,
        "no rule takes main's bottom padding away on /voice (e.g. `main:has(.voice-page){{padding-bottom:0}}`)"
    );
    let css = uncommented(&source(SHEET));
    for selector in [".voice-page", ".voice-page-send"] {
        for (list, d) in rules(&css) {
            if selectors(&list).iter().any(|s| s == selector)
                && let Some(m) = box_side(&d, "margin", 2)
            {
                assert!(
                    matches!(px_of(&m), Some(0.0)) || m == "auto",
                    "{SHEET}: `{selector}` has a bottom margin {m} under the composer"
                );
            }
        }
    }
}

/// R47 (round 4; extends R37): the AI button has no ring, shadow or halo in any state or place
/// (resting, `[data-activity]`, paused, `[aria-expanded]`, `[data-open]`, Q's cursor, /voice):
/// outside forced-colors no rule whose last compound is the button (`.voice-button`, its
/// `::before`/`::after` too) sets a `box-shadow` other than `none`, or an `outline` unless the
/// selector is `:focus-visible`; its pseudo-elements paint no `border`, `border-color`,
/// `background` or `outline`; and no animation on the button runs a `@keyframes` that changes
/// `box-shadow`. Fails today: the button lifts (`--shadow-lift`), `[aria-expanded]` and the
/// activities draw rings, `::after` is a ring, listening breathes a shadow.
#[test]
fn the_button_has_no_ring_shadow_or_halo_anywhere() {
    let css = without_media(&uncommented(&source(SHEET)), "forced-colors");
    let shadowed: Vec<String> = keyframes(&css)
        .into_iter()
        .filter(|k| {
            let at = css.find(&format!("@keyframes {k}")).unwrap_or(0);
            let body = &css[at..];
            let end = body.find("}}").map_or(body.len(), |e| e + 2);
            body[..end].contains("box-shadow")
        })
        .collect();
    let mut wrong = Vec::new();
    for (list, d) in rules(&css) {
        for s in selectors(&list) {
            let last = last_compound(&s);
            if !simple_selectors(last).iter().any(|x| x == ".voice-button") {
                continue;
            }
            let pseudo = last.ends_with("::after") || last.ends_with("::before");
            if let Some(v) = value(&d, "box-shadow")
                && v != "none"
            {
                wrong.push(format!("`{s}`: box-shadow:{v}"));
            }
            if let Some(v) = value(&d, "outline")
                && !s.contains(":focus-visible")
                && !matches!(v, "none" | "0")
            {
                wrong.push(format!("`{s}`: outline:{v} outside :focus-visible"));
            }
            if pseudo {
                for p in [
                    "border",
                    "border-color",
                    "background",
                    "background-color",
                    "outline",
                ] {
                    if let Some(v) = value(&d, p)
                        && !matches!(v, "0" | "none" | "transparent")
                    {
                        wrong.push(format!("`{s}`: {p}:{v}"));
                    }
                }
            }
            for p in ["animation", "animation-name"] {
                if let Some(v) = value(&d, p)
                    && let Some(k) = shadowed
                        .iter()
                        .find(|k| v.split([' ', ',']).any(|w| w == k.as_str()))
                {
                    wrong.push(format!("`{s}`: animates the shadow ({k})"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}: a ring, shadow or halo round the AI button:\n{}",
        wrong.join("\n")
    );
}

/// R37 (round 4): no ring or halo round the button in any state, since the icon itself moves: no
/// rule for the button in an activity (`[data-activity=...]`) sets a `box-shadow`, `outline`,
/// `border`, `border-color` or an animation (outside forced-colors, which keeps its still
/// outline), and no `::after` of the button draws a ring (`border`, `border-color`,
/// `box-shadow`). Fails today: listening, talking and paused draw rings, listening breathes, and
/// `::after` is the ring.
#[test]
fn no_ring_round_the_button_in_any_state() {
    let css = without_media(&uncommented(&source(SHEET)), "forced-colors");
    let mut wrong = Vec::new();
    for (list, d) in rules(&css) {
        for s in selectors(&list) {
            let last = last_compound(&s);
            let on_button = simple_selectors(last).iter().any(|x| x == ".voice-button");
            if !on_button {
                continue;
            }
            let pseudo = last.ends_with("::after") || last.ends_with("::before");
            let checked: &[&str] = if s.contains("data-activity") {
                &[
                    "box-shadow",
                    "outline",
                    "border",
                    "border-color",
                    "animation",
                    "animation-name",
                ]
            } else if last.ends_with("::after") {
                &["border", "border-color", "box-shadow"]
            } else {
                &[]
            };
            for p in checked {
                if let Some(v) = value(&d, p)
                    && !(pseudo && matches!(v, "0" | "none"))
                {
                    wrong.push(format!("`{s}`: {p}:{v}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}: a ring round the button: {wrong:?}"
    );
}

/// The `font-size` a rule naming the icon `role` (`[data-voice-icon="role"]` in its last
/// compound, alone or in an `:is()`) gives it, in em of the button's icon box (1 when none).
fn icon_box(css: &str, role: &str) -> f64 {
    let marker = format!("[data-voice-icon=\"{role}\"]");
    let mut size = 1.0;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            if last_compound(&s).contains(&marker)
                && let Some(v) = value(&d, "font-size")
            {
                size = if let Some(p) = v.strip_suffix('%') {
                    p.parse::<f64>().expect("a %") / 100.0
                } else {
                    v.strip_suffix("em")
                        .and_then(|e| e.parse().ok())
                        .unwrap_or_else(|| {
                            panic!("{SHEET}: the {role} icon's font-size {v} is not in em or %")
                        })
                };
            }
        }
    }
    size
}

/// R37 (round 4, sketch `icons` "Icon box per state"): the listening and talking icons are as big
/// as the idle chat icon: their box (`font-size` on `[data-voice-icon="talking"|"listening"]`) is
/// at least the idle one's and at most a quarter bigger, and their moving lines are drawn as thick
/// on screen as the idle icon's line (`.voice-button .i`'s `stroke-width` units of a 24-unit box):
/// with `vector-effect:non-scaling-stroke` on `.wave` the stroke must be in `em`
/// (`calc(1em / 12)`), else the icon's own units count. Fails today: the moving lines are
/// non-scaling with a unitless 2.25, so they are 2.25 screen px beside a 3px chat icon.
#[test]
fn the_moving_icons_are_as_big_as_the_idle_one() {
    let css = look_css();
    let idle = icon_box(&css, "idle");
    let idle_stroke: f64 = px_on(&css, &[".voice-button .i"], "stroke-width", WIDE, &|_| None)
        .expect(".voice-button .i has a stroke-width");
    let idle_line = idle_stroke / 24.0 * idle;
    let mut wave = String::new();
    for (list, d) in rules(&css) {
        if selectors(&list).iter().any(|s| {
            simple_selectors(last_compound(s))
                .iter()
                .any(|x| x == ".wave")
        }) {
            wave.push_str(&d);
            wave.push(';');
        }
    }
    let non_scaling = wave
        .split(';')
        .filter_map(|x| x.split_once(':'))
        .any(|(n, v)| n.trim() == "vector-effect" && v.trim() == "non-scaling-stroke");
    let mut stroke = None;
    for decl in wave.split(';') {
        if let Some((n, v)) = decl.split_once(':')
            && n.trim() == "stroke-width"
        {
            stroke = Some(v.trim().to_string());
        }
    }
    for role in ["talking", "listening"] {
        let size = icon_box(&css, role);
        assert!(
            size >= idle - 1e-9 && size <= idle * 1.25 + 1e-9,
            "{SHEET}: the {role} icon's box is {size}em, the idle one's {idle}em"
        );
        let line = if non_scaling {
            let s = stroke.as_deref().unwrap_or_else(|| {
                panic!("{SHEET}: `.wave` is non-scaling but sets no stroke-width in em")
            });
            assert!(
                s.contains("em"),
                "{SHEET}: `.wave`'s stroke-width {s} is screen pixels (non-scaling), not em of the icon"
            );
            length(
                s,
                Units {
                    width: 0.0,
                    em: 1.0,
                },
                &|_| None,
            )
            .expect("a stroke in em")
                * size
        } else {
            let s = stroke
                .as_deref()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(idle_stroke);
            s / 24.0 * size
        };
        assert!(
            (line - idle_line).abs() < 0.004,
            "{SHEET}: the {role} lines are {line:.4}em thick, the idle icon's {idle_line:.4}em"
        );
    }
}

/// R34 (round 4): the AI button sits on the composer's row: its centre is level with the
/// composer's (one line), in the open chat and on `/voice`. Measured from the window's bottom:
/// the button's `bottom` plus half its size; the composer's container `bottom`, the core's (or the
/// page form's) bottom padding, the composer's bottom margin and padding, plus half its row (the
/// textarea's `min-height`, or the row's own when taller). Fails today: 4px off in the chat, 2px
/// on /voice.
#[test]
fn the_button_sits_on_the_composers_row() {
    let css = look_css();
    // the open chat
    let vars = vars_of(&css, &voice_scopes(OPEN), false);
    let button = |place: Place, vars: &dyn Fn(&str) -> Option<String>| {
        let bottom = cascade(&css, "voice", place, &["bottom"]).expect("#voice's bottom");
        length(&bottom, WIDE, vars).unwrap_or_else(|| panic!("#voice bottom {bottom}"))
            + length("var(--voice-size)", WIDE, vars).expect("--voice-size") / 2.0
    };
    let chat_bottom = cascade(&css, "voice-chat", OPEN, &["bottom"])
        .and_then(|b| length(&b, WIDE, &vars))
        .expect("the chat's bottom");
    let row = |form: &[&str], field: &[&str], vars: &dyn Fn(&str) -> Option<String>| {
        let field = px_on(&css, field, "min-height", WIDE, vars)
            .unwrap_or_else(|| panic!("{field:?}: no min-height"));
        let own = px_on(&css, form, "min-height", WIDE, vars)
            .or(px_on(&css, form, "height", WIDE, vars))
            .unwrap_or(0.0);
        side_px(&css, form, "margin", 2, WIDE, vars)
            + side_px(&css, form, "padding", 2, WIDE, vars)
            + field.max(own) / 2.0
    };
    let composer = chat_bottom
        + side_px(&css, &[".voice-core"], "padding", 2, WIDE, &vars)
        + row(
            &[".voice-compose"],
            &[
                ".voice-compose textarea",
                ".voice-compose .control",
                "#voice-text",
            ],
            &vars,
        );
    let at = button(OPEN, &vars);
    assert!(
        (at - composer).abs() < 0.5,
        "{SHEET}: in the open chat the button's centre is {at}px above the window's bottom, the composer's {composer}px"
    );
    // the /voice page
    let vars = vars_of(&css, &voice_scopes(PAGE), false);
    let page_bottom = px_on(&css, &[".voice-page-send"], "bottom", WIDE, &vars).unwrap_or(0.0);
    let composer = page_bottom
        + row(
            &[".voice-page-send"],
            &[".voice-page-send textarea", ".voice-page-send .control"],
            &vars,
        );
    let at = button(PAGE, &vars);
    assert!(
        (at - composer).abs() < 0.5,
        "{SHEET}: on /voice the button's centre is {at}px above the window's bottom, the composer's {composer}px"
    );
}

/// R34 (round 4): at phone width (390px) the composer ends left of the button, in the open chat
/// and on `/voice`: measured from the window's right edge, the composer's right edge (the chat's
/// side gap, the core's right padding and the composer's right margin; on /voice `main`'s side
/// padding and the page's and form's right padding and margin) is no nearer than the button's left
/// edge (its `right` plus its size). Fails today: the button covers 4px of the chat's composer and
/// most of /voice's (run 10's phone defect).
#[test]
fn at_phone_width_the_composer_ends_before_the_button() {
    let css = without_media(
        &without_media(&uncommented(&source(SHEET)), "pointer:coarse"),
        "forced-colors",
    );
    let css = without_media(&css, "prefers-color-scheme:dark");
    let vars = vars_of(&css, &voice_scopes(OPEN), true);
    let left_edge = |place: Place, vars: &dyn Fn(&str) -> Option<String>| {
        let right = cascade(&css, "voice", place, &["right"]).expect("#voice's right");
        length(&right, PHONE, vars).unwrap_or_else(|| panic!("#voice right {right}"))
            + length("var(--voice-size)", PHONE, vars).expect("--voice-size")
    };
    let chat_w = cascade(&css, "voice-chat", OPEN, &["width"])
        .and_then(|w| length(&w, PHONE, &vars))
        .expect("the chat's width");
    let composer = (PHONE.width - chat_w) / 2.0
        + side_px(&css, &[".voice-core"], "padding", 1, PHONE, &vars)
        + side_px(&css, &[".voice-compose"], "margin", 1, PHONE, &vars);
    let button = left_edge(OPEN, &vars);
    assert!(
        composer >= button - 0.5,
        "{SHEET}: at 390px the chat's composer ends {composer}px from the right, under the button (from {button}px)"
    );
    let vars = vars_of(&css, &voice_scopes(PAGE), true);
    let composer = length("var(--main-pad)", PHONE, &vars).expect("--main-pad")
        + [".voice-page", ".voice-page-send"]
            .iter()
            .map(|s| {
                side_px(&css, &[s], "padding", 1, PHONE, &vars)
                    + side_px(&css, &[s], "margin", 1, PHONE, &vars)
            })
            .sum::<f64>();
    let button = left_edge(PAGE, &vars);
    assert!(
        composer >= button - 0.5,
        "{SHEET}: at 390px /voice's composer ends {composer}px from the right, under the button (from {button}px)"
    );
}

/// The round 4 readers read right (passes today).
#[test]
fn the_round_4_readers_read_right() {
    let none = |_: &str| None;
    assert_eq!(
        length("calc((100% - 8px) / 2 + 12px)", PHONE, &none),
        Some(203.0)
    );
    assert_eq!(length("clamp(20px,5vw,72px)", PHONE, &none), Some(20.0));
    assert_eq!(
        length("min(46rem,calc(100% - 24px))", PHONE, &none),
        Some(366.0)
    );
    assert_eq!(
        length("var(--a, 3px) * 2", WIDE, &|n| (n == "--a")
            .then(|| "5px".into())),
        Some(10.0)
    );
    assert_eq!(
        length(
            "calc(1em / 12)",
            Units {
                width: 0.0,
                em: 1.0
            },
            &none
        ),
        Some(1.0 / 12.0)
    );
    assert_eq!(length("2rem foo", WIDE, &none), None);
    assert_eq!(
        box_side("padding:0 4px 14px", "padding", 2).as_deref(),
        Some("14px")
    );
    assert_eq!(
        box_side("padding:0 4px 14px", "padding", 3).as_deref(),
        Some("4px")
    );
    assert_eq!(
        box_side("padding:1px;padding-bottom:3px", "padding", 2).as_deref(),
        Some("3px")
    );
    assert_eq!(
        last_compound(".voice:is([a], [b]) .voice-button:hover"),
        ".voice-button:hover"
    );
    let sheet = ".voice-button{background:a}.voice[data-open] .voice-button{background:b}\
                 .voice:not([data-open]) .voice-button:hover{color:c}";
    assert_eq!(
        cascade(sheet, "voice-button", REST, &["background"]).as_deref(),
        Some("a")
    );
    assert_eq!(
        cascade(sheet, "voice-button", OPEN, &["background"]).as_deref(),
        Some("b")
    );
    assert_eq!(
        cascade(sheet, "voice-button", HOVER, &["color"]).as_deref(),
        Some("c")
    );
    assert_eq!(
        cascade(
            sheet,
            "voice-button",
            Place {
                hover: true,
                ..OPEN
            },
            &["color"]
        ),
        None
    );
}

// ---- task 351, round 5: no slide on restore, the button on the input, shared edges, opaque frost

/// The sheet as a window `units` wide sees it, with a coarse pointer (a touch phone) or a fine
/// one: comments removed; no forced-colors, dark or reduced-motion blocks; the narrow-screen
/// blocks kept only under 700px.
fn sheet_at(units: Units, coarse: bool) -> String {
    let mut css = uncommented(&source(SHEET));
    for q in [
        "forced-colors",
        "prefers-color-scheme:dark",
        "prefers-reduced-motion:reduce",
    ] {
        css = without_media(&css, q);
    }
    if units.width > 700.0 {
        css = without_media(&css, "max-width");
    }
    if !coarse {
        css = without_media(&css, "pointer:coarse");
    }
    css
}

/// The windows round 5 measures: desktop and phone, each with a fine and a coarse pointer.
const WINDOWS: [(&str, Units, bool); 4] = [
    ("1280px, fine pointer", WIDE, false),
    ("1280px, coarse pointer", WIDE, true),
    ("390px, fine pointer", PHONE, false),
    ("390px, coarse pointer (a touch phone)", PHONE, true),
];

/// The raw value the last rule of `css` for exactly one of `selectors_` gives the side `side` of
/// `property` (`None` when none does).
fn side_raw(css: &str, selectors_: &[&str], property: &str, side: usize) -> Option<String> {
    let mut raw = None;
    for (list, d) in rules(css) {
        if selectors(&list)
            .iter()
            .any(|s| selectors_.contains(&s.as_str()))
            && let Some(v) = box_side(&d, property, side)
        {
            raw = Some(v);
        }
    }
    raw
}

/// The last value of `property` on exactly one of `selectors_` in `css`.
fn raw_on(css: &str, selectors_: &[&str], property: &str) -> Option<String> {
    let mut raw = None;
    for (list, d) in rules(css) {
        if selectors(&list)
            .iter()
            .any(|s| selectors_.contains(&s.as_str()))
            && let Some(v) = value(&d, property)
        {
            raw = Some(v.to_string());
        }
    }
    raw
}

/// The height of a one-line input (a `rows=1` textarea sized to its content, `box-sizing:
/// border-box`): the larger of its `min-height` and its padding, line and border. The field's own
/// rules (`fields`, in `css`) win over `.control`'s (`ui/control.css`), which win over the body's
/// `15px/1.55` (base.css).
fn one_line(
    css: &str,
    fields: &[&str],
    units: Units,
    vars: &dyn Fn(&str) -> Option<String>,
) -> f64 {
    let control = uncommented(&source("ui/control.css"));
    let px = |v: &str| {
        length(v, units, vars).unwrap_or_else(|| panic!("{fields:?}: `{v}` is not a length"))
    };
    let pad = |side: usize| {
        side_raw(css, fields, "padding", side)
            .or_else(|| side_raw(&control, &[".control"], "padding", side))
            .map_or(0.0, |v| px(&v))
    };
    let border = raw_on(css, fields, "border-width")
        .or_else(|| raw_on(css, fields, "border"))
        .or_else(|| raw_on(&control, &[".control"], "border-width"))
        .or_else(|| raw_on(&control, &[".control"], "border"))
        .and_then(|b| {
            b.split_whitespace()
                .find_map(|t| (t == "0").then_some(0.0).or_else(|| length(t, units, vars)))
        })
        .unwrap_or(0.0);
    // the font: the field's own size and line height, or its `font` shorthand, or the body's
    let mut size = 15.0;
    let mut line = "1.55".to_string();
    if let Some(font) = raw_on(css, fields, "font")
        && let Some(tok) = font.split_whitespace().find(|t| t.contains('/'))
        && let Some((s, l)) = tok.split_once('/')
    {
        size = px(s);
        line = l.to_string();
    }
    if let Some(s) = raw_on(css, fields, "font-size") {
        size = length(&s, Units { em: 15.0, ..units }, vars)
            .unwrap_or_else(|| panic!("{fields:?}: font-size `{s}`"));
    }
    if let Some(l) = raw_on(css, fields, "line-height") {
        line = l;
    }
    let line = match line.parse::<f64>() {
        Ok(k) => k * size,
        Err(_) if line == "normal" => 1.2 * size,
        Err(_) => length(&line, Units { em: size, ..units }, vars)
            .unwrap_or_else(|| panic!("{fields:?}: line-height `{line}`")),
    };
    let content = pad(0) + pad(2) + line + 2.0 * border;
    let min = px_on(css, fields, "min-height", units, vars).unwrap_or(0.0);
    content.max(min)
}

/// Round 6 (R56): the frosted band round the composer row, in the bottom chat and on `/voice`.
const DOCK: [&str; 3] = [
    ".voice-dock",
    ".voice-core .voice-dock",
    ".voice-chat .voice-dock",
];
const PAGE_DOCK: [&str; 3] = [".voice-dock", ".voice-page .voice-dock", ".voice-page-dock"];

const CHAT_FIELD: [&str; 3] = [
    ".voice-compose textarea",
    ".voice-compose .control",
    "#voice-text",
];
const PAGE_FIELD: [&str; 2] = [".voice-page-send textarea", ".voice-page-send .control"];

/// R49 (round 5): the AI button is centred vertically on the input bar, within 1px, in the bottom
/// chat and on `/voice`, at 1280px and 390px with a fine and a coarse pointer. The bar grows
/// upward from its bottom row, so its centre is taken on its one-line height: the larger of its
/// `min-height` and what one line really takes (padding, the line's height, the border), above the
/// chat's bottom, the core's bottom padding and the form's bottom margin and padding (on /voice,
/// the sticky form's `bottom` and bottom padding). The button's centre is `#voice`'s `bottom` plus
/// half its size. Unlike R34's test, the field's own line counts. Fails today: in the chat one
/// line takes 9 + 9 + 23.25 (15px/1.55) + 2 = 43.25px, over the 40px `min-height`, so the bar's
/// centre is 35.6px up and the button's 34px.
#[test]
fn the_button_is_centred_on_the_input_bar() {
    let mut wrong = Vec::new();
    for (what, units, coarse) in WINDOWS {
        let css = sheet_at(units, coarse);
        let narrow = units.width < 700.0;
        let button = |place: Place, vars: &dyn Fn(&str) -> Option<String>| {
            let bottom = cascade(&css, "voice", place, &["bottom"]).expect("#voice's bottom");
            length(&bottom, units, vars).unwrap_or_else(|| panic!("#voice bottom {bottom}"))
                + length("var(--voice-size)", units, vars).expect("--voice-size") / 2.0
        };
        let vars = vars_of(&css, &voice_scopes(OPEN), narrow);
        let chat_bottom = cascade(&css, "voice-chat", OPEN, &["bottom"])
            .and_then(|b| length(&b, units, &vars))
            .expect("the chat's bottom");
        // round 6 (R56): the band round the composer row, when there is one, counts too
        let bar = chat_bottom
            + side_px(&css, &[".voice-core"], "padding", 2, units, &vars)
            + insets(&css, &[&DOCK], 2, units, &vars)
            + side_px(&css, &[".voice-compose"], "margin", 2, units, &vars)
            + side_px(&css, &[".voice-compose"], "padding", 2, units, &vars)
            + one_line(&css, &CHAT_FIELD, units, &vars) / 2.0;
        let at = button(OPEN, &vars);
        if (at - bar).abs() > 1.0 {
            wrong.push(format!(
                "{what}, the bottom chat: the button's centre is {at}px above the window's bottom, the input bar's {bar}px"
            ));
        }
        let vars = vars_of(&css, &voice_scopes(PAGE), narrow);
        let bar = px_on(&css, &[".voice-page-send"], "bottom", units, &vars).unwrap_or(0.0)
            + insets(&css, &[&PAGE_DOCK], 2, units, &vars)
            + side_px(&css, &[".voice-page-send"], "margin", 2, units, &vars)
            + side_px(&css, &[".voice-page-send"], "padding", 2, units, &vars)
            + one_line(&css, &PAGE_FIELD, units, &vars) / 2.0;
        let at = button(PAGE, &vars);
        if (at - bar).abs() > 1.0 {
            wrong.push(format!(
                "{what}, /voice: the button's centre is {at}px above the window's bottom, the input bar's {bar}px"
            ));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// The value the cascade of `css` gives `property` on a bubble of `side` (`iter` or `user`), in
/// the bottom chat (`page` false: no `.voice-page`/`.voice-log` context) or on `/voice` (`page`
/// true: no `.voice-chat`/`.voice-core` context): the highest specificity wins, then the later.
fn bubble_cascade(css: &str, side: &str, page: bool, property: &str) -> Option<String> {
    let other = if side == "user" { ".iter" } else { ".user" };
    let elsewhere: &[&str] = if page {
        &[".voice-chat", ".voice-core", ".voice-compose"]
    } else {
        &[".voice-page", ".voice-log", ".voice-page-send"]
    };
    let place = if page { PAGE } else { OPEN };
    let mut best: Option<((u32, u32, u32), String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            let last = simple_selectors(last_compound(&s));
            if !last.iter().any(|x| x == ".voice-bubble")
                || last.iter().any(|x| x == other || x.starts_with(':'))
            {
                continue;
            }
            if simple_selectors(&s)
                .iter()
                .any(|x| elsewhere.contains(&x.as_str()))
            {
                continue;
            }
            let Some(spec) = place_picks(&s, place) else {
                continue;
            };
            if let Some(v) = value(&d, property)
                && best.as_ref().is_none_or(|(b, _)| spec >= *b)
            {
                best = Some((spec, v.to_string()));
            }
        }
    }
    best.map(|(_, v)| v)
}

const CHAT_LIST: [&str; 3] = [
    ".voice-list",
    ".voice-chat .voice-list",
    ".voice-core .voice-list",
];
const PAGE_LIST: [&str; 5] = [
    ".voice-list",
    ".voice-log",
    ".voice-list.voice-log",
    ".voice-page .voice-list",
    ".voice-page .voice-log",
];

/// The margin and padding `css` gives the side `side` of the first found of each box in `chain`.
fn insets(
    css: &str,
    chain: &[&[&str]],
    side: usize,
    units: Units,
    vars: &dyn Fn(&str) -> Option<String>,
) -> f64 {
    chain
        .iter()
        .map(|sels| {
            side_px(css, sels, "margin", side, units, vars)
                + side_px(css, sels, "padding", side, units, vars)
        })
        .sum()
}

/// R50 (round 5): the bottom chat is one column with shared edges, at 1280px and 390px, fine and
/// coarse pointer. Measured from the window's edges, with the chat centred (`--chat-w`):
/// - the right edge of the user's bubbles (the list's content edge: the core's and the list's
///   right margin and padding) equals the round button's right edge (`#voice`'s `right`), within
///   1px;
/// - the left edge of the input bar (the core's left padding, the form's left margin and padding)
///   equals the left edge of the agent's bubbles (the core's and the list's left insets);
/// - the input bar still ends before the button, at least 4px from it.
///
/// Fails today: the user's bubbles end 10px left of the button's edge, and the input starts 2px
/// left of the agent's bubbles.
#[test]
fn the_bottom_chat_shares_its_edges_with_the_button() {
    let mut wrong = Vec::new();
    for (what, units, coarse) in WINDOWS {
        let css = sheet_at(units, coarse);
        let vars = vars_of(&css, &voice_scopes(OPEN), units.width < 700.0);
        let chat_w = cascade(&css, "voice-chat", OPEN, &["width"])
            .and_then(|w| length(&w, units, &vars))
            .expect("the chat's width");
        let gutter = (units.width - chat_w) / 2.0;
        let core: &[&str] = &[".voice-core"];
        let user_right = gutter + insets(&css, &[core, &CHAT_LIST], 1, units, &vars);
        let iter_left = gutter + insets(&css, &[core, &CHAT_LIST], 3, units, &vars);
        let input_left = gutter
            + side_px(&css, core, "padding", 3, units, &vars)
            + insets(&css, &[&DOCK, &[".voice-compose"]], 3, units, &vars);
        let input_right = gutter
            + side_px(&css, core, "padding", 1, units, &vars)
            + insets(&css, &[&DOCK, &[".voice-compose"]], 1, units, &vars);
        let right = cascade(&css, "voice", OPEN, &["right"]).expect("#voice's right");
        let button_right =
            length(&right, units, &vars).unwrap_or_else(|| panic!("#voice right {right}"));
        let button_left =
            button_right + length("var(--voice-size)", units, &vars).expect("--voice-size");
        if (user_right - button_right).abs() > 1.0 {
            wrong.push(format!(
                "{what}: the user's bubbles end {user_right}px from the window's right, the button {button_right}px"
            ));
        }
        if (input_left - iter_left).abs() > 1.0 {
            wrong.push(format!(
                "{what}: the input bar starts {input_left}px from the window's left, the agent's bubbles {iter_left}px"
            ));
        }
        if input_right < button_left + 4.0 {
            wrong.push(format!(
                "{what}: the input bar ends {input_right}px from the window's right, under or against the button (from {button_left}px)"
            ));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R50 (round 5): `/voice` is the same column: the right edge of the user's bubbles equals the
/// button's right edge, and the left edge of the input bar equals the agent's bubbles', within
/// 1px, at 1280px and 390px, fine and coarse pointer; the input still ends 4px or more before
/// the button. The page's column is `main` (`--main-w` wide at most, centred, `--main-pad` each
/// side; `ui/frame.css`), then `.voice-page`, then the log (`.voice-list voice-log`) or the form
/// (`.voice-page-send`). Fails today: the button sits 16px from the window's right, far right of
/// the column (its bubbles end 132px from it at 1280px, 38px at 390px), and the input starts 18px
/// left of the agent's bubbles.
#[test]
fn the_voice_page_shares_its_edges_with_the_button() {
    let mut wrong = Vec::new();
    for (what, units, coarse) in WINDOWS {
        let css = sheet_at(units, coarse);
        let vars = vars_of(&css, &voice_scopes(PAGE), units.width < 700.0);
        let main_w = length("var(--main-w)", units, &vars)
            .expect("--main-w")
            .min(units.width);
        let main_pad = length("var(--main-pad)", units, &vars).expect("--main-pad");
        let column = (units.width - main_w) / 2.0 + main_pad;
        let page: &[&str] = &[".voice-page"];
        let form: &[&str] = &[".voice-page-send"];
        let user_right = column + insets(&css, &[page, &PAGE_LIST], 1, units, &vars);
        let iter_left = column + insets(&css, &[page, &PAGE_LIST], 3, units, &vars);
        let input_left = column + insets(&css, &[page, &PAGE_DOCK, form], 3, units, &vars);
        let input_right = column + insets(&css, &[page, &PAGE_DOCK, form], 1, units, &vars);
        let right = cascade(&css, "voice", PAGE, &["right"]).expect("#voice's right on /voice");
        let button_right =
            length(&right, units, &vars).unwrap_or_else(|| panic!("#voice right {right}"));
        let button_left =
            button_right + length("var(--voice-size)", units, &vars).expect("--voice-size");
        if (user_right - button_right).abs() > 1.0 {
            wrong.push(format!(
                "{what}: the user's bubbles end {user_right}px from the window's right, the button {button_right}px"
            ));
        }
        if (input_left - iter_left).abs() > 1.0 {
            wrong.push(format!(
                "{what}: the input bar starts {input_left}px from the window's left, the agent's bubbles {iter_left}px"
            ));
        }
        if input_right < button_left + 4.0 {
            wrong.push(format!(
                "{what}: the input bar ends {input_right}px from the window's right, under or against the button (from {button_left}px)"
            ));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R50 (round 5): the chat's tools (× and maximize) never overlap the user's latest bubble, which
/// they share a row with: the widest the bubble gets (its `max-width` in the bottom chat, of the
/// list's content width) leaves the tools' room on its left (`.voice-tools`' `left`, two
/// `.voice-tool`s and the gap between them) plus that gap again. Checked at 1280px and 390px,
/// fine and coarse pointer. Fails today on a touch phone (run 14's defect): there the tools are
/// `--touch` (44px) wide and reach 104px into the chat, while a long user bubble starts at 94px.
#[test]
fn the_tools_never_cover_the_users_bubble() {
    let mut wrong = Vec::new();
    for (what, units, coarse) in WINDOWS {
        let css = sheet_at(units, coarse);
        let vars = vars_of(&css, &voice_scopes(OPEN), units.width < 700.0);
        let chat_w = cascade(&css, "voice-chat", OPEN, &["width"])
            .and_then(|w| length(&w, units, &vars))
            .expect("the chat's width");
        let core: &[&str] = &[".voice-core"];
        let left = insets(&css, &[core, &CHAT_LIST], 3, units, &vars);
        let content = chat_w - left - insets(&css, &[core, &CHAT_LIST], 1, units, &vars);
        let max = bubble_cascade(&css, "user", false, "max-width")
            .expect("the user's bubble has a max-width in the chat");
        let max = length(
            &max,
            Units {
                width: content,
                ..units
            },
            &vars,
        )
        .unwrap_or_else(|| panic!("the user's bubble max-width `{max}`"));
        let bubble_left = left + content - max.min(content);
        let tools = &[".voice-tools"];
        let gap = px_on(&css, tools, "gap", units, &vars).unwrap_or(0.0);
        let tools_left = px_on(&css, tools, "left", units, &vars).unwrap_or(0.0);
        let tool =
            px_on(&css, &[".voice-tool"], "width", units, &vars).expect(".voice-tool has a width");
        let tools_right = tools_left + 2.0 * tool + gap;
        if bubble_left < tools_right + gap {
            wrong.push(format!(
                "{what}: the tools reach {tools_right}px into the chat (and want {gap}px more), a long user bubble starts at {bubble_left}px"
            ));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// The share of colour in a `color-mix(in <space>, <colour> [p%], transparent [q%])`: the
/// colour's percentage, or 100 minus transparent's, or 50. `None` when `v` has no such mix.
fn frost_share(v: &str) -> Option<f64> {
    let at = v.find("color-mix(")? + "color-mix(".len();
    let mut depth = 1;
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
    let args = arguments(&v[at..end]);
    let pct = |a: &str| {
        a.split_whitespace()
            .find_map(|p| p.strip_suffix('%').and_then(|n| n.parse::<f64>().ok()))
    };
    let (clear, colour): (Vec<&String>, Vec<&String>) = args
        .iter()
        .skip(1)
        .partition(|a| a.trim().starts_with("transparent"));
    let (clear, colour) = (clear.first()?, colour.first()?);
    Some(
        pct(colour)
            .or_else(|| pct(clear).map(|q| 100.0 - q))
            .unwrap_or(50.0),
    )
}

/// The radius of the `blur(...)` in a filter value, in px.
fn blur_px(v: &str) -> Option<f64> {
    let at = v.find("blur(")? + "blur(".len();
    let end = at + v[at..].find(')')?;
    length(v[at..end].trim(), WIDE, &|_| None)
}

/// R55 (round 6; revises R51, which asked a fill of at least 92% and a blur of 12px: the user
/// wants to see that something lies behind, so less fill and a stronger blur): each of the agent's
/// and the user's bubbles, the input bar and the two tools (R45's `FROSTED`) has a fill of 80% to
/// 90% of its colour (about 85%) and a `backdrop-filter` and `-webkit-backdrop-filter` blur of at
/// least 20px, so text behind shows as something but cannot be read. Every other frosted part of
/// the sheet (a `color-mix(.., transparent)` background: the small lines, the band of R56) is
/// translucent too (at most 90%), and every blur of the sheet is at least 20px. The user's bubbles
/// stay accent (R45's test). Fails today: 94% fills and 12px blurs.
///
/// Round 8 (R62) revised it: text behind a bubble could still be read through 86% and 20px, so
/// each frosted part has a fill of 85% to 90% (88% asked) and a blur of at least 32px, and every
/// blur of the sheet (the small lines, the band) is at least 32px too. Fails today: 86%/80% fills
/// and 20px blurs.
#[test]
fn the_frost_hides_the_text_behind() {
    let mut wrong = Vec::new();
    for (what, classes) in FROSTED {
        let side = match what {
            "the agent's bubble" => Some("iter"),
            "the user's bubble" => Some("user"),
            _ => None,
        };
        let fill = frosted_value(classes, side, &["background", "background-color"]);
        match fill.as_deref().and_then(frost_share) {
            Some(p) if (85.0..=90.0).contains(&p) => {}
            got => wrong.push(format!(
                "{what}: its fill {fill:?} is {got:?}% colour, not 85% to 90%"
            )),
        }
        for p in ["backdrop-filter", "-webkit-backdrop-filter"] {
            let filter = frosted_value(classes, side, &[p]);
            match filter.as_deref().and_then(blur_px) {
                Some(b) if b >= 32.0 => {}
                got => wrong.push(format!(
                    "{what}: {p} {filter:?} blurs {got:?}px, under 32px"
                )),
            }
        }
    }
    for (selector, d) in rules_where(|_| true) {
        for p in ["background", "background-color"] {
            if let Some(v) = value(&d, p)
                && v.contains("color-mix(")
                && v.contains("transparent")
            {
                match frost_share(v) {
                    Some(share) if share <= 90.0 => {}
                    got => wrong.push(format!("`{selector}` {p}:{v} is {got:?}% colour, over 90%")),
                }
            }
        }
        for p in ["backdrop-filter", "-webkit-backdrop-filter"] {
            if let Some(v) = value(&d, p)
                && v.contains("blur(")
            {
                match blur_px(v) {
                    Some(b) if b >= 32.0 => {}
                    got => wrong.push(format!("`{selector}` {p}:{v} blurs {got:?}px, under 32px")),
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R48 (round 5): `[data-jump]` on `#voice` stops the slide: inside
/// `prefers-reduced-motion:no-preference` a rule with `[data-jump]` sets `transition:none` on both
/// `.voice` and its `.voice-button`, after every other transition rule for them in that block (so
/// it wins over the slide). Passes today (Q's pie uses it); it guards what the restore relies on.
#[test]
fn a_jump_drops_the_buttons_transition() {
    let css = desktop();
    for target in ["voice", "voice-button"] {
        let mut last_slide = None;
        let mut last_jump = None;
        for (i, (list, d)) in media(&css, "prefers-reduced-motion:no-preference")
            .iter()
            .flat_map(|b| rules(b))
            .enumerate()
        {
            let Some(t) = value(&d, "transition") else {
                continue;
            };
            for s in selectors(&list) {
                let last = simple_selectors(last_compound(&s));
                if !last.iter().any(|x| *x == format!(".{target}")) {
                    continue;
                }
                if s.contains("[data-jump]") {
                    if t == "none" {
                        last_jump = Some(i);
                    }
                } else {
                    last_slide = Some(i);
                }
            }
        }
        let jump = last_jump.unwrap_or_else(|| {
            panic!("{SHEET}: no `[data-jump]` rule sets transition:none on .{target}")
        });
        assert!(
            last_slide.is_none_or(|s| s < jump),
            "{SHEET}: a transition rule for .{target} comes after the [data-jump] one"
        );
    }
}

/// The round 5 readers read right (passes today).
#[test]
fn the_round_5_readers_read_right() {
    assert_eq!(
        frost_share("color-mix(in srgb,var(--bg-2) 78%,transparent)"),
        Some(78.0)
    );
    assert_eq!(
        frost_share("color-mix(in srgb, var(--accent), transparent 6%)"),
        Some(94.0)
    );
    assert_eq!(
        frost_share("color-mix(in srgb, var(--accent), transparent)"),
        Some(50.0)
    );
    assert_eq!(frost_share("var(--bg)"), None);
    assert_eq!(blur_px("saturate(1.4) blur(12px)"), Some(12.0));
    assert_eq!(blur_px("blur(.75rem) saturate(2)"), Some(12.0));
    let none = |_: &str| None;
    let css = ".voice-compose textarea{min-height:40px;padding:9px 14px}";
    assert!((one_line(css, &CHAT_FIELD, WIDE, &none) - 43.25).abs() < 1e-9);
    let css = "#voice-text{min-height:48px;padding:9px 14px}";
    assert_eq!(one_line(css, &CHAT_FIELD, WIDE, &none), 48.0);
    let css = "#voice-text{padding:4px;border:0;font:16px/1.5 x}";
    assert_eq!(one_line(css, &CHAT_FIELD, WIDE, &none), 32.0);
    let sheet = ".voice-bubble{max-width:85%}.voice-chat .voice-bubble.user{max-width:50%}\
                 .voice-page .voice-bubble{max-width:10px}.voice-bubble.iter{max-width:1px}";
    assert_eq!(
        bubble_cascade(sheet, "user", false, "max-width").as_deref(),
        Some("50%")
    );
    assert_eq!(
        bubble_cascade(sheet, "user", true, "max-width").as_deref(),
        Some("10px")
    );
    assert_eq!(
        bubble_cascade(sheet, "iter", false, "max-width").as_deref(),
        Some("1px")
    );
}

// ---- task 351, round 6: the palette, the button fixed in place, the status above, the band ------

const PALETTE_REST: Place = Place {
    palette: true,
    ..REST
};
const PALETTE_OPEN: Place = Place {
    palette: true,
    ..OPEN
};
const EARLY: Place = Place {
    early: true,
    ..REST
};

/// The search palette's `z-index` (`ui/search.css` `.palette`).
fn palette_z() -> i32 {
    rules(&uncommented(&source("ui/search.css")))
        .into_iter()
        .filter(|(l, _)| selectors(l).iter().any(|s| s == ".palette"))
        .filter_map(|(_, d)| value(&d, "z-index").and_then(|z| z.parse().ok()))
        .next_back()
        .expect("ui/search.css: .palette has a z-index")
}

/// R52 (round 6): while the search palette is open (`search.js` puts `palette-open` on `<html>`)
/// the open chat is not shown: the cascade gives `#voice-chat` (or the whole `#voice`)
/// `display:none` or `visibility:hidden` under `.palette-open`, and only there. Fails today: the
/// chat stays over the palette's page.
#[test]
fn the_palette_hides_the_chat() {
    let css = look_css();
    let shown = |place: Place| {
        cascade(&css, "voice-chat", place, &["display"]).as_deref() != Some("none")
            && cascade(&css, "voice", place, &["display"]).as_deref() != Some("none")
            && cascade(&css, "voice-chat", place, &["visibility"]).as_deref() != Some("hidden")
    };
    assert!(
        !shown(PALETTE_OPEN),
        "{SHEET}: no `.palette-open .voice-chat{{display:none}}`: the chat shows with the palette open"
    );
    assert!(
        shown(OPEN),
        "{SHEET}: the open chat is hidden without the palette"
    );
}

/// R52 (round 6): the palette covers the AI button: at rest (it belongs to the bar, R44, R58) and
/// with the chat open, under `.palette-open` `#voice` is not drawn (`display:none`,
/// `visibility:hidden`) or stacks below the palette (`z-index` under `.palette`'s 40; none at all
/// is below it too). Fails today: with the chat open `#voice` is 45, over the palette.
#[test]
fn the_palette_covers_the_button() {
    let css = look_css();
    let pz = palette_z();
    for (what, place) in [
        ("at rest", PALETTE_REST),
        ("with the chat open", PALETTE_OPEN),
    ] {
        let hidden = cascade(&css, "voice", place, &["display"]).as_deref() == Some("none")
            || cascade(&css, "voice", place, &["visibility"]).as_deref() == Some("hidden");
        let z = cascade(&css, "voice", place, &["z-index"]);
        let below = z
            .as_deref()
            .is_none_or(|z| z.parse::<i32>().is_ok_and(|z| z < pz));
        assert!(
            hidden || below,
            "{SHEET}: {what} with the palette open #voice is z-index {z:?}, over the palette ({pz})"
        );
    }
}

/// R53 (round 6): while the chat is open the button stays in one place: `#voice`'s `bottom` and
/// `right` in the open chat are fixed lengths of the window (px, %, vw, the sheet's own custom
/// properties; never a property the script sets from the chat's content), at 1280px and 390px, fine
/// and coarse pointer; and no rule moves the button with the chat's state (a selector for `.voice`
/// or `.voice-button` naming `data-expanded` or `:has(` setting a place, a margin or a transform).
/// Passes today; a guard.
#[test]
fn the_open_place_is_fixed() {
    for (what, units, coarse) in WINDOWS {
        let css = sheet_at(units, coarse);
        let vars = vars_of(&css, &voice_scopes(OPEN), units.width < 700.0);
        for p in ["bottom", "right"] {
            let v = cascade(&css, "voice", OPEN, &[p])
                .unwrap_or_else(|| panic!("{what}: #voice has no {p} in the open chat"));
            assert!(
                length(&v, units, &vars).is_some(),
                "{what}: the open button's {p} `{v}` is not a fixed length"
            );
        }
    }
    let moving = rules_where(|s| {
        let last = simple_selectors(last_compound(s));
        last.iter().any(|x| x == ".voice" || x == ".voice-button")
            && (s.contains("data-expanded") || s.contains(":has("))
    });
    for (s, d) in moving {
        for p in POSITION.iter().chain(
            [
                "margin",
                "margin-top",
                "margin-bottom",
                "margin-right",
                "position",
            ]
            .iter(),
        ) {
            assert!(
                value(&d, p).is_none(),
                "{SHEET}: `{s}` moves the open button with the chat ({p}): {d}"
            );
        }
    }
}

/// R53 (round 6): the early restore's `voice-open` on `<html>` (voice_js_tests'
/// `the_early_restore_marks_the_page_before_voice_js`) places the button in the chat from the
/// first paint, before `voice.js` sets `data-open`: under `.voice-open` the cascade gives `#voice`
/// the open chat's `top`, `bottom`, `right`, `left`, size and `z-index`, and its button the open
/// chat's look; and inside `prefers-reduced-motion:no-preference` neither `#voice` nor its button
/// transitions under it (no slide on a navigation, R48). Fails today: nothing keys on `voice-open`.
#[test]
fn the_early_state_places_the_button_in_the_chat() {
    let css = look_css();
    let mut wrong = Vec::new();
    for p in ["top", "bottom", "right", "left", "--voice-size", "z-index"] {
        let early = cascade(&css, "voice", EARLY, &[p]);
        let open = cascade(&css, "voice", OPEN, &[p]);
        if early != open {
            wrong.push(format!(
                "#voice {p}: {early:?} early, {open:?} in the open chat"
            ));
        }
    }
    for p in ["background", "border-radius", "color", "font-size"] {
        let early = cascade(&css, "voice-button", EARLY, &[p]);
        let open = cascade(&css, "voice-button", OPEN, &[p]);
        if early != open {
            wrong.push(format!(
                "the button's {p}: {early:?} early, {open:?} in the open chat"
            ));
        }
    }
    let moving = media(&css, "prefers-reduced-motion:no-preference").join("\n");
    for class in ["voice", "voice-button"] {
        let t = cascade(&moving, class, EARLY, &["transition"]);
        if t.as_deref().is_some_and(|t| t != "none") {
            wrong.push(format!(
                ".{class} transitions ({t:?}) under the early state"
            ));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R53a (round 6): nothing in the bar moves on a page change with the chat open. Whatever the open
/// chat changes on `.bar`, `.search-btn` or the button's `.voice-slot` (a rule naming `data-open`:
/// an offset, a width), the early `voice-open` state changes the same way from the first paint;
/// and when that element transitions it inside `prefers-reduced-motion:no-preference`, rules naming
/// `voice-open` and `[data-jump]` set its `transition:none`. With nothing changed (R58: the bar
/// keeps its row) it holds at once. Fails today: the bar's `padding-right` changes under
/// `data-open` only, and slides on every navigation.
#[test]
fn nothing_in_the_bar_moves_on_a_restore() {
    let props: Vec<&str> = OFFSETS
        .iter()
        .copied()
        .chain([
            "width",
            "min-width",
            "flex-basis",
            "margin-left",
            "padding-left",
        ])
        .collect();
    let all: Vec<(String, String)> = BAR_SHEETS
        .iter()
        .flat_map(|sheet| {
            rules(&uncommented(&source(sheet)))
                .into_iter()
                .flat_map(|(l, d)| selectors(&l).into_iter().map(move |s| (s, d.clone())))
        })
        .collect();
    let moving: Vec<(String, String)> = BAR_SHEETS
        .iter()
        .flat_map(|sheet| {
            media(
                &uncommented(&source(sheet)),
                "prefers-reduced-motion:no-preference",
            )
        })
        .flat_map(|b| rules(&b))
        .flat_map(|(l, d)| selectors(&l).into_iter().map(move |s| (s, d.clone())))
        .collect();
    let mut wrong = Vec::new();
    for target in [".bar", ".search-btn", ".voice-slot"] {
        for (s, d) in &all {
            if !s.ends_with(target) || !s.contains("data-open") {
                continue;
            }
            for p in &props {
                let Some(v) = value(d, p) else { continue };
                let early = all.iter().any(|(e, ed)| {
                    e.ends_with(target) && e.contains("voice-open") && value(ed, p) == Some(v)
                });
                if !early {
                    wrong.push(format!(
                        "`{s}` {p}:{v} with the chat open, but not under the early `voice-open`"
                    ));
                }
                let slides = moving.iter().any(|(m, md)| {
                    m.ends_with(target)
                        && !m.contains("voice-open")
                        && !m.contains("data-jump")
                        && value(md, "transition")
                            .is_some_and(|t| transitioned(t).iter().any(|n| n == "all" || n == p))
                });
                if slides {
                    for state in ["voice-open", "data-jump"] {
                        let still = moving.iter().any(|(m, md)| {
                            m.ends_with(target)
                                && m.contains(state)
                                && value(md, "transition") == Some("none")
                        });
                        if !still {
                            wrong.push(format!(
                                "{target} slides its {p} and no rule naming {state} stops it"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{BAR_SHEETS:?}:\n{}", wrong.join("\n"));
}

/// R61 (round 8; replaces R54's `the_status_line_sits_above_the_input`, which placed the status
/// line above the input): there is no status line, so the sheet has no rule for one: no selector
/// names `.voice-status` or `[data-voice-status]`, which takes with it the room the core and the
/// list's last item kept for it (R56's 96px, back to the band's height). The /voice page's own
/// `.voice-page-status` is not the chat's line and is not asked here. Fails today: `.voice-status`
/// has its place, its frost, and the 96px rules.
#[test]
fn the_sheet_has_no_status_line() {
    let css = uncommented(&source(SHEET));
    let left: Vec<String> = rules(&css)
        .into_iter()
        .flat_map(|(list, _)| selectors(&list))
        .filter(|s| s.contains(".voice-status") || s.contains("data-voice-status"))
        .collect();
    assert!(
        left.is_empty(),
        "{SHEET} still styles a status line:\n{}",
        left.join("\n")
    );
}

/// The lengths in px (`px`, `rem`) of a value.
fn lengths_in(v: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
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
        } else {
            i += 1;
        }
    }
    out
}

/// R56, revised (round 6): the frosted band of the input and the button is the bottom of the
/// message area (`.voice-dock`, in the bottom chat and on /voice; voice_tests'
/// `the_composer_row_sits_in_a_band`):
/// - it lies over the list, not under it in the flow: `position` sticky or fixed (or absolute),
///   pinned by a `bottom` length;
/// - its fill is a translucent `--bg` (`color-mix(.. var(--bg) .., transparent)`), blurred by
///   `backdrop-filter` and `-webkit-backdrop-filter` of 20px or more, so messages passing behind are
///   washed out, never cut;
/// - no line: no `border`/`border-top` and no `box-shadow`; its top fades in through a
///   `mask-image` (or `-webkit-`) linear gradient whose lengths are all 24px or less;
/// - the list's last item gets bottom space (padding or margin on a `:last-child` of the list) at
///   least the band's height (its `height`/`min-height`, or its padding round one line of the
///   composer), so the newest message scrolls fully above it; and the list itself keeps no bottom
///   margin, so its scroll box reaches the band's bottom.
///
/// Fails today: there is no band.
#[test]
fn the_band_is_the_bottom_of_the_message_area() {
    let dock = |props: &[&str]| frosted_value(&["voice-dock"], None, props);
    assert!(
        dock(&["position"]).is_some() || dock(&["background"]).is_some(),
        "{SHEET}: no `.voice-dock` rule: the input and the button have no band"
    );
    let mut wrong = Vec::new();
    match dock(&["position"]).as_deref() {
        Some("sticky" | "fixed" | "absolute") => {}
        p => wrong.push(format!(
            "the band is position {p:?}, in the flow under the list"
        )),
    }
    if dock(&["bottom", "inset"]).is_none_or(|b| b.starts_with("auto")) {
        wrong.push("the band is not pinned by its bottom".into());
    }
    // task 358 (R18, round 3): the band may be fully transparent too, only blurred
    // (`the_band_shows_the_page_through_blurred`)
    let fill = dock(&["background", "background-color"]);
    if !fill.as_deref().is_none_or(|f| {
        matches!(f, "none" | "transparent")
            || (f.contains("color-mix(") && f.contains("var(--bg)") && f.contains("transparent"))
    }) {
        wrong.push(format!(
            "the band's fill is {fill:?}, not a translucent --bg"
        ));
    }
    for p in ["backdrop-filter", "-webkit-backdrop-filter"] {
        let f = dock(&[p]);
        if !f.as_deref().and_then(blur_px).is_some_and(|b| b >= 20.0) {
            wrong.push(format!(
                "the band's {p} is {f:?}, not a blur of 20px or more"
            ));
        }
    }
    for p in ["border", "border-top", "box-shadow"] {
        if let Some(v) = dock(&[p])
            && !matches!(v.as_str(), "none" | "0" | "0px")
        {
            wrong.push(format!("the band draws a line: {p}:{v}"));
        }
    }
    let mask = dock(&["mask-image", "-webkit-mask-image"]);
    match mask.as_deref() {
        Some(m) if m.contains("linear-gradient(") => {
            let ls = lengths_in(m);
            if ls.is_empty() || ls.iter().any(|l| *l > 24.0) {
                wrong.push(format!("the band's top fade `{m}` is not 24px or less"));
            }
        }
        m => wrong.push(format!("the band's top has no mask gradient: {m:?}")),
    }
    let css = look_css();
    let vars = vars_of(
        &css,
        &[
            ":root",
            ".voice",
            ".voice[data-open]",
            ".voice-chat",
            ".voice-core",
            ".voice-dock",
        ],
        false,
    );
    let px = |v: &str| length(v, WIDE, &vars);
    let band = dock(&["height", "min-height"])
        .and_then(|h| px(&h))
        .unwrap_or_else(|| {
            side_px(&css, &DOCK, "padding", 0, WIDE, &vars)
                + side_px(&css, &DOCK, "padding", 2, WIDE, &vars)
                + insets(&css, &[&[".voice-compose"]], 0, WIDE, &vars)
                + insets(&css, &[&[".voice-compose"]], 2, WIDE, &vars)
                + one_line(&css, &CHAT_FIELD, WIDE, &vars)
        });
    let space = rules_where(|s| {
        (s.contains(".voice-list") || s.contains(".voice-log"))
            && (s.contains(":last-child") || s.contains(":last-of-type"))
    })
    .iter()
    .flat_map(|(_, d)| {
        ["padding", "margin"]
            .iter()
            .filter_map(|p| box_side(d, p, 2))
            .collect::<Vec<_>>()
    })
    .filter_map(|v| px(&v))
    .fold(0.0, f64::max);
    if space + 1.0 < band {
        wrong.push(format!(
            "the list's last item has {space}px below it, the band is {band}px tall: the newest message stays behind it"
        ));
    }
    let list_bottom = side_px(&css, &CHAT_LIST, "margin", 2, WIDE, &vars);
    if list_bottom > 0.0 {
        wrong.push(format!(
            "the list ends {list_bottom}px above the chat's bottom: its scroll box does not reach under the band"
        ));
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R59 (round 6): in the bottom chat and on `/voice` the AI button is a circle as tall as the
/// input bar's one line (the composer's one-line height: `min-height` or padding, line and border;
/// 40px), not 48px: its width and height (times any scale) equal that height, within half a pixel.
/// R49, R50 and R54 keep holding (their own tests). The Q pie's 48px and the resting 32px are
/// kept (`the_button_keeps_its_full_size_off_the_bar`, `at_rest_the_button_is_as_tall_as_search`).
#[test]
fn the_button_is_as_tall_as_the_input_line() {
    let css = sheet_at(WIDE, false);
    let mut wrong = Vec::new();
    for (state, place, field) in [
        (".voice[data-open]", OPEN, &CHAT_FIELD[..]),
        (".voice[data-page=\"voice\"]", PAGE, &PAGE_FIELD[..]),
    ] {
        let vars = vars_of(&css, &voice_scopes(place), false);
        let line = one_line(&css, field, WIDE, &vars);
        let (w, h, scale) = button_size(state);
        for (what, side) in [("width", w), ("height", h)] {
            if (side * scale - line).abs() > 0.5 {
                wrong.push(format!(
                    "in `{state}` the button's {what} is {}px, the input's one line {line}px",
                    side * scale
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// The round 6 readers read right (passes today).
#[test]
fn the_round_6_readers_read_right() {
    assert_eq!(
        lengths_in("linear-gradient(transparent,#000 1.25rem,#000 calc(100% - 4px))"),
        vec![20.0, 4.0]
    );
    let sheet = ".voice{z-index:10}.palette-open .voice{z-index:5}.voice-open .voice{top:1px}\
                 .voice[data-jump]{top:2px}";
    assert_eq!(
        cascade(sheet, "voice", REST, &["z-index"]).as_deref(),
        Some("10")
    );
    assert_eq!(
        cascade(sheet, "voice", PALETTE_REST, &["z-index"]).as_deref(),
        Some("5")
    );
    assert_eq!(
        cascade(sheet, "voice", EARLY, &["top"]).as_deref(),
        Some("1px")
    );
    assert_eq!(cascade(sheet, "voice", REST, &["top"]), None);
    assert_eq!(
        cascade(sheet, "voice", Place { jump: true, ..REST }, &["top"]).as_deref(),
        Some("2px")
    );
}

// ---- task 351, round 8: no status line, a stronger frost, the band full above the input, play on
// hover in the bar ---------------------------------------------------------------------------------

/// How far from its top a mask turns fully opaque: in its first layer that is a top-to-bottom
/// `linear-gradient` (no direction, `to bottom` or `180deg`), the position in px of the first stop
/// that is not `transparent` (0 when the first stop already is). `None` when no such layer, or
/// when that stop has no px position (a % or an implied 100%).
fn opaque_from_top(mask: &str) -> Option<f64> {
    for layer in top_level_parts(mask) {
        let Some(parts) = linear_gradient(layer) else {
            continue;
        };
        let mut stops = parts.as_slice();
        let first = stops.first()?.trim();
        if first.starts_with("to ") || first.ends_with("deg") || first.ends_with("turn") {
            if !matches!(first, "to bottom" | "180deg") {
                continue;
            }
            stops = &stops[1..];
        }
        let at = stops
            .iter()
            .position(|s| !s.trim().starts_with("transparent"))?;
        return if at == 0 {
            Some(0.0)
        } else {
            lengths_in(&stops[at]).first().copied()
        };
    }
    None
}

/// R63 (round 8): the band (R56's `.voice-dock`) has its full blur and fill behind the input and
/// round it: the top fade of its mask (`mask-image` and `-webkit-mask-image`, the top-to-bottom
/// layer) turns opaque at least 8px above the input's top, measured from the band's top: the
/// band's top padding plus the composer's top margin and padding in the bottom chat; the page's
/// band's (the `.voice-page-send` form) top padding on `/voice`. At 1280px and 390px. Only the
/// room above the input fades. Fails today: the bottom chat's input starts 10px under the band's
/// top and /voice's 12px, while both masks are opaque only at 16px.
#[test]
fn the_band_is_fully_blurred_above_the_input() {
    let mut wrong = Vec::new();
    for (what, units) in [("1280px", WIDE), ("390px", PHONE)] {
        let css = sheet_at(units, false);
        let narrow = units.width < 700.0;
        let mut check = |place: &str, sels: &[&str], input_top: f64| {
            for p in ["mask-image", "-webkit-mask-image"] {
                let mask = raw_on(&css, sels, p);
                match mask.as_deref().map(|m| (m, opaque_from_top(m))) {
                    Some((_, Some(o))) if o <= input_top - 8.0 + 0.5 => {}
                    got => wrong.push(format!(
                        "{what}, {place}: the band's {p} {got:?} is not opaque by {}px from its top (the input starts {input_top}px down, less 8px)",
                        input_top - 8.0
                    )),
                }
            }
        };
        let vars = vars_of(&css, &voice_scopes(OPEN), narrow);
        let chat_input = side_px(&css, &DOCK, "padding", 0, units, &vars)
            + insets(&css, &[&[".voice-compose"]], 0, units, &vars);
        check("the bottom chat", &DOCK, chat_input);
        let vars = vars_of(&css, &voice_scopes(PAGE), narrow);
        let page_input = side_raw(&css, &PAGE_DOCK, "padding", 0)
            .or_else(|| side_raw(&css, &[".voice-page-send"], "padding", 0))
            .and_then(|v| length(&v, units, &vars))
            .unwrap_or(0.0);
        check("/voice", &PAGE_DOCK, page_input);
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// The states in which `sheet` shows other icons than R64 wants on the resting button (in the
/// bar's slot, the chat closed): hovered or focused, exactly play, whatever the activity or the
/// draft; else what R28 says (a draft → send, paused → play, else the activity's own).
fn rest_icon_errors(sheet: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    for activity in ["idle", "thinking", "talking", "listening", "paused"] {
        for draft in [false, true] {
            for hover in [false, true] {
                let state = IconState {
                    activity,
                    draft,
                    hover,
                    open: false,
                };
                let wanted = if hover {
                    "play"
                } else if draft {
                    "send"
                } else if activity == "paused" {
                    "play"
                } else {
                    activity
                };
                let shown = icons_shown(sheet, state);
                if shown != [wanted] {
                    wrong.push(format!("{state:?}: shows {shown:?}, not [{wanted:?}]"));
                }
            }
        }
    }
    wrong
}

/// R64 (round 8): hovering (or focusing with the keyboard) the resting button in the bar swaps its
/// icon for exactly `play`, a hint of what it does; without hover it shows its state's icon (R28,
/// the slot's rules). The open chat's hover rules are unchanged: there hover still shows pause
/// while listening or talking (`the_button_shows_the_icon_of_its_state`, which this test leaves
/// to hold). A device that hovers is assumed (`(hover:hover)` blocks count). Fails today: at rest
/// hover changes nothing.
#[test]
fn the_resting_button_shows_play_on_hover() {
    let wrong = rest_icon_errors(&source(SHEET));
    assert!(
        wrong.is_empty(),
        "{SHEET}: the resting button's icon is not play on hover:\n{}",
        wrong.join("\n")
    );
}

/// The round 8 readers read right (passes today).
#[test]
fn the_round_8_readers_read_right() {
    assert_eq!(
        opaque_from_top(
            "linear-gradient(transparent,#000 16px),linear-gradient(90deg,transparent,#000 16px,#000 calc(100% - 16px),transparent)"
        ),
        Some(16.0)
    );
    assert_eq!(
        opaque_from_top(
            "linear-gradient(90deg,transparent,#000 4px),linear-gradient(to bottom,transparent 0,#000 1rem)"
        ),
        Some(16.0)
    );
    assert_eq!(opaque_from_top("linear-gradient(#000,#000)"), Some(0.0));
    assert_eq!(opaque_from_top("linear-gradient(transparent,#000)"), None);
    assert_eq!(
        opaque_from_top("linear-gradient(to top,transparent,#000 4px)"),
        None
    );
    // the icons at rest: R28's slot rules, then play on hover, wins at rest and leaves the open chat
    let rest = format!(
        "{ICON_SHEET}{}",
        r#"
.voice-slot:not([data-open]):not([data-draft])[data-activity="idle"] [data-voice-icon="idle"],
.voice-slot:not([data-open]):not([data-draft])[data-activity="thinking"] [data-voice-icon="thinking"],
.voice-slot:not([data-open]):not([data-draft])[data-activity="talking"] [data-voice-icon="talking"],
.voice-slot:not([data-open]):not([data-draft])[data-activity="listening"] [data-voice-icon="listening"],
.voice-slot:not([data-open]):not([data-draft])[data-activity="paused"] [data-voice-icon="play"],
.voice-slot:not([data-open])[data-draft] [data-voice-icon="send"]{display:flex}
@media (hover:hover){
.voice-slot .voice-button:hover [data-voice-icon="play"]{display:flex}
.voice-slot .voice-button:hover .voice-icon:not([data-voice-icon="play"]){display:none}
}
"#
    );
    assert_eq!(rest_icon_errors(&rest), Vec::<String>::new());
    assert_eq!(icon_state_errors(&rest), Vec::<String>::new());
    assert!(!rest_icon_errors(ICON_SHEET).is_empty(), "no slot rules");
    let no_hover = rest.replace(
        ".voice-slot .voice-button:hover [data-voice-icon=\"play\"]{display:flex}",
        "",
    );
    assert!(
        !rest_icon_errors(&no_hover).is_empty(),
        "play does not show on hover"
    );
}

// ---- task 358, round 2 (R14, R15): the bubbles' colours and frost, on the page and in the chat --

/// The value the cascade gives the first of `properties` on a bubble of `side`, in the bottom
/// chat (`page` false) or on the chat page (`page` true).
fn bubble_look(css: &str, side: &str, page: bool, properties: &[&str]) -> Option<String> {
    properties
        .iter()
        .find_map(|p| bubble_cascade(css, side, page, p))
}

/// Task 358, R14: the message bubbles, in the bottom chat and on the chat page, wear this
/// branch's colours: the user's is filled with `--accent-tint` (no longer the accent) and its text
/// is `--fg` (no longer `--on-accent`); the agent's is filled with `--bg-2` within a `--line`
/// border. No rule of the sheet gives a bubble `--on-accent`, and `ui/chat.css` (if it is still
/// there) gives `.voice-bubble` no colour of its own: the colours live in one place. Fails at
/// fe77535: the user's bubble is the accent with `--on-accent` text.
#[test]
fn the_bubbles_wear_the_colours_of_358() {
    let css = look_css();
    let mut wrong = Vec::new();
    for (place, page) in [("the bottom chat", false), ("the chat page", true)] {
        let fill = bubble_look(&css, "user", page, &["background", "background-color"]);
        if !fill
            .as_deref()
            .is_some_and(|f| f.contains("var(--accent-tint)"))
        {
            wrong.push(format!(
                "{place}: the user's bubble is filled with {fill:?}, not var(--accent-tint)"
            ));
        }
        let ink = bubble_look(&css, "user", page, &["color"]);
        if ink.as_deref() != Some("var(--fg)") {
            wrong.push(format!(
                "{place}: the user's text is {ink:?}, not var(--fg)"
            ));
        }
        let fill = bubble_look(&css, "iter", page, &["background", "background-color"]);
        if !fill.as_deref().is_some_and(|f| f.contains("var(--bg-2)")) {
            wrong.push(format!(
                "{place}: the agent's bubble is filled with {fill:?}, not var(--bg-2)"
            ));
        }
        let border = bubble_look(&css, "iter", page, &["border", "border-color"]);
        if !border.as_deref().is_some_and(|b| b.contains("var(--line)")) {
            wrong.push(format!(
                "{place}: the agent's bubble has the border {border:?}, not var(--line)"
            ));
        }
    }
    for (selector, d) in rules_where(|s| s.contains(".voice-bubble")) {
        if d.contains("--on-accent") {
            wrong.push(format!("`{selector}` still uses --on-accent: {d}"));
        }
    }
    let chat_css = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/chat.css");
    if chat_css.exists() {
        for (list, d) in rules(&uncommented(&source("ui/chat.css"))) {
            if !list.contains("voice-bubble") {
                continue;
            }
            for p in [
                "background",
                "background-color",
                "color",
                "border",
                "border-color",
            ] {
                if let Some(v) = value(&d, p) {
                    wrong.push(format!(
                        "ui/chat.css `{list}` gives a bubble its own {p}:{v} (the colours live in {SHEET})"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// Task 358, R15: every bubble is frosted where it is shown, the bottom chat and the chat page:
/// its fill is a `color-mix(.., transparent)` with 85% to 90% of its colour (near-opaque, never
/// fully transparent nor fully opaque) under a `backdrop-filter` and a `-webkit-backdrop-filter`
/// that blur (at least 32px, R62); under forced colours a bubble keeps a border. The cascade is
/// read per place, so a page rule cannot take the frost away (`frosted_value` reads the sheet as
/// one). Passes at fe77535 for the frost (351 frosted the bubbles with `--accent`, R14 changes
/// only the colour); it guards the frost while the colours change.
#[test]
fn every_bubble_is_frosted_on_the_page_and_in_the_chat() {
    let css = look_css();
    let mut wrong = Vec::new();
    for (place, page) in [("the bottom chat", false), ("the chat page", true)] {
        for side in ["user", "iter"] {
            let fill = bubble_look(&css, side, page, &["background", "background-color"]);
            match fill.as_deref().and_then(frost_share) {
                Some(p) if (85.0..=90.0).contains(&p) => {}
                got => wrong.push(format!(
                    "{place}, {side}: the fill {fill:?} is {got:?}% colour, not a near-opaque frost (85% to 90%)"
                )),
            }
            for p in ["backdrop-filter", "-webkit-backdrop-filter"] {
                let filter = bubble_look(&css, side, page, &[p]);
                match filter.as_deref().and_then(blur_px) {
                    Some(b) if b >= 32.0 => {}
                    got => wrong.push(format!(
                        "{place}, {side}: {p} {filter:?} blurs {got:?}px, not at least 32px"
                    )),
                }
            }
        }
    }
    let forced = media(&uncommented(&source(SHEET)), "forced-colors:active").join("\n");
    let bordered = rules(&forced).into_iter().any(|(list, d)| {
        selectors(&list).iter().any(|s| {
            let last = simple_selectors(last_compound(s));
            last.iter().any(|x| x == ".voice-bubble") && !last.iter().any(|x| x.starts_with(':'))
        }) && value(&d, "border").is_some_and(|b| b.contains("CanvasText"))
    });
    if !bordered {
        wrong.push("under forced colours a bubble has no CanvasText border".to_string());
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

// ---- task 358, round 3 (R17-R25): the user's review of round 2 -----------------------------------

/// The chat's own sheet (the days, the ticks and the chat page's frame round 351's).
const CHAT_SHEET: &str = "ui/chat.css";

/// `path` (comments removed) as a window `units` wide with a fine pointer sees it, light, motion
/// allowed: no forced-colors, dark, reduced-motion or coarse-pointer blocks; the narrow-screen
/// (`max-width`) blocks kept only under 700px (all of them: voice.css's 700px and 600px, chat.css's
/// 900px).
fn sheet_of(path: &str, units: Units) -> String {
    let mut css = uncommented(&source(path));
    for q in [
        "forced-colors",
        "prefers-color-scheme:dark",
        "prefers-reduced-motion:reduce",
        "pointer:coarse",
    ] {
        css = without_media(&css, q);
    }
    if units.width > 700.0 {
        css = without_media(&css, "max-width");
    }
    css
}

/// voice.css then chat.css, as the chat page reads them (`sheet_of` each).
fn page_sheet(units: Units) -> String {
    format!(
        "{}\n{}",
        sheet_of(SHEET, units),
        sheet_of(CHAT_SHEET, units)
    )
}

/// The bar's column gap at `units` (`ui/frame.css` `.bar`): the last `column-gap`, or the column
/// part of the last `gap` (its second word, else its only one).
fn bar_gap(units: Units) -> f64 {
    let css = sheet_of("ui/frame.css", units);
    let mut gap = None;
    for (list, d) in rules(&css) {
        if !selectors(&list).iter().any(|s| s == ".bar") {
            continue;
        }
        if let Some(g) = value(&d, "gap") {
            let words: Vec<&str> = g.split_whitespace().collect();
            gap = words.get(1).or(words.first()).map(|w| w.to_string());
        }
        if let Some(g) = value(&d, "column-gap") {
            gap = Some(g.to_string());
        }
    }
    gap.and_then(|g| length(&g, units, &|_| None))
        .unwrap_or(0.0)
}

/// [`cascade`] for a side of a box property (`margin`/`padding`, its long form or shorthand; side
/// 0 top, 1 right, 2 bottom, 3 left).
fn cascade_side(
    css: &str,
    class: &str,
    place: Place,
    property: &str,
    side: usize,
) -> Option<String> {
    let wanted = format!(".{class}");
    let mut best: Option<((u32, u32, u32), String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            let simples = simple_selectors(last_compound(&s));
            if !simples.contains(&wanted) || simples.iter().any(|x| x.starts_with("::")) {
                continue;
            }
            let Some(spec) = place_picks(&s, place) else {
                continue;
            };
            if let Some(v) = box_side(&d, property, side)
                && best.as_ref().is_none_or(|(b, _)| spec >= *b)
            {
                best = Some((spec, v));
            }
        }
    }
    best.map(|(_, v)| v)
}

/// How far Search's right edge is from the end of the bar's content when the button's slot is in
/// `place`: 0 when the slot is `display:none`, else the bar's gap, the slot's width and its
/// horizontal margins. `None` when the slot's width cannot be read.
fn slot_room(css: &str, place: Place, units: Units) -> Option<f64> {
    if cascade(css, "voice-slot", place, &["display"]).as_deref() == Some("none") {
        return Some(0.0);
    }
    let vars = vars_of(css, &[":root", ".voice-slot"], units.width < 700.0);
    let px = |v: Option<String>| v.map_or(Some(0.0), |v| length(&v, units, &vars));
    let width = length(
        &cascade(css, "voice-slot", place, &["width"])?,
        units,
        &vars,
    )?;
    Some(
        bar_gap(units)
            + width
            + px(cascade_side(css, "voice-slot", place, "margin", 3))?
            + px(cascade_side(css, "voice-slot", place, "margin", 1))?,
    )
}

/// R17 (task 358, round 3): while the chat is open the AI button is out of the bar, and Search
/// takes its slot: the slot (`.voice-slot`, which voice.js marks `data-open` while the button is
/// out of it: the open chat and the chat page) collapses, `display:none` or no width with margins
/// that give the bar's gap back, so Search sits at the bar's right edge with no gap; the early
/// restore's `.voice-open` on `<html>` collapses it the same from the first paint (no jump on a
/// page change; `nothing_in_the_bar_moves_on_a_restore` asks the same of every change). At rest
/// the slot keeps its place. At 1280px and 390px. Fails today: the slot keeps its 32px (R58).
#[test]
fn search_takes_the_slot_while_the_chat_is_open() {
    let mut wrong = Vec::new();
    for (what, units) in [("1280px", WIDE), ("390px", PHONE)] {
        let css = sheet_of(SHEET, units);
        for (state, place) in [("the open chat", OPEN), ("the early .voice-open", EARLY)] {
            match slot_room(&css, place, units) {
                Some(r) if r.abs() <= 0.5 => {}
                r => wrong.push(format!(
                    "{what}, {state}: Search ends {r:?}px before the bar's end (the slot keeps its room)"
                )),
            }
        }
        match slot_room(&css, REST, units) {
            Some(r) if r >= 24.0 => {}
            r => wrong.push(format!(
                "{what}, at rest: the slot takes {r:?}px, not the button's place"
            )),
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// The value the cascade gives the first found of `properties` on an element of one of `classes`
/// (the last compound names it, no pseudo-class or pseudo-element) in the bottom chat (`page`
/// false: no chat-page context in the selector) or on the chat page (`page` true: no bottom-chat
/// context): the highest specificity wins, then the later rule.
fn part_look(css: &str, classes: &[&str], page: bool, properties: &[&str]) -> Option<String> {
    let elsewhere: &[&str] = if page {
        &[".voice-chat", ".voice-core", ".voice-compose"]
    } else {
        &[
            ".voice-page",
            ".voice-log",
            ".voice-page-send",
            ".chat",
            ".chat-day",
        ]
    };
    let place = if page { PAGE } else { OPEN };
    let mut best: Option<((u32, u32, u32), String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            let last = simple_selectors(last_compound(&s));
            if !last
                .iter()
                .any(|x| classes.iter().any(|c| *x == format!(".{c}")))
                || last.iter().any(|x| x.starts_with(':'))
            {
                continue;
            }
            if simple_selectors(&s)
                .iter()
                .any(|x| elsewhere.contains(&x.as_str()))
            {
                continue;
            }
            let Some(spec) = place_picks(&s, place) else {
                continue;
            };
            for p in properties {
                if let Some(v) = value(&d, p)
                    && best.as_ref().is_none_or(|(b, _)| spec >= *b)
                {
                    best = Some((spec, v.to_string()));
                }
            }
        }
    }
    best.map(|(_, v)| v)
}

/// The band in each place: what it is called, whether it is the chat page's, its classes.
const BANDS: [(&str, bool, &[&str]); 2] = [
    ("the bottom chat's band", false, &["voice-dock"]),
    (
        "the chat page's band",
        true,
        &["voice-dock", "voice-page-send"],
    ),
];

/// R18 (task 358, round 3): the band of the composer (`.voice-dock`, in the bottom chat and on
/// the chat page) lets the page show through, blurred: its fill is none, `transparent` or a
/// `color-mix(.., transparent)` of at most 40% colour (no near-opaque white), and it keeps a
/// `backdrop-filter` and `-webkit-backdrop-filter` blur of at least 20px. Fails today: the fill is
/// 80% `--bg`.
#[test]
fn the_band_shows_the_page_through_blurred() {
    let css = page_sheet(WIDE);
    let mut wrong = Vec::new();
    for (what, page, classes) in BANDS {
        let fill = part_look(&css, classes, page, &["background", "background-color"]);
        let share = match fill.as_deref() {
            None | Some("none" | "transparent") => Some(0.0),
            Some(f) => frost_share(f),
        };
        if !share.is_some_and(|s| s <= 40.0) {
            wrong.push(format!(
                "{what}: its fill {fill:?} is {share:?}% colour, not transparent (40% at most)"
            ));
        }
        for p in ["backdrop-filter", "-webkit-backdrop-filter"] {
            let f = part_look(&css, classes, page, &[p]);
            if !f.as_deref().and_then(blur_px).is_some_and(|b| b >= 20.0) {
                wrong.push(format!("{what}: {p} {f:?} is not a blur of 20px or more"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}, {CHAT_SHEET}:\n{}",
        wrong.join("\n")
    );
}

/// R19 (task 358, round 3): the messages fade into the band over a short edge: the top fade of
/// the band's mask (`mask-image` and `-webkit-mask-image`, its top-to-bottom layer) turns opaque
/// within 6px of its top (a third of round 2's 16px, about 5px), and there is a fade (not 0). In
/// the bottom chat and on the chat page. Fails today: opaque at 16px.
#[test]
fn the_messages_fade_into_the_band_over_a_short_edge() {
    let css = page_sheet(WIDE);
    let mut wrong = Vec::new();
    for (what, page, classes) in BANDS {
        for p in ["mask-image", "-webkit-mask-image"] {
            let mask = part_look(&css, classes, page, &[p]);
            match mask.as_deref().and_then(opaque_from_top) {
                Some(o) if o > 0.0 && o <= 6.0 => {}
                o => wrong.push(format!(
                    "{what}: {p} {mask:?} turns opaque at {o:?}px, not within 6px of its top"
                )),
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}, {CHAT_SHEET}:\n{}",
        wrong.join("\n")
    );
}

/// The row gap of a list (`row-gap`, or the first word of `gap`) among `sels`, in px.
fn row_gap(css: &str, sels: &[&str], units: Units, vars: &dyn Fn(&str) -> Option<String>) -> f64 {
    raw_on(css, sels, "row-gap")
        .or_else(|| {
            raw_on(css, sels, "gap").and_then(|g| g.split_whitespace().next().map(String::from))
        })
        .and_then(|g| length(&g, units, vars))
        .unwrap_or(0.0)
}

/// The most room below the last item of a list (its bottom margin and padding) that a rule
/// picked by `pick` gives (`:last-child` or `:last-of-type`).
fn last_item_room(
    css: &str,
    pick: impl Fn(&str) -> bool,
    units: Units,
    vars: &dyn Fn(&str) -> Option<String>,
) -> f64 {
    rules(css)
        .into_iter()
        .flat_map(|(l, d)| selectors(&l).into_iter().map(move |s| (s, d.clone())))
        .filter(|(s, _)| (s.contains(":last-child") || s.contains(":last-of-type")) && pick(s))
        .map(|(_, d)| {
            ["margin", "padding"]
                .iter()
                .filter_map(|p| box_side(&d, p, 2))
                .filter_map(|v| length(&v, units, vars))
                .sum::<f64>()
        })
        .fold(0.0, f64::max)
}

/// R20 (task 358, round 3): no gap under the conversation: scrolled to its end, the space from
/// the last message's bottom to the top of the composer's field is the space between two messages
/// (the list's row gap), within 2px; round 2 left an empty row there. In the bottom chat (the
/// list runs under the band to the core's bottom: the core's and the list's bottom insets and the
/// last item's room, less the band's bottom insets, the composer's and the field's one line) and
/// on the chat page (the log's bottom insets, the last item's room, the band's top insets). At
/// 1280px. Fails today: 32px in the bottom chat, 48px on the page, against a 10px gap.
#[test]
fn the_last_message_sits_on_the_composer_as_on_a_message() {
    let mut wrong = Vec::new();
    let css = sheet_of(SHEET, WIDE);
    let vars = vars_of(&css, &voice_scopes(OPEN), false);
    let side = |sels: &[&str], p: &str, s: usize| side_px(&css, sels, p, s, WIDE, &vars);
    let last_above = side(&[".voice-core"], "padding", 2)
        + side(&CHAT_LIST, "margin", 2)
        + side(&CHAT_LIST, "padding", 2)
        + last_item_room(
            &css,
            |s| {
                (s.contains(".voice-list") || s.contains(".voice-core"))
                    && !s.contains(".voice-page")
                    && !s.contains(".voice-log")
            },
            WIDE,
            &vars,
        );
    let input_above = side(&DOCK, "padding", 2)
        + side(&DOCK, "margin", 2)
        + side(&[".voice-compose"], "margin", 2)
        + side(&[".voice-compose"], "padding", 2)
        + one_line(&css, &CHAT_FIELD, WIDE, &vars);
    let space = last_above - input_above;
    let gap = row_gap(&css, &CHAT_LIST, WIDE, &vars);
    if (space - gap).abs() > 2.0 {
        wrong.push(format!(
            "the bottom chat: {space}px between the last message and the field, {gap}px between two messages"
        ));
    }
    let css = page_sheet(WIDE);
    let vars = vars_of(&css, &voice_scopes(PAGE), false);
    let side = |sels: &[&str], p: &str, s: usize| side_px(&css, sels, p, s, WIDE, &vars);
    let space = side(&PAGE_LIST, "margin", 2)
        + side(&PAGE_LIST, "padding", 2)
        + last_item_room(
            &css,
            |s| {
                (s.contains(".voice-log") || s.contains(".voice-page") || s.contains(".voice-list"))
                    && !s.contains(".voice-core")
                    && !s.contains(".voice-chat")
            },
            WIDE,
            &vars,
        )
        + side(&PAGE_DOCK, "margin", 0)
        + side(&[".voice-page-send"], "margin", 0)
        + side(&PAGE_DOCK, "padding", 0).max(side(&[".voice-page-send"], "padding", 0))
        + side(&PAGE_FIELD, "margin", 0);
    let gap = row_gap(&css, &PAGE_LIST, WIDE, &vars);
    if (space - gap).abs() > 2.0 {
        wrong.push(format!(
            "the chat page: {space}px between the last message and the field, {gap}px between two messages"
        ));
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}, {CHAT_SHEET}:\n{}",
        wrong.join("\n")
    );
}

/// The last `border-radius` (or a corner's) `css` gives exactly one of `sels`.
fn radius_on(css: &str, sels: &[&str]) -> Option<String> {
    raw_on(css, sels, "border-radius")
}

/// R21 (task 358, round 3): one rounding: Search, the fields (`.control`, the bottom chat's and
/// the chat page's composer fields), the days of the sidebar (wide and narrow) and the message
/// bubbles (both sides, both places, every corner: no smaller tail corner) are rounded
/// `var(--r-md)`; round things stay round (the pie's dots, the chat's close and maximize, the AI
/// button off the bar: `50%`) and the counts stay pills (`var(--r-pill)`). At 1280px and 390px.
/// Fails today: the composer fields are 20px, the bubbles 16px with a 4px tail, the narrow days
/// pills.
#[test]
fn one_rounding_everywhere() {
    let md = "var(--r-md)";
    let mut wrong = Vec::new();
    let mut want = |what: String, got: Option<String>, wanted: &str| {
        if got.as_deref() != Some(wanted) {
            wrong.push(format!("{what}: border-radius {got:?}, not {wanted}"));
        }
    };
    want(
        "Search".into(),
        radius_on(&sheet_of("ui/search.css", WIDE), &[".search-btn"]),
        md,
    );
    want(
        "a field (.control)".into(),
        radius_on(&sheet_of("ui/control.css", WIDE), &[".control"]),
        md,
    );
    for (what, units) in [("1280px", WIDE), ("390px", PHONE)] {
        let voice = sheet_of(SHEET, units);
        for (field, sels) in [
            ("the bottom chat's field", &CHAT_FIELD[..]),
            ("the chat page's field", &PAGE_FIELD[..]),
        ] {
            // its own radius, or none (then .control's)
            let got = radius_on(&voice, sels).or(Some(md.to_string()));
            want(format!("{what}, {field}"), got, md);
        }
        let chat = sheet_of(CHAT_SHEET, units);
        want(
            format!("{what}, a day of the sidebar"),
            radius_on(&chat, &[".chat-days a"]),
            md,
        );
        want(
            format!("{what}, a day's count"),
            radius_on(&chat, &[".chat-count"]),
            "var(--r-pill)",
        );
        for (dot, sels) in [
            ("a dot of the pie", &[".voice-dot"][..]),
            ("the chat's close and maximize", &[".voice-tool"][..]),
        ] {
            want(format!("{what}, {dot}"), radius_on(&voice, sels), "50%");
        }
        want(
            format!("{what}, the AI button in the open chat"),
            cascade(&voice, "voice-button", OPEN, &["border-radius"]),
            "50%",
        );
    }
    let css = page_sheet(WIDE);
    for (place, page) in [("the bottom chat", false), ("the chat page", true)] {
        for side in ["user", "iter"] {
            want(
                format!("{place}, the {side} bubble"),
                bubble_look(&css, side, page, &["border-radius"]),
                md,
            );
        }
    }
    for (list, d) in rules(&css) {
        for s in selectors(&list) {
            let last = simple_selectors(last_compound(&s));
            if !last.iter().any(|x| x == ".voice-bubble")
                || last.iter().any(|x| x.starts_with("::"))
            {
                continue;
            }
            for decl in d.split(';') {
                if let Some((n, v)) = decl.split_once(':')
                    && n.trim().starts_with("border-")
                    && n.trim().ends_with("-radius")
                    && v.trim() != md
                {
                    wrong.push(format!(
                        "`{s}` rounds a corner apart: {}:{}",
                        n.trim(),
                        v.trim()
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "the radii:\n{}", wrong.join("\n"));
}

/// R22 (task 358, round 3): the days sidebar has the page's background: `.chat-days`'s fill is
/// `var(--bg)` (or none: the page's shows), never `--bg-2`; its right border (`var(--line)`)
/// stays. Fails today: `--bg-2`.
#[test]
fn the_days_sidebar_has_the_pages_background() {
    let css = sheet_of(CHAT_SHEET, WIDE);
    let fill = raw_on(&css, &[".chat-days"], "background")
        .or_else(|| raw_on(&css, &[".chat-days"], "background-color"));
    assert!(
        matches!(
            fill.as_deref(),
            None | Some("var(--bg)" | "transparent" | "none")
        ),
        "{CHAT_SHEET}: the days sidebar is filled with {fill:?}, not the page's var(--bg)"
    );
    let border = raw_on(&css, &[".chat-days"], "border-right");
    assert!(
        border.as_deref().is_some_and(|b| b.contains("var(--line)")),
        "{CHAT_SHEET}: the days sidebar lost its right border: {border:?}"
    );
}

/// R23 (task 358, round 3): a session's divider is its time alone (`chat_tests`'
/// `a_session_divider_shows_only_its_time` says the text): no line at its sides, so no
/// `::before`/`::after` of `.chat-session` or `.voice-started` paints (a background or a border),
/// in any mode (forced colours included). Fails today: chat.css draws a rule on each side.
#[test]
fn a_session_divider_has_no_lines() {
    let mut wrong = Vec::new();
    for sheet in [SHEET, CHAT_SHEET] {
        for (list, d) in rules(&uncommented(&source(sheet))) {
            for s in selectors(&list) {
                let last = simple_selectors(last_compound(&s));
                if !last
                    .iter()
                    .any(|x| x == ".chat-session" || x == ".voice-started")
                    || !last.iter().any(|x| x == "::before" || x == "::after")
                {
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
                    if let Some(v) = value(&d, p)
                        && !matches!(v, "none" | "0" | "transparent")
                    {
                        wrong.push(format!("{sheet}: `{s}` draws a line: {p}:{v}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A day link of the sidebar: whether it is the shown day (`aria-current`), whether the pointer
/// (or the keyboard's focus) is on it, and whether it is on another day of the list.
#[derive(Clone, Copy, Debug)]
struct DayLink {
    current: bool,
    hovered: bool,
    other_hovered: bool,
}

/// The specificity of a selector, read roughly: ids, then classes, attributes and pseudo-classes
/// (the arguments of `:not`/`:is`/`:has` counted in), then types.
fn rough_specificity(selector: &str) -> (u32, u32, u32) {
    let mut spec = (0, 0, 0);
    for simple in simple_selectors(selector) {
        let add = if simple.starts_with('#') {
            (1, 0, 0)
        } else if let Some(rest) = simple.strip_prefix(':').filter(|r| !r.starts_with(':')) {
            match rest.split_once('(') {
                Some(("where", _)) => (0, 0, 0),
                Some((_, a)) => arguments(a.strip_suffix(')').unwrap_or(a))
                    .iter()
                    .map(|x| rough_specificity(x))
                    .max()
                    .unwrap_or((0, 0, 0)),
                None => (0, 1, 0),
            }
        } else if simple.starts_with('.') || simple.starts_with('[') {
            (0, 1, 0)
        } else {
            // a type, or a pseudo-element (`::x`), which counts as one
            (0, 0, 1)
        };
        spec = (spec.0 + add.0, spec.1 + add.1, spec.2 + add.2);
    }
    spec
}

/// Whether `selector` picks the day link `link` (its ancestors are the sidebar's structure:
/// classes and types hold). `[aria-current]` is the link's, `:hover`/`:focus-visible`/`:focus` too;
/// `:has(x)` holds when a link of the list matches `x`: this one, another one hovered, or the
/// shown day (when it is another); `:not()`, `:is()`, `:where()` as CSS says. `None` for a
/// pseudo-element.
fn day_picks(selector: &str, link: DayLink) -> Option<bool> {
    for simple in simple_selectors(selector) {
        if simple.starts_with("::") {
            return None;
        }
        let holds = if let Some(inner) = simple.strip_prefix('[') {
            if inner.starts_with("aria-current") {
                link.current
            } else {
                true
            }
        } else if let Some(rest) = simple.strip_prefix(':') {
            let (name, args) = match rest.split_once('(') {
                Some((n, a)) => (n, Some(a.strip_suffix(')').unwrap_or(a))),
                None => (rest, None),
            };
            let any = |a: &str, l: DayLink| {
                arguments(a)
                    .iter()
                    .any(|x| day_picks(x, l).unwrap_or(false))
            };
            match (name, args) {
                ("hover" | "focus-visible" | "focus" | "focus-within", _) => link.hovered,
                ("not", Some(a)) => !any(a, link),
                ("is" | "where", Some(a)) => any(a, link),
                ("has", Some(a)) => {
                    let mut links = vec![link];
                    if link.other_hovered {
                        links.push(DayLink {
                            current: false,
                            hovered: true,
                            other_hovered: false,
                        });
                    }
                    if !link.current {
                        links.push(DayLink {
                            current: true,
                            hovered: false,
                            other_hovered: false,
                        });
                    }
                    links.into_iter().any(|l| any(a, l))
                }
                _ => true,
            }
        } else {
            true
        };
        if !holds {
            return Some(false);
        }
    }
    Some(true)
}

/// The fill the sheet gives the day link `link`: the cascade of `background`/`background-color`
/// over the rules of the sidebar (`.chat-days` in the selector) whose last compound is the link
/// (`a`, no class, no pseudo-element).
fn day_fill(css: &str, link: DayLink) -> Option<String> {
    let mut best: Option<((u32, u32, u32), String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            if !s.contains(".chat-days") {
                continue;
            }
            let last = simple_selectors(last_compound(&s));
            if !last.iter().any(|x| x == "a") || last.iter().any(|x| x.starts_with('.')) {
                continue;
            }
            if day_picks(&s, link) != Some(true) {
                continue;
            }
            let spec = rough_specificity(&s);
            for p in ["background", "background-color"] {
                if let Some(v) = value(&d, p)
                    && best.as_ref().is_none_or(|(b, _)| spec >= *b)
                {
                    best = Some((spec, v.to_string()));
                }
            }
        }
    }
    best.map(|(_, v)| v)
}

/// Whether a fill highlights a day (something other than the sidebar's own background).
fn highlights(fill: Option<&str>) -> bool {
    !matches!(
        fill,
        None | Some("none" | "transparent" | "var(--bg)" | "inherit" | "initial" | "unset")
    )
}

/// R24 (task 358, round 3): one highlight in the days sidebar, as the tables' add row: the shown
/// day is highlighted unless another day is hovered, and then only the hovered one is; a hovered
/// shown day stays highlighted; a day neither shown nor hovered never is. The background changes
/// `ease-in-out` (the links' `transition` names the background, or all, with `ease-in-out`). Wide,
/// a device that hovers. Fails today: the shown day stays highlighted under another one's hover,
/// and the change eases out.
#[test]
fn one_day_is_highlighted_at_a_time() {
    let css = sheet_of(CHAT_SHEET, WIDE);
    let mut wrong = Vec::new();
    for (what, link, lit) in [
        (
            "the shown day, nothing hovered",
            DayLink {
                current: true,
                hovered: false,
                other_hovered: false,
            },
            true,
        ),
        (
            "the shown day, another one hovered",
            DayLink {
                current: true,
                hovered: false,
                other_hovered: true,
            },
            false,
        ),
        (
            "the shown day, hovered",
            DayLink {
                current: true,
                hovered: true,
                other_hovered: false,
            },
            true,
        ),
        (
            "another day, hovered",
            DayLink {
                current: false,
                hovered: true,
                other_hovered: false,
            },
            true,
        ),
        (
            "another day, nothing hovered",
            DayLink {
                current: false,
                hovered: false,
                other_hovered: false,
            },
            false,
        ),
        (
            "another day, a third one hovered",
            DayLink {
                current: false,
                hovered: false,
                other_hovered: true,
            },
            false,
        ),
    ] {
        let fill = day_fill(&css, link);
        if highlights(fill.as_deref()) != lit {
            wrong.push(format!(
                "{what}: filled {fill:?}, {}",
                if lit {
                    "not highlighted"
                } else {
                    "highlighted"
                }
            ));
        }
    }
    let eased = rules(&css).into_iter().any(|(list, d)| {
        selectors(&list)
            .iter()
            .any(|s| s.contains(".chat-days") && simple_selectors(last_compound(s)) == ["a"])
            && value(&d, "transition").is_some_and(|t| {
                t.contains("ease-in-out") && (t.contains("background") || t.contains("all"))
            })
    });
    if !eased {
        wrong.push("a day's background does not change ease-in-out".into());
    }
    assert!(wrong.is_empty(), "{CHAT_SHEET}:\n{}", wrong.join("\n"));
}

/// R25 (task 358, round 3): in the open chat (and on the chat page) with an empty composer the
/// button toggles the mic: in text mode (listen off, `idle`, or `paused`) hover or keyboard focus
/// shows play, what a click does; without hover idle shows its own icon. `icon_state_errors` now
/// asks it with the rest of R28 (`the_button_shows_the_icon_of_its_state`); this test names it.
/// Fails today: hovering the idle button shows the idle icon.
#[test]
fn in_text_mode_the_button_shows_play_on_hover() {
    let sheet = source(SHEET);
    for (activity, hover, wanted) in [
        ("idle", true, "play"),
        ("paused", true, "play"),
        ("idle", false, "idle"),
    ] {
        let state = IconState {
            activity,
            draft: false,
            hover,
            open: true,
        };
        assert_eq!(icons_shown(&sheet, state), [wanted], "{SHEET}: {state:?}");
    }
}

// ---- task 358, round 4 (R30, R31, R33): the drawn field, the gap, the clean-up -------------------

/// An element of the page for [`el_cascade`]: its type, its classes and its attributes (an id as
/// `#id`).
#[derive(Clone, Copy, Debug)]
struct El {
    tag: &'static str,
    classes: &'static [&'static str],
    attrs: &'static [&'static str],
}

/// The chat page's composer and what holds it, outermost first (`frame` with `chat_page`, then
/// `chat_view`): the field's ancestors.
const PAGE_COMPOSER: [El; 7] = [
    El {
        tag: "html",
        classes: &[],
        attrs: &[],
    },
    El {
        tag: "body",
        classes: &[],
        attrs: &[],
    },
    El {
        tag: "div",
        classes: &["page"],
        attrs: &[],
    },
    El {
        tag: "main",
        classes: &[],
        attrs: &["#main", "data-live", "tabindex"],
    },
    El {
        tag: "div",
        classes: &["chat"],
        attrs: &[],
    },
    El {
        tag: "section",
        classes: &["voice-page", "chat-day"],
        attrs: &["data-voice-page"],
    },
    El {
        tag: "form",
        classes: &["voice-page-send", "voice-dock"],
        attrs: &["data-voice-page-send", "method", "action"],
    },
];

/// The composer field's box on the chat page (`textarea(..)`'s `div.field`), shown or `hidden`.
const PAGE_FIELD_BOX: El = El {
    tag: "div",
    classes: &["field"],
    attrs: &[],
};
const PAGE_FIELD_BOX_HIDDEN: El = El {
    tag: "div",
    classes: &["field"],
    attrs: &["hidden"],
};

/// The field's head (the visually hidden label's row), the first child of `div.field`.
const FIELD_HEAD: El = El {
    tag: "div",
    classes: &["field-head"],
    attrs: &[],
};

/// Whether the compound `compound` (no combinator) holds for `el`, none of whose dynamic states
/// (`:hover`, `:focus`, ...) hold; `None` for a pseudo-element.
fn el_holds(compound: &str, el: El) -> Option<bool> {
    for simple in simple_selectors(compound) {
        if simple.starts_with("::") {
            return None;
        }
        let holds = if let Some(class) = simple.strip_prefix('.') {
            el.classes.contains(&class)
        } else if let Some(inner) = simple.strip_prefix('[') {
            let inner = inner.trim_end_matches(']');
            let name: String = inner
                .chars()
                .take_while(|c| !matches!(c, '=' | ']' | '~' | '|' | '^' | '$' | '*'))
                .collect();
            // task 403: an attribute may carry its value (`data-mode=mic`); a selector that asks
            // a value holds only on that value
            let wanted = inner
                .split_once('=')
                .map(|(_, v)| v.trim().trim_matches(['"', '\'']));
            el.attrs.iter().any(|a| {
                let (n, v) = match a.split_once('=') {
                    Some((n, v)) => (n, Some(v)),
                    None => (*a, None),
                };
                n == name.trim() && (wanted.is_none() || v == wanted)
            })
        } else if simple.starts_with('#') {
            el.attrs.contains(&simple.as_str())
        } else if let Some(rest) = simple.strip_prefix(':') {
            let (name, args) = match rest.split_once('(') {
                Some((n, a)) => (n, Some(a.strip_suffix(')').unwrap_or(a))),
                None => (rest, None),
            };
            let any = |a: &str| {
                arguments(a)
                    .iter()
                    .any(|x| el_holds(x, el).unwrap_or(false))
            };
            match (name, args) {
                ("not", Some(a)) => !any(a),
                ("is" | "where", Some(a)) => any(a),
                ("root", None) => el.tag == "html",
                // task 403: a state the element is in (`:hover`, `:focus-visible`, `:has(.chat)`)
                // is listed among its attributes
                _ => el.attrs.contains(&simple.as_str()),
            }
        } else {
            simple == "*" || simple == el.tag
        };
        if !holds {
            return Some(false);
        }
    }
    Some(true)
}

/// The compounds of a selector, its combinators dropped (`a > b c` is `a`, `b`, `c`).
fn compounds(selector: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut cur = String::new();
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

/// Whether `selector` picks `el` inside `ancestors` (roughly: its last compound holds for `el`,
/// each other compound for one of the ancestors; a sibling combinator never holds).
fn el_picks(selector: &str, el: El, ancestors: &[El]) -> bool {
    if selector.contains('+') || selector.contains('~') {
        return false;
    }
    let parts = compounds(selector);
    let Some((last, rest)) = parts.split_last() else {
        return false;
    };
    el_holds(last, el) == Some(true)
        && rest
            .iter()
            .all(|c| ancestors.iter().any(|a| el_holds(c, *a) == Some(true)))
}

/// The value the cascade of `css` gives `property` on `el` inside `ancestors`: `!important` first,
/// then the highest specificity, then the later rule; `!important` stripped.
fn el_cascade(css: &str, el: El, ancestors: &[El], property: &str) -> Option<String> {
    /// `!important`, then the specificity.
    type Rank = (bool, (u32, u32, u32));
    let mut best: Option<(Rank, String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            if !el_picks(&s, el, ancestors) {
                continue;
            }
            let Some(v) = value(&d, property) else {
                continue;
            };
            let important = v.contains("!important");
            let key = (important, rough_specificity(&s));
            if best.as_ref().is_none_or(|(b, _)| key >= *b) {
                best = Some((key, v.replace("!important", "").trim().to_string()));
            }
        }
    }
    best.map(|(_, v)| v)
}

/// The sheets the chat page's composer reads, in `/style.css`'s order, as a wide light window
/// sees them.
fn composer_sheet() -> String {
    [
        "base.css",
        "ui/control.css",
        "ui/field.css",
        SHEET,
        CHAT_SHEET,
    ]
    .iter()
    .map(|p| sheet_of(p, WIDE))
    .collect::<Vec<_>>()
    .join("\n")
}

/// R30 (task 358, round 4; fixes R27): on the chat page, in mic mode, voice.js sets `hidden` on
/// the composer's field box (`div.field`, the textarea's wrapper); the sheet must draw it hidden:
/// some rule gives `.field[hidden]` (or the composer's field) `display:none` and wins over
/// `.field{display:grid}`, which otherwise beats the browser's own `[hidden]`. The shown field
/// keeps a drawn display (the check reads the cascade right). In the bottom chat the textarea is
/// hidden itself: nothing may give it a display other than none while `hidden`. Fails today: the
/// hidden field is still `display:grid`, drawn under the state word.
#[test]
fn in_mic_mode_the_chat_pages_field_is_not_drawn() {
    let css = composer_sheet();
    let mut wrong = Vec::new();
    match el_cascade(&css, PAGE_FIELD_BOX, &PAGE_COMPOSER, "display") {
        Some(d) if d != "none" => {}
        d => wrong.push(format!(
            "the shown field box is display {d:?}: the cascade is not read as `.field{{display:grid}}`"
        )),
    }
    let hidden = el_cascade(&css, PAGE_FIELD_BOX_HIDDEN, &PAGE_COMPOSER, "display");
    if hidden.as_deref() != Some("none") {
        wrong.push(format!(
            "the chat page's hidden field box (div.field[hidden] in form.voice-page-send) is display {hidden:?}, not none"
        ));
    }
    const BOTTOM: [El; 3] = [
        El {
            tag: "div",
            classes: &["voice-chat"],
            attrs: &["#voice-chat", "data-voice-chat"],
        },
        El {
            tag: "div",
            classes: &["voice-core"],
            attrs: &[],
        },
        El {
            tag: "form",
            classes: &["voice-compose"],
            attrs: &["data-voice-compose", "method", "action"],
        },
    ];
    let textarea = El {
        tag: "textarea",
        classes: &["control"],
        attrs: &["#voice-text", "rows", "placeholder", "hidden"],
    };
    let bottom = el_cascade(&css, textarea, &BOTTOM, "display");
    if !matches!(bottom.as_deref(), None | Some("none")) {
        wrong.push(format!(
            "the bottom chat's hidden field is display {bottom:?}: drawn over the browser's [hidden]"
        ));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// R31 (task 358, round 4; fixes R20): on the chat page the space from the last message to the
/// composer's field equals the space between two messages (the log's row gap, within 2px). R20's
/// sum (the log's bottom insets, the last item's room, the band's top insets, the field's margin)
/// missed the field box's own grid: `textarea(..)` is a `div.field` (`display:grid; gap:6px`) whose
/// first row is the visually hidden label's head, so the textarea starts one row gap lower (17px
/// against 11px in the browser). That gap counts unless, in the composer, the field's row gap is
/// 0 or its head is out of the flow (`position:absolute|fixed`, `display:none|contents`). At
/// 1280px. Fails today: the field's 6px gap sits above the textarea.
#[test]
fn on_the_chat_page_the_last_message_sits_on_the_field_as_on_a_message() {
    let css = page_sheet(WIDE);
    let vars = vars_of(&css, &voice_scopes(PAGE), false);
    let side = |sels: &[&str], p: &str, s: usize| side_px(&css, sels, p, s, WIDE, &vars);
    let r20 = side(&PAGE_LIST, "margin", 2)
        + side(&PAGE_LIST, "padding", 2)
        + last_item_room(
            &css,
            |s| {
                (s.contains(".voice-log") || s.contains(".voice-page") || s.contains(".voice-list"))
                    && !s.contains(".voice-core")
                    && !s.contains(".voice-chat")
            },
            WIDE,
            &vars,
        )
        + side(&PAGE_DOCK, "margin", 0)
        + side(&[".voice-page-send"], "margin", 0)
        + side(&PAGE_DOCK, "padding", 0).max(side(&[".voice-page-send"], "padding", 0))
        + side(&PAGE_FIELD, "margin", 0);

    let full = composer_sheet();
    let mut inside = PAGE_COMPOSER.to_vec();
    inside.push(PAGE_FIELD_BOX);
    let head_out = matches!(
        el_cascade(&full, FIELD_HEAD, &inside, "position").as_deref(),
        Some("absolute" | "fixed")
    ) || matches!(
        el_cascade(&full, FIELD_HEAD, &inside, "display").as_deref(),
        Some("none" | "contents")
    );
    let grid = el_cascade(&full, PAGE_FIELD_BOX, &PAGE_COMPOSER, "display");
    let field_gap = if head_out || !matches!(grid.as_deref(), Some("grid" | "inline-grid" | "flex"))
    {
        0.0
    } else {
        el_cascade(&full, PAGE_FIELD_BOX, &PAGE_COMPOSER, "row-gap")
            .or_else(|| {
                el_cascade(&full, PAGE_FIELD_BOX, &PAGE_COMPOSER, "gap")
                    .and_then(|g| g.split_whitespace().next().map(String::from))
            })
            .and_then(|g| length(&g, WIDE, &vars))
            .unwrap_or(0.0)
    };
    let space = r20 + field_gap;
    let gap = row_gap(&css, &PAGE_LIST, WIDE, &vars);
    assert!(
        (space - gap).abs() <= 2.0,
        "the chat page: {space}px between the last message and the field ({r20}px of insets and \
         {field_gap}px of the field box's row gap above the textarea), {gap}px between two messages"
    );
}

/// R33 (task 358, round 4): round 3 removed the thinking row (R29), so its rules are dead: no
/// selector of the voice or chat sheet names `.voice-thinking`. Fails today: two rules do.
#[test]
fn no_rule_is_left_for_the_thinking_row() {
    let mut found = Vec::new();
    for path in [SHEET, CHAT_SHEET] {
        for (list, _) in rules(&uncommented(&source(path))) {
            if list.contains("voice-thinking") {
                found.push(format!("{path}: {}", list.trim()));
            }
        }
    }
    assert!(found.is_empty(), "dead rules:\n{}", found.join("\n"));
}

/// The `saturate(..)` amounts of a filter (`1.4`, `140%`).
fn saturations(filter: &str) -> Vec<f64> {
    filter
        .match_indices("saturate(")
        .filter_map(|(i, m)| {
            let arg = &filter[i + m.len()..];
            let arg = arg[..arg.find(')')?].trim();
            match arg.strip_suffix('%') {
                Some(p) => p.trim().parse::<f64>().ok().map(|p| p / 100.0),
                None => arg.parse().ok(),
            }
        })
        .collect()
}

/// R33 (task 358, round 4): the band's blur in dark mode has no colour cast: the
/// `backdrop-filter` (and `-webkit-`) the band gets in dark mode (the dark `@media` blocks and the
/// `[data-theme="dark"]` rules read in) saturates nothing (`saturate` absent, or at most 1), so a
/// dark page shows through it neutral, in the bottom chat and on the chat page; it stays a blur.
/// Fails today: `saturate(1.4)`, which tints the dark band.
#[test]
fn the_dark_band_blurs_without_a_colour_cast() {
    let dark = |path: &str| {
        let mut css = uncommented(&source(path));
        for q in [
            "forced-colors",
            "prefers-color-scheme:light",
            "prefers-reduced-motion:reduce",
            "pointer:coarse",
            "max-width",
        ] {
            css = without_media(&css, q);
        }
        for theme in [
            r#":root:not([data-theme="light"])"#,
            ":root:not([data-theme=light])",
            r#":root[data-theme="dark"]"#,
            ":root[data-theme=dark]",
            r#"html[data-theme="dark"]"#,
            r#"[data-theme="dark"]"#,
        ] {
            css = css.replace(theme, "");
        }
        css
    };
    let css = format!("{}\n{}", dark(SHEET), dark(CHAT_SHEET));
    let mut wrong = Vec::new();
    for (what, page, classes) in BANDS {
        for p in ["backdrop-filter", "-webkit-backdrop-filter"] {
            let f = part_look(&css, classes, page, &[p]);
            let Some(f) = f else {
                wrong.push(format!("{what}: no {p} in dark mode"));
                continue;
            };
            if blur_px(&f).is_none_or(|b| b < 20.0) {
                wrong.push(format!(
                    "{what}: {p} `{f}` is no longer a blur of 20px or more"
                ));
            }
            if saturations(&f).iter().any(|s| *s > 1.0) {
                wrong.push(format!(
                    "{what}: {p} `{f}` saturates the dark page behind it"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{SHEET}, {CHAT_SHEET} in dark mode:\n{}",
        wrong.join("\n")
    );
}

/// The round 4 readers read right (passes today).
#[test]
fn the_round_4_358_readers_read_right() {
    assert_eq!(saturations("saturate(1.4) blur(32px)"), [1.4]);
    assert_eq!(saturations("blur(8px) saturate(90%)"), [0.9]);
    assert!(saturations("blur(8px)").is_empty());
    assert_eq!(compounds(".a > .b  c"), [".a", ".b", "c"]);
    let css =
        ".field{display:grid;gap:6px} .x .field[hidden]{display:none} .field[hidden]{display:flex}";
    assert_eq!(
        el_cascade(css, PAGE_FIELD_BOX_HIDDEN, &[], "display").as_deref(),
        Some("flex")
    );
    assert_eq!(
        el_cascade(css, PAGE_FIELD_BOX, &[], "display").as_deref(),
        Some("grid")
    );
    let inside = [El {
        tag: "form",
        classes: &["x"],
        attrs: &[],
    }];
    assert_eq!(
        el_cascade(css, PAGE_FIELD_BOX_HIDDEN, &inside, "display").as_deref(),
        Some("none")
    );
    assert_eq!(
        el_cascade(
            "[hidden]{display:none!important}.field{display:grid}",
            PAGE_FIELD_BOX_HIDDEN,
            &[],
            "display"
        )
        .as_deref(),
        Some("none")
    );
    assert!(el_holds(":not(.field)", PAGE_FIELD_BOX) == Some(false));
}

// ---- task 403: the AI button inside the chat field, a voice state that reads as a status -------

/// The narrowest phone task 403 checks (R8).
const NARROW: Units = Units {
    width: 320.0,
    em: 16.0,
};

/// The windows task 403 measures the composer in (R8): desktop, a phone and the narrowest phone,
/// each with a fine and a coarse pointer.
const FIELD_WINDOWS: [(&str, Units, bool); 6] = [
    ("1280px, fine pointer", WIDE, false),
    ("1280px, coarse pointer", WIDE, true),
    ("390px, fine pointer", PHONE, false),
    ("390px, coarse pointer", PHONE, true),
    ("320px, fine pointer", NARROW, false),
    ("320px, coarse pointer", NARROW, true),
];

/// The sheets the composers are drawn with, in `/style.css`'s order (base.css, the controls, the
/// fields, voice.css, chat.css), comments removed, as a window `units` wide sees them: light,
/// motion allowed, no forced colors; the narrow-screen blocks only at 700px and below (all of
/// them, chat.css's 900px too), the coarse-pointer blocks only with a coarse pointer.
fn field_sheet(units: Units, coarse: bool) -> String {
    [
        "base.css",
        "ui/control.css",
        "ui/field.css",
        SHEET,
        CHAT_SHEET,
    ]
    .iter()
    .map(|path| {
        let mut css = uncommented(&source(path));
        for q in [
            "forced-colors",
            "prefers-color-scheme:dark",
            "prefers-reduced-motion:reduce",
        ] {
            css = without_media(&css, q);
        }
        if units.width > 700.0 {
            css = without_media(&css, "max-width");
        }
        if !coarse {
            css = without_media(&css, "pointer:coarse");
        }
        css
    })
    .collect::<Vec<_>>()
    .join("\n")
}

/// An element for [`el_cascade`]; an attribute may carry its value (`data-mode=mic`), a state the
/// element is in is listed with them (`:first-child`, `:has(.chat)`).
const fn node(
    tag: &'static str,
    classes: &'static [&'static str],
    attrs: &'static [&'static str],
) -> El {
    El {
        tag,
        classes,
        attrs,
    }
}

const HTML: El = node("html", &[], &[]);
/// `<html>` on the chat page, where chat.css's `:root:has(.chat)` holds.
const HTML_CHAT: El = node(
    "html",
    &[],
    &[":has(.chat)", ":has([data-voice-page])", ":has(.voice-page)"],
);
const BODY: El = node("body", &[], &[]);
/// `#voice` with the bottom chat open, in text mode (listen off) and in mic mode (listening);
/// `data-mode` is what voice.js says the mode is (task 403's plan).
const VOICE_OPEN: El = node(
    "div",
    &["voice"],
    &["#voice", "data-open", "data-activity=idle", "data-mode=text"],
);
const VOICE_OPEN_MIC: El = node(
    "div",
    &["voice"],
    &["#voice", "data-open", "data-activity=listening", "data-mode=mic"],
);
/// `#voice` on the chat page, in text mode and in mic mode.
const VOICE_PAGE: El = node(
    "div",
    &["voice"],
    &["#voice", "data-page=voice", "data-activity=idle", "data-mode=text"],
);
const VOICE_PAGE_MIC: El = node(
    "div",
    &["voice"],
    &[
        "#voice",
        "data-page=voice",
        "data-activity=listening",
        "data-mode=mic",
    ],
);
const AI_BUTTON: El = node(
    "a",
    &["voice-button"],
    &["#voice-button", "href", "aria-label", "title"],
);
const CHAT_SECTION: El = node("section", &["voice-chat"], &["#voice-chat", "aria-label"]);
const CHAT_CORE: El = node("div", &["voice-core"], &[]);
const CHAT_DOCK: El = node("div", &["voice-dock"], &[]);
/// The bottom chat's field box: its form; in mic mode voice.js marks it `data-mic`.
const CHAT_BOX: El = node(
    "form",
    &["voice-compose"],
    &["data-voice-compose", "method", "action"],
);
const CHAT_BOX_MIC: El = node(
    "form",
    &["voice-compose"],
    &["data-voice-compose", "method", "action", "data-mic"],
);
const CHAT_TEXT: El = node(
    "textarea",
    &["control"],
    &["#voice-text", "rows", "placeholder"],
);
const CHAT_TEXT_MIC: El = node(
    "textarea",
    &["control"],
    &["#voice-text", "rows", "placeholder", "hidden"],
);
/// The chat page's frame round its composer (frame.rs, chat.rs), outermost first after `<body>`.
const PAGE_FRAME: El = node("div", &["page"], &[]);
const PAGE_MAIN: El = node(
    "main",
    &[],
    &[
        "#main",
        "data-live",
        "tabindex",
        ":has(.chat)",
        ":has(.voice-page)",
    ],
);
const PAGE_CHAT: El = node("div", &["chat"], &[]);
const PAGE_SECTION: El = node("section", &["voice-page", "chat-day"], &["data-voice-page"]);
const PAGE_FORM: El = node(
    "form",
    &["voice-page-send", "voice-dock"],
    &["data-voice-page-send", "method", "action"],
);
const PAGE_FORM_MIC: El = node(
    "form",
    &["voice-page-send", "voice-dock"],
    &["data-voice-page-send", "method", "action", "data-mic"],
);
/// The chat page's field box: the textarea's `div.field`, the form's first child; voice.js hides
/// it in mic mode.
const PAGE_BOX: El = node("div", &["field"], &[":first-child"]);
const PAGE_BOX_MIC: El = node("div", &["field"], &[":first-child", "hidden"]);
const PAGE_TEXT: El = node(
    "textarea",
    &["control"],
    &["#text", "name=text", "rows", "required"],
);
/// Mic mode's state word (`mic_parts`).
const STATE_WORD: El = node("span", &["voice-state"], &["data-voice-state", "aria-live"]);

/// One composer as task 403 measures it: `#voice` in its state (after `<html>` and `<body>`), the
/// chain of boxes round the field's box (outermost first, `<html>` included), the field's box, its
/// textarea, and where the state word sits (in the box, or beside it).
struct Composer {
    what: &'static str,
    page: bool,
    voice: Vec<El>,
    outside: Vec<El>,
    field_box: El,
    text: El,
}

impl Composer {
    /// The bottom chat's composer (`page` false) or the chat page's, in text mode or mic mode.
    fn of(page: bool, mic: bool) -> Composer {
        if page {
            Composer {
                what: "the chat page",
                page,
                voice: vec![
                    HTML_CHAT,
                    BODY,
                    if mic { VOICE_PAGE_MIC } else { VOICE_PAGE },
                ],
                outside: vec![
                    HTML_CHAT,
                    BODY,
                    PAGE_FRAME,
                    PAGE_MAIN,
                    PAGE_CHAT,
                    PAGE_SECTION,
                    if mic { PAGE_FORM_MIC } else { PAGE_FORM },
                ],
                field_box: if mic { PAGE_BOX_MIC } else { PAGE_BOX },
                text: PAGE_TEXT,
            }
        } else {
            let voice = if mic { VOICE_OPEN_MIC } else { VOICE_OPEN };
            Composer {
                what: "the bottom chat",
                page,
                voice: vec![HTML, BODY, voice],
                outside: vec![HTML, BODY, voice, CHAT_SECTION, CHAT_CORE, CHAT_DOCK],
                field_box: if mic { CHAT_BOX_MIC } else { CHAT_BOX },
                text: if mic { CHAT_TEXT_MIC } else { CHAT_TEXT },
            }
        }
    }

    /// The chain down to the field's box, the box last.
    fn inside(&self) -> Vec<El> {
        let mut chain = self.outside.clone();
        chain.push(self.field_box);
        chain
    }

    /// What holds the state word: the field's box in the bottom chat (the form), the form beside
    /// the box on the chat page.
    fn state_parents(&self) -> Vec<El> {
        if self.page {
            self.outside.clone()
        } else {
            self.inside()
        }
    }
}

/// [`el_cascade`] over several properties: the value of the best ranked rule (`!important`, then
/// specificity, then the later) that sets any of `properties` on `el`.
fn el_first(css: &str, el: El, ancestors: &[El], properties: &[&str]) -> Option<String> {
    type Rank = (bool, (u32, u32, u32));
    let mut best: Option<(Rank, String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            if !el_picks(&s, el, ancestors) {
                continue;
            }
            for p in properties {
                let Some(v) = value(&d, p) else {
                    continue;
                };
                let key = (v.contains("!important"), rough_specificity(&s));
                if best.as_ref().is_none_or(|(b, _)| key >= *b) {
                    best = Some((key, v.replace("!important", "").trim().to_string()));
                }
            }
        }
    }
    best.map(|(_, v)| v)
}

/// [`el_cascade`] for a side (0 top, 1 right, 2 bottom, 3 left) of `margin` or `padding`, from its
/// long form or its shorthand.
fn el_side_value(css: &str, el: El, ancestors: &[El], property: &str, side: usize) -> Option<String> {
    type Rank = (bool, (u32, u32, u32));
    let mut best: Option<(Rank, String)> = None;
    for (list, d) in rules(css) {
        for s in selectors(&list) {
            if !el_picks(&s, el, ancestors) {
                continue;
            }
            let Some(v) = box_side(&d, property, side) else {
                continue;
            };
            let key = (v.contains("!important"), rough_specificity(&s));
            if best.as_ref().is_none_or(|(b, _)| key >= *b) {
                best = Some((key, v.replace("!important", "").trim().to_string()));
            }
        }
    }
    best.map(|(_, v)| v)
}

/// The custom properties as the last element of `chain` (outermost first) sees them: set on it,
/// else on its nearest ancestor that sets them, else base.css's `:root`.
fn el_vars(css: &str, chain: &[El], narrow: bool) -> impl Fn(&str) -> Option<String> + use<> {
    let base = vars_of("", &[], narrow);
    let css = css.to_string();
    let chain = chain.to_vec();
    move |name: &str| {
        (0..chain.len())
            .rev()
            .find_map(|i| el_cascade(&css, chain[i], &chain[..i], name))
            .or_else(|| base(name))
    }
}

/// The width of `el`'s border in px: the width in the winning `border` or `border-width`; 0 when
/// it is `0` or `none`, or none is set.
fn el_border(
    css: &str,
    el: El,
    ancestors: &[El],
    units: Units,
    vars: &dyn Fn(&str) -> Option<String>,
) -> f64 {
    el_first(css, el, ancestors, &["border", "border-width"])
        .and_then(|b| {
            b.split_whitespace().find_map(|t| match t {
                "0" | "none" => Some(0.0),
                t => length(t, units, vars),
            })
        })
        .unwrap_or(0.0)
}

/// Whether `el` draws a border: some width, in a colour that is not `transparent`.
fn el_draws_border(css: &str, el: El, ancestors: &[El], units: Units) -> bool {
    let vars = vars_of("", &[], units.width < 700.0);
    el_border(css, el, ancestors, units, &vars) > 0.0
        && !el_first(css, el, ancestors, &["border", "border-color"])
            .is_some_and(|c| c.contains("transparent") && !c.contains("color-mix"))
}

/// Whether `el` paints a background (a colour, a mix, an image): not unset, `transparent` or
/// `none`.
fn el_paints(css: &str, el: El, ancestors: &[El]) -> bool {
    el_first(css, el, ancestors, &["background", "background-color"])
        .is_some_and(|v| !matches!(v.as_str(), "transparent" | "none" | "0" | "unset" | "initial"))
}

/// The height of `el`, a `rows=1` textarea sized to its content (`box-sizing:border-box`), with one
/// line: the larger of its `min-height` and its padding, line and border; its font the cascade's,
/// else the body's 15px/1.55 (base.css).
fn el_one_line(
    css: &str,
    el: El,
    ancestors: &[El],
    units: Units,
    vars: &dyn Fn(&str) -> Option<String>,
) -> f64 {
    let px = |v: Option<String>, u: Units| v.and_then(|v| length(&v, u, vars)).unwrap_or(0.0);
    let pad = |side: usize| px(el_side_value(css, el, ancestors, "padding", side), units);
    let border = el_border(css, el, ancestors, units, vars);
    let mut size = 15.0;
    let mut line = "1.55".to_string();
    if let Some(font) = el_cascade(css, el, ancestors, "font")
        && let Some(tok) = font.split_whitespace().find(|t| t.contains('/'))
        && let Some((s, l)) = tok.split_once('/')
    {
        size = px(Some(s.to_string()), units);
        line = l.to_string();
    }
    if let Some(s) = el_cascade(css, el, ancestors, "font-size") {
        size = length(&s, Units { em: 15.0, ..units }, vars).unwrap_or(size);
    }
    if let Some(l) = el_cascade(css, el, ancestors, "line-height") {
        line = l;
    }
    let line = match line.parse::<f64>() {
        Ok(k) => k * size,
        Err(_) if line == "normal" => 1.2 * size,
        Err(_) => length(&line, Units { em: size, ..units }, vars).unwrap_or(1.55 * size),
    };
    let min = px(el_cascade(css, el, ancestors, "min-height"), units);
    (pad(0) + pad(2) + line + 2.0 * border).max(min)
}

/// Where a composer's field box and the AI button are, in px from the window's right and bottom
/// edges.
#[derive(Debug)]
struct FieldPlace {
    /// The box's outer right and bottom edges.
    right: f64,
    bottom: f64,
    /// Its border's width.
    border: f64,
    /// Its height with one line of text: its border and padding round the textarea's one line, or
    /// its own `min-height`.
    line: f64,
    /// Where the text stops: the box's inner edge plus its right padding, the textarea's border and
    /// right padding.
    text_end: f64,
    /// The button's right and bottom edges (`#voice`'s `right` and `bottom`) and its width and
    /// height (`.voice-button`'s).
    button: (f64, f64, f64, f64),
}

/// The geometry of composer `c` in `css` (a [`field_sheet`]) in a window `units` wide. The bottom
/// chat is centred (`--chat-w`), its band at the core's bottom; the chat page's day is chat.css's
/// grid's middle cell (beside the days and the ticks over 900px, alone at 900px and below), its
/// column centred in it at most `max-width` wide, the form sticky at the window's bottom.
fn field_place(css: &str, c: &Composer, units: Units) -> FieldPlace {
    let narrow = units.width < 700.0;
    let w = units.width;
    let len = |chain: &[El], v: Option<String>| -> f64 {
        let vars = el_vars(css, chain, narrow);
        match v.as_deref() {
            None | Some("auto") => 0.0,
            Some(v) => length(v, units, &vars)
                .unwrap_or_else(|| panic!("{}: `{v}` is not a length", c.what)),
        }
    };
    let at = |chain: &[El], properties: &[&str]| {
        let (el, ancestors) = chain.split_last().expect("an element");
        el_first(css, *el, ancestors, properties)
    };
    let side = |chain: &[El], property: &str, s: usize| {
        let (el, ancestors) = chain.split_last().expect("an element");
        len(chain, el_side_value(css, *el, ancestors, property, s))
    };
    let out = &c.outside;
    let (mut right, mut bottom);
    if c.page {
        let html = &out[..1];
        let var = |n: &str| len(html, Some(format!("var({n})")));
        let (days, index) = (var("--chat-days-w"), var("--chat-index-w"));
        let (cell, after) = if w > 900.0 {
            (w - days - index, index)
        } else {
            (w, 0.0)
        };
        let section = &out[..6];
        let max = match at(section, &["max-width"]).as_deref() {
            None | Some("none") => cell,
            Some(m) => len(section, Some(m.to_string())),
        };
        let column = max.min(cell);
        let form = &out[..7];
        right = after
            + (cell - column) / 2.0
            + side(section, "padding", 1)
            + side(form, "margin", 1)
            + side(form, "padding", 1);
        bottom = len(form, at(form, &["bottom"])) + side(form, "margin", 2) + side(form, "padding", 2);
    } else {
        let section = &out[..4];
        let chat_w = len(section, at(section, &["width"]));
        right = (w - chat_w) / 2.0 + side(section, "padding", 1);
        bottom = len(section, at(section, &["bottom"])) + side(section, "padding", 2);
        for k in 5..=out.len() {
            let chain = &out[..k];
            right += side(chain, "margin", 1) + side(chain, "padding", 1);
            bottom += side(chain, "margin", 2) + side(chain, "padding", 2);
        }
    }
    let inside = c.inside();
    right += side(&inside, "margin", 1);
    bottom += side(&inside, "margin", 2);
    let box_vars = el_vars(css, &inside, narrow);
    let border = el_border(css, c.field_box, out, units, &box_vars);
    let mut text_chain = inside.clone();
    text_chain.push(c.text);
    let text_vars = el_vars(css, &text_chain, narrow);
    let text_line = el_one_line(css, c.text, &inside, units, &text_vars);
    let line = (2.0 * border
        + side(&inside, "padding", 0)
        + side(&inside, "padding", 2)
        + text_line)
        .max(len(&inside, at(&inside, &["min-height"])));
    let text_end = right
        + border
        + side(&inside, "padding", 1)
        + el_border(css, c.text, &inside, units, &text_vars)
        + side(&text_chain, "padding", 1);
    let voice = &c.voice[..];
    let mut button = voice.to_vec();
    button.push(AI_BUTTON);
    FieldPlace {
        right,
        bottom,
        border,
        line,
        text_end,
        button: (
            len(voice, at(voice, &["right"])),
            len(voice, at(voice, &["bottom"])),
            len(&button, at(&button, &["width"])),
            len(&button, at(&button, &["height"])),
        ),
    }
}

/// R1 (task 403): in text mode the AI button sits inside the text field's box, at its right end,
/// in the open bottom chat (the box: `form.voice-compose`) and on the chat page (the box: the
/// textarea's `div.field` in `form.voice-page-send`), at 1280px, 390px and 320px with a fine and a
/// coarse pointer (R8). The box draws the field (a border and a background) and the textarea in it
/// draws neither. Measured from the window's right and bottom edges, the button (`#voice`'s
/// `right` and `bottom`, the button's `width` and `height`) lies inside the box's border, its right
/// edge at most 12px in from the box's inner right edge; it fits in the box's one-line height; and
/// the text stops left of the button (the box's and the textarea's right padding and border reach
/// past the button's left edge), so a long line never runs under it. The button's place stays
/// fixed lengths (R53 of 351, `the_open_place_is_fixed`), so it keeps its bottom-right corner as
/// the textarea grows upward. Fails today: the button sits right of the field, outside it, and the
/// textarea draws the field.
#[test]
fn the_ai_button_sits_inside_the_fields_box() {
    let mut wrong = Vec::new();
    for (window, units, coarse) in FIELD_WINDOWS {
        let css = field_sheet(units, coarse);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let at = format!("{window}, {}", c.what);
            let inside = c.inside();
            if !el_draws_border(&css, c.field_box, &c.outside, units) {
                wrong.push(format!("{at}: the field's box draws no border"));
            }
            if !el_paints(&css, c.field_box, &c.outside) {
                wrong.push(format!("{at}: the field's box paints no background"));
            }
            if el_draws_border(&css, c.text, &inside, units) {
                wrong.push(format!(
                    "{at}: the textarea draws a border of its own inside the box"
                ));
            }
            if el_paints(&css, c.text, &inside) {
                wrong.push(format!(
                    "{at}: the textarea paints a background of its own inside the box: {:?}",
                    el_first(&css, c.text, &inside, &["background", "background-color"])
                ));
            }
            let p = field_place(&css, &c, units);
            let (b_right, b_bottom, b_w, b_h) = p.button;
            let in_right = p.right + p.border;
            let in_bottom = p.bottom + p.border;
            if b_right < in_right - 0.5 {
                wrong.push(format!(
                    "{at}: the button's right edge is {b_right}px from the window's right, the box's inside edge {in_right}px: it sticks out of the box ({p:?})"
                ));
            } else if b_right > in_right + 12.0 {
                wrong.push(format!(
                    "{at}: the button's right edge is {}px in from the box's, not at its right end ({p:?})",
                    b_right - in_right
                ));
            }
            if b_bottom < in_bottom - 0.5 {
                wrong.push(format!(
                    "{at}: the button's bottom is {b_bottom}px up, the box's inside bottom {in_bottom}px: it sticks out below ({p:?})"
                ));
            }
            if b_bottom + b_h > p.bottom + p.line - p.border + 0.5 {
                wrong.push(format!(
                    "{at}: the button's top is {}px up, the one-line box's inside top {}px: it sticks out above ({p:?})",
                    b_bottom + b_h,
                    p.bottom + p.line - p.border
                ));
            }
            if p.text_end < b_right + b_w - 0.5 {
                wrong.push(format!(
                    "{at}: the text stops {}px from the window's right, the button's left edge is {}px: a long line runs under it ({p:?})",
                    p.text_end,
                    b_right + b_w
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{SHEET}, {CHAT_SHEET}:\n{}", wrong.join("\n"));
}

/// R1 (task 403; replaces round 4's `the_button_sits_on_the_composers_row`, R34, and round 5's
/// `the_button_is_centred_on_the_input_bar`, R49, which took the textarea for the field and the
/// button for as tall as its line): the AI button is centred on the field's one line, within 1px,
/// in the bottom chat and on the chat page, in every window of R8: its bottom plus half its height
/// is the box's bottom plus half its one-line height. Passes today (the textarea is the field and
/// the button as tall); it holds the centre through the move into the box.
#[test]
fn the_ai_button_is_centred_on_the_fields_one_line() {
    let mut wrong = Vec::new();
    for (window, units, coarse) in FIELD_WINDOWS {
        let css = field_sheet(units, coarse);
        for c in [Composer::of(false, false), Composer::of(true, false)] {
            let p = field_place(&css, &c, units);
            let (_, b_bottom, _, b_h) = p.button;
            let (button, field) = (b_bottom + b_h / 2.0, p.bottom + p.line / 2.0);
            if (button - field).abs() > 1.0 {
                wrong.push(format!(
                    "{window}, {}: the button's centre is {button}px above the window's bottom, the field's one line's {field}px ({p:?})",
                    c.what
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{SHEET}, {CHAT_SHEET}:\n{}", wrong.join("\n"));
}

/// R2 (task 403; replaces the second half of round 4's
/// `at_rest_the_button_looks_like_the_bars_controls`, which kept "the accent fill" off the bar):
/// in the open chat, on the chat page, at Q's pie and in the early restore's open chat the AI
/// button looks like iter's other buttons, as at rest: `.button`'s background, border and corner
/// (`ui/button.css`), a muted icon (`--muted` or `.button`'s colour); no `--accent` fill, border or
/// colour, no `--on-accent`, no circle. In the bottom chat and on the chat page it is about 32px
/// (28 to 34px wide and tall), to fit in a 40px field. Fails today: off the bar it is a round
/// accent disc, 40px in the chat.
#[test]
fn off_the_bar_the_button_is_a_plain_button() {
    let css = look_css();
    let mut wrong = Vec::new();
    for (what, place) in [
        ("the open chat", OPEN),
        ("the chat page", PAGE),
        ("Q's pie", CURSOR),
        ("the early restore's open chat", EARLY),
    ] {
        let get = |p: &[&str]| cascade(&css, "voice-button", place, p);
        let background = get(&["background", "background-color"]);
        if background.as_deref() != Some(button_look("background").as_str()) {
            wrong.push(format!(
                "{what}: background {background:?}, not .button's {}",
                button_look("background")
            ));
        }
        let border = get(&["border"]);
        if border.as_deref() != Some(button_look("border").as_str()) {
            wrong.push(format!(
                "{what}: border {border:?}, not .button's {}",
                button_look("border")
            ));
        }
        let radius = get(&["border-radius"]);
        if radius.as_deref() != Some(button_look("border-radius").as_str()) {
            wrong.push(format!(
                "{what}: border-radius {radius:?}, not .button's {}",
                button_look("border-radius")
            ));
        }
        let colour = get(&["color"]);
        if !colour
            .as_deref()
            .is_some_and(|c| c == "var(--muted)" || c == button_look("color"))
        {
            wrong.push(format!("{what}: colour {colour:?}, not --muted or .button's"));
        }
        for p in ["background", "background-color", "border-color", "color"] {
            if let Some(v) = get(&[p])
                && (v.contains("--accent") || v.contains("--on-accent"))
            {
                wrong.push(format!("{what}: {p}:{v}, an accent button"));
            }
        }
    }
    let css = field_sheet(WIDE, false);
    for c in [Composer::of(false, false), Composer::of(true, false)] {
        let (_, _, w, h) = field_place(&css, &c, WIDE).button;
        if !(28.0..=34.0).contains(&w) || !(28.0..=34.0).contains(&h) {
            wrong.push(format!(
                "{}: the button is {w} x {h}px, not about 32px",
                c.what
            ));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// Whether `selector` names the AI button, its icons or what they draw (task 351's moving lines).
fn names_the_buttons_icons(selector: &str) -> bool {
    selector.contains("voice-icon")
        || selector.contains("voice-button")
        || selector.contains("data-activity")
        || simple_selectors(selector).iter().any(|x| {
            matches!(
                x.as_str(),
                ".wave" | ".stub" | ".w1" | ".w2" | ".w3" | ".w4" | ".w5" | ".w6"
            )
        })
}

/// R3 (task 403; replaces task 351's `each_activity_has_its_own_animation`, R9, and
/// `the_icons_move_only_with_motion`, R28/R39, which asked the icons to move): the button's icons
/// never move, with or without reduced motion: no rule of the sheet that names the button, its
/// icons or an activity sets an `animation` (other than `none`); no rule is left for the wave's
/// lines (`.wave`, `.stub`, `.w1`..`.w6`); and every `@keyframes` left is used by some rule (the
/// wave's, the spokes' and the icon swap's go with them). Fails today: the icons fade in on a swap,
/// the loader's spokes chase and the bars wave.
#[test]
fn the_buttons_icons_never_move() {
    let css = uncommented(&source(SHEET));
    let defined = keyframes(&css);
    let mut used = Vec::new();
    let mut wrong = Vec::new();
    for (list, d) in rules(&css) {
        for s in selectors(&list) {
            let animation = value(&d, "animation").or(value(&d, "animation-name"));
            if let Some(a) = animation {
                used.extend(
                    defined
                        .iter()
                        .filter(|k| a.split([' ', ',']).any(|w| w == k.as_str()))
                        .cloned(),
                );
            }
            if names_the_buttons_icons(&s) && animation.is_some_and(|a| a != "none") {
                wrong.push(format!("`{s}` animates: {}", animation.unwrap_or_default()));
            }
            if simple_selectors(&s).iter().any(|x| {
                matches!(
                    x.as_str(),
                    ".wave" | ".stub" | ".w1" | ".w2" | ".w3" | ".w4" | ".w5" | ".w6"
                )
            }) {
                wrong.push(format!("`{s}`: a rule for the retired wave"));
            }
        }
    }
    for k in &defined {
        if !used.contains(k) {
            wrong.push(format!("@keyframes {k} is used by no rule"));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R5 (task 403): in the open chat, on the chat page and in the early restore's open chat the
/// button hovers like `.button`: hovered, its colour and its border turn `--accent` and its
/// background takes `.button:hover`'s (`ui/button.css`, the usual hover tint), never the accent.
/// Keyboard focus draws task 320's line on the button's own border, there and at rest: a 2px solid
/// `--accent` outline at `outline-offset:-2px` (as `focus_border_tests` asks of the controls).
/// Fails today: in the chat the button is filled accent and the hover changes nothing; the focus
/// ring sits 3px outside.
#[test]
fn the_chat_button_hovers_and_focuses_like_a_button() {
    let css = look_css();
    let hover_fill = rules(&uncommented(&source("ui/button.css")))
        .into_iter()
        .filter(|(l, _)| selectors(l).iter().any(|s| s == ".button:hover"))
        .filter_map(|(_, d)| value(&d, "background").map(str::to_string))
        .next_back()
        .expect("ui/button.css: .button:hover has a background");
    let mut wrong = Vec::new();
    for (what, place) in [
        ("the open chat", OPEN),
        ("the chat page", PAGE),
        ("the early restore's open chat", EARLY),
    ] {
        let hovered = Place {
            hover: true,
            ..place
        };
        let get = |p: &[&str]| cascade(&css, "voice-button", hovered, p);
        let colour = get(&["color"]);
        if !colour.as_deref().is_some_and(|c| c == "var(--accent)") {
            wrong.push(format!("{what}, hovered: colour {colour:?}, not var(--accent)"));
        }
        let border = get(&["border-color", "border"]);
        if !border.as_deref().is_some_and(|b| b.contains("var(--accent)")) {
            wrong.push(format!("{what}, hovered: border {border:?}, not the accent"));
        }
        let fill = get(&["background", "background-color"]);
        if fill.as_deref() != Some(hover_fill.as_str()) {
            wrong.push(format!(
                "{what}, hovered: background {fill:?}, not .button:hover's {hover_fill}"
            ));
        }
    }
    for (what, place) in [
        ("at rest", REST),
        ("the open chat", OPEN),
        ("the chat page", PAGE),
    ] {
        let focused = Place {
            hover: true,
            ..place
        };
        let outline = cascade(&css, "voice-button", focused, &["outline"]);
        if !outline
            .as_deref()
            .is_some_and(|o| o.contains("2px") && o.contains("solid") && o.contains("var(--accent)"))
        {
            wrong.push(format!(
                "{what}, focused: outline {outline:?}, not a 2px solid accent line"
            ));
        }
        let offset = cascade(&css, "voice-button", focused, &["outline-offset"]);
        if offset.as_deref().and_then(px_of) != Some(-2.0) {
            wrong.push(format!(
                "{what}, focused: outline-offset {offset:?}, not -2px (on the button's own border)"
            ));
        }
    }
    assert!(wrong.is_empty(), "{SHEET}:\n{}", wrong.join("\n"));
}

/// R6 (task 403): in mic mode the state reads as a status, not as an input, in the bottom chat
/// and on the chat page, at 1280px and on a touch phone. voice.js marks mic mode (`#voice
/// [data-mode="mic"]`, the composer's form `[data-mic]`) and hides the text field (the textarea in
/// the bottom chat, the field's `div.field` on the chat page). The state word
/// (`.voice-state[data-voice-state]`) has the default cursor (`cursor:default`, not the text
/// I-beam), no border, no background, muted text (`--muted`); the field's box that stays (the
/// bottom chat's form) draws no border and no background and has no text cursor, unless it is not
/// drawn at all. The AI button stays where it is in text mode (its right, bottom, width and
/// height). Fails today: the state word is drawn in a box like the field's (border, frost) with
/// the text cursor.
#[test]
fn in_mic_mode_the_state_reads_as_a_status() {
    let mut wrong = Vec::new();
    for (window, units, coarse) in [("1280px", WIDE, false), ("390px, touch", PHONE, true)] {
        let css = field_sheet(units, coarse);
        for page in [false, true] {
            let (text, mic) = (Composer::of(page, false), Composer::of(page, true));
            let at = format!("{window}, {}, mic mode", mic.what);
            let parents = mic.state_parents();
            let cursor = el_first(&css, STATE_WORD, &parents, &["cursor"]);
            if cursor.as_deref() != Some("default") {
                wrong.push(format!("{at}: the state word's cursor is {cursor:?}, not default"));
            }
            if el_draws_border(&css, STATE_WORD, &parents, units) {
                wrong.push(format!("{at}: the state word draws a border, like a field"));
            }
            if el_paints(&css, STATE_WORD, &parents) {
                wrong.push(format!(
                    "{at}: the state word paints a background, like a field: {:?}",
                    el_first(&css, STATE_WORD, &parents, &["background", "background-color"])
                ));
            }
            let colour = el_first(&css, STATE_WORD, &parents, &["color"]);
            if !colour.as_deref().is_some_and(|c| c.contains("--muted")) {
                wrong.push(format!("{at}: the state word's colour is {colour:?}, not muted"));
            }
            let drawn = el_first(&css, mic.field_box, &mic.outside, &["display"]).as_deref()
                != Some("none");
            if drawn {
                if el_draws_border(&css, mic.field_box, &mic.outside, units) {
                    wrong.push(format!("{at}: the field's box still draws its border"));
                }
                if el_paints(&css, mic.field_box, &mic.outside) {
                    wrong.push(format!("{at}: the field's box still paints its background"));
                }
                let cursor = el_first(&css, mic.field_box, &mic.outside, &["cursor"]);
                if cursor.as_deref() == Some("text") {
                    wrong.push(format!("{at}: the field's box keeps the text cursor"));
                }
            }
            let (t, m) = (
                field_place(&css, &text, units).button,
                field_place(&css, &mic, units).button,
            );
            if [t.0 - m.0, t.1 - m.1, t.2 - m.2, t.3 - m.3]
                .iter()
                .any(|d| d.abs() > 0.5)
            {
                wrong.push(format!(
                    "{at}: the button moves with the mode: text {t:?}, mic {m:?} (right, bottom, width, height)"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{SHEET}, {CHAT_SHEET}:\n{}", wrong.join("\n"));
}

/// The task 403 readers read right (passes today).
#[test]
fn the_task_403_readers_read_right() {
    let mode = node("div", &["voice"], &["data-mode=mic", ":hover"]);
    assert_eq!(el_holds("[data-mode=\"mic\"]", mode), Some(true));
    assert_eq!(el_holds("[data-mode=\"text\"]", mode), Some(false));
    assert_eq!(el_holds("[data-mode]", mode), Some(true));
    assert_eq!(el_holds(".voice:hover", mode), Some(true));
    assert_eq!(el_holds(".voice:focus-visible", mode), Some(false));
    let css = ".a{border:1px solid red;padding:2px 3px}.b .a{border:0;padding-right:9px}\
               .c{background:transparent}.d{background:color-mix(in srgb,var(--x) 88%,transparent)}";
    let a = node("i", &["a"], &[]);
    let b = node("p", &["b"], &[]);
    assert!(el_draws_border(css, a, &[], WIDE));
    assert!(!el_draws_border(css, a, &[b], WIDE));
    assert_eq!(el_side_value(css, a, &[], "padding", 1).as_deref(), Some("3px"));
    assert_eq!(el_side_value(css, a, &[b], "padding", 1).as_deref(), Some("9px"));
    assert!(!el_paints(css, node("i", &["c"], &[]), &[]));
    assert!(el_paints(css, node("i", &["d"], &[]), &[]));
    assert!(!el_paints(css, a, &[]));
    let vars = el_vars(":root{--w:5px}.b{--w:7px}", &[HTML, b, a], false);
    assert_eq!(vars("--w").as_deref(), Some("7px"));
    assert!(names_the_buttons_icons(".voice [data-voice-icon=\"stop\"]"));
    assert!(names_the_buttons_icons(":is(.voice,.voice-slot) .wave.w2"));
    assert!(!names_the_buttons_icons(".voice-dot"));
    let slot = ".voice-slot:not([data-open]) .voice-button:hover{color:a}";
    assert_eq!(
        cascade(slot, "voice-button", HOVER, &["color"]).as_deref(),
        Some("a")
    );
    assert_eq!(
        cascade(slot, "voice-button", Place { hover: true, ..PAGE }, &["color"]),
        None
    );
}
