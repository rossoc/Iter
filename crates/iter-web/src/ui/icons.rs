//! Inline SVG icons: Lucide (ISC, https://lucide.dev/license), except `HALF`.
//! Stroke, size and color come from `.i` in `base.css`.

use topcoat::view::Unescaped;

pub const KANBAN: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 3v14"/><path d="M12 3v8"/><path d="M19 3v18"/></svg>"#;
pub const FOLDER: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
pub const ARROW: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 7h10v10"/><path d="M7 17 17 7"/></svg>"#;
pub const MARK: &str = r#"<svg class="i mark" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/></svg>"#;
pub const CHECK: &str =
    r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>"#;
pub const MINUS: &str =
    r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14"/></svg>"#;
pub const CIRCLE: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9"/></svg>"#;
pub const HALF: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor"/></svg>"#;
pub const CIRCLE_CHECK: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10"/><path d="m16 9-5.5 5.5L8 12"/></svg>"#;
pub const MESSAGE: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/></svg>"#;
pub const COPY: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>"#;
pub const CLIPBOARD_CHECK: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect width="8" height="4" x="8" y="2" rx="1" ry="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><path d="m9 14 2 2 4-4"/></svg>"#;
pub const SHARE: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><path d="m8.59 13.51 6.83 3.98"/><path d="m15.41 6.51-6.82 3.98"/></svg>"#;
pub const PUSH: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 13v8"/><path d="M4 14.899A7 7 0 1 1 15.71 8h1.79a4.5 4.5 0 0 1 2.5 8.242"/><path d="m8 17 4-4 4 4"/></svg>"#;
pub const X: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;
pub const PLUS: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#;

pub const BOT: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="8" r="5"/><path d="M20 21a8 8 0 0 0-16 0"/></svg>"#;
pub const PLAY: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M6 4v16a1 1 0 0 0 1.5.86l13-8a1 1 0 0 0 0-1.72l-13-8A1 1 0 0 0 6 4z" fill="currentColor"/></svg>"#;
pub const STOP: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect width="14" height="14" x="5" y="5" rx="2" fill="currentColor"/></svg>"#;

pub const BUILDING: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 22V4a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v18Z"/><path d="M6 12H4a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h2"/><path d="M18 9h2a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-2"/><path d="M10 6h4"/><path d="M10 10h4"/><path d="M10 14h4"/><path d="M10 18h4"/></svg>"#;
pub const SQUARE_CHECK: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 10.5V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h12.5"/><path d="m9 11 3 3L22 4"/></svg>"#;
pub const FILE_TEXT: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>"#;
pub const SEARCH: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#;

pub const CALENDAR: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M8 2v4"/><path d="M16 2v4"/><rect width="18" height="18" x="3" y="4" rx="2"/><path d="M3 10h18"/></svg>"#;

pub const SLIDERS: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M10 5H3"/><path d="M12 19H3"/><path d="M14 3v4"/><path d="M16 17v4"/><path d="M21 12h-9"/><path d="M21 19h-5"/><path d="M21 5h-7"/><path d="M8 10v4"/><path d="M8 12H3"/></svg>"#;

pub const CHEVRON_LEFT: &str =
    r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m15 18-6-6 6-6"/></svg>"#;
pub const CHEVRON_RIGHT: &str =
    r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m9 18 6-6-6-6"/></svg>"#;

pub const PANEL_RIGHT: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/></svg>"#;

pub fn icon(svg: &'static str) -> Unescaped<&'static str> {
    Unescaped::new_unchecked(svg)
}

/// `draggable="false"`: it is the voice button's icon, and a native drag of it would take the
/// press that picks a dot of the pie.
pub const MIC: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="13" rx="3"/></svg>"#;
/// 347's AI button icon, replaced by the state icons below (task 351); kept so `voice_tests`
/// can check (reading this file as text) that the button no longer shows it.
#[allow(dead_code)]
pub const SPARKLES: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/></svg>"#;
pub const SEND: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z"/><path d="m21.854 2.147-10.94 10.939"/></svg>"#;

// ---- task 351: the AI button's icons by role (sketch `icons`, lucide-static 1.84.0) ------------
//
// The button's icons carry `draggable="false"` as [`MIC`]; their moving parts carry a class (Lucide
// orders paths alphabetically, so `nth-child` cannot find them): `wave w1`..`w6` by x position,
// left to right, on both `audio-lines` and `mic-audio-lines` (not `bar`: that is the site's top
// bar), and `stub` on the mic's two short lines. `PAUSE` is round 4's smaller pair of bars (sketch
// `icons`). A role is an alias, so the icon review swaps an icon in one line.

pub const MESSAGE_CIRCLE: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719"/></svg>"#;
pub const MESSAGE_CIRCLE_MORE: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719"/><path d="M8 12h.01"/><path d="M12 12h.01"/><path d="M16 12h.01"/></svg>"#;
pub const LOADER: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M12 2v4"/><path d="m16.2 7.8 2.9-2.9"/><path d="M18 12h4"/><path d="m16.2 16.2 2.9 2.9"/><path d="M12 18v4"/><path d="m4.9 19.1 2.9-2.9"/><path d="M2 12h4"/><path d="m4.9 4.9 2.9 2.9"/></svg>"#;
pub const AUDIO_LINES: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path class="wave w1" d="M2 10v3"/><path class="wave w2" d="M6 6v11"/><path class="wave w3" d="M10 3v18"/><path class="wave w4" d="M14 8v7"/><path class="wave w5" d="M18 5v13"/><path class="wave w6" d="M22 10v3"/></svg>"#;
pub const MIC_AUDIO_LINES: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path class="wave w1" d="M2 10v3"/><path class="wave w2" d="M6 6v11"/><path class="wave w3 stub" d="M10 3v2.341"/><path class="wave w4 stub" d="M14 5v.341"/><path class="wave w5" d="M18 5v13"/><path class="wave w6" d="M22 10v3"/><path d="M12 17v4"/><path d="M9 21h6"/><rect width="4" height="8" x="10" y="9" rx="2"/></svg>"#;
pub const PAUSE: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><rect x="7" y="6.5" width="2.5" height="11" rx="1" fill="currentColor"/><rect x="14.5" y="6.5" width="2.5" height="11" rx="1" fill="currentColor"/></svg>"#;
pub const MAXIMIZE_2: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true" draggable="false"><path d="M15 3h6v6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/><path d="M9 21H3v-6"/></svg>"#;
pub const USERS: &str = r#"<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><path d="M16 3.128a4 4 0 0 1 0 7.744"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><circle cx="9" cy="7" r="4"/></svg>"#;

/// The AI button at rest, or with nothing going on.
pub const ICON_IDLE: &str = MESSAGE_CIRCLE;
/// A reply is being thought: the spokes chase round.
pub const ICON_THINKING: &str = LOADER;
/// The agent speaks: its bars move.
pub const ICON_TALKING: &str = AUDIO_LINES;
/// Talking or listening, hovered or focused: a click pauses the loop.
pub const ICON_PAUSE: &str = PAUSE;
/// Paused: a click resumes.
pub const ICON_PLAY: &str = PLAY;
/// The mic is open: its level lines move.
pub const ICON_LISTENING: &str = MIC_AUDIO_LINES;
/// The composer holds a draft: a click sends it.
pub const ICON_SEND: &str = SEND;
/// The open chat's link to the full chat page.
pub const ICON_MAXIMIZE: &str = MAXIMIZE_2;
/// The open chat's close.
pub const ICON_CLOSE: &str = X;
/// The nav's Agents.
pub const ICON_AGENTS: &str = USERS;
/// The pie's dots.
pub const ICON_DOT_CHAT: &str = MESSAGE_CIRCLE_MORE;
pub const ICON_DOT_TALK: &str = MIC;
pub const ICON_DOT_OPEN: &str = MAXIMIZE_2;
