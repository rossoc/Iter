//! The frame: the document of every page (head, top bar, centered main pane, footer).

use super::{all::*, kit::*};

/// The main nav `(label, href, icon)`; hrefs equal `url::PROJECTS`/`BOARDS`/`SETTINGS` (tested
/// in `url.rs`). The brand links to `/`, the chat.
pub const NAV: [(&str, &str, &str); 5] = [
    ("Projects", "/projects", FOLDER),
    ("Boards", "/boards", KANBAN),
    ("Agents", "/agents", ICON_AGENTS),
    ("Instructions", "/instructions", FILE_TEXT),
    ("Settings", "/settings", SLIDERS),
];

/// The document title, most specific part first; `error` prefixes "Error: " so a screen reader announces the failure.
pub(super) fn document_title(parts: &[&str], error: bool) -> String {
    let mut title = String::new();
    if error {
        title.push_str("Error: ");
    }
    for part in parts {
        title.push_str(part);
        title.push_str(" - ");
    }
    title.push_str("iter");
    title
}

/// The whole document of a page: doctype, `<html lang>`, the `<head>` (charset, viewport,
/// favicon, stylesheet and the `<title>`), the body and `footer`, written last in it. The frame writes it, not
/// a topcoat layout: topcoat 0.9 has no head slot and a layout renders before the page knows its
/// title, so a layout could only put the title in the body (a11y F7, task 440).
/// `title` parts feed [`document_title`]. `error` is the
/// form's refusal: it prefixes the title and is raised as a toast too (`toast.rs`).
/// `said` is a success the page hands to the toasts (a board move): no banner in the page.
/// `current` is the nav `href` that gets `aria-current`. `dialog` is a pop-up
/// (`modal.rs`): the rest becomes `inert` and `modal.js` is loaded for Esc and the focus trap.
/// `<main>` is a live region (`data-live`): `live.js` swaps it for a fresh copy of the page when
/// the data behind it changes (`GET /live`). The AI button (`voice.rs`) sits outside it, with the
/// bottom chat unless `chat_page` (the chat, `/` and `/chat/{day}`, is the chat itself).
/// `footer` is a slot: the site footer reads the database, which no `ui` component does, so the
/// pages pass it through `parts::site_frame` (none on the chat page, tasks 351, 358).
#[component]
pub async fn frame(
    title: &[&str],
    #[default] error: Option<&FormError>,
    #[default] said: &str,
    #[default] current: &str,
    #[default] dialog: Option<Child<'_>>,
    #[default] chat_page: bool,
    #[default] footer: Option<Child<'_>>,
    child: Child<'_>,
) -> Result<impl View> {
    let covered = dialog.is_some();
    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
        <head>
            <meta charset="utf-8">
            <meta name="viewport" content="width=device-width, initial-scale=1">
            <link rel="icon" href=(asset::FAVICON_ICO) sizes="16x16 32x32 48x48">
            <link rel="stylesheet" href=(asset::STYLE_CSS)>
            <title>(document_title(title, error.is_some()))</title>
        </head>
        <body>
        <script src=(asset::SEARCH_JS)></script>
        <script src=(asset::VOICE_EARLY_JS)></script>
        <script src=(asset::COMBOBOX_JS) defer=""></script>
        <script src=(asset::PATH_PICK_JS) defer=""></script>
        <script src=(asset::NOTICE_JS) defer=""></script>
        <script src=(asset::LIVE_JS) defer=""></script>
        <script src=(asset::STICKY_JS) defer=""></script>
        <div class="page">
            <a class="skip" href="#main" if covered { inert="" }>"Skip to content"</a>
            <header class="bar" if covered { inert="" }>
                <a class="brand" href="/">(icon(MARK)) "iter"</a>
                <nav class="pills" aria-label="Main">
                    for (label, href, svg) in NAV.iter() {
                        <a href=(*href) if *href == current { aria-current="true" }>(icon(svg)) (*label)</a>
                    }
                </nav>
                search_button()
                // the AI button's place in the bar's row while the chat is closed (voice.js puts it
                // here; it keeps its width while the button is in the chat, so Search never moves)
                <span class="voice-slot" data-voice-slot=""></span>
            </header>
            <main id="main" tabindex="-1" data-live="" if covered { inert="" }>(child)</main>
            palette()
            voice(covered: covered, chat: !chat_page)
            toasts(error: error, say: said)
            if let Some(dialog) = dialog {
                (dialog)
            }
            if covered {
                <script src=(asset::MODAL_JS) defer=""></script>
            }
        </div>
        if let Some(footer) = footer {
            (footer)
        }
        </body>
        </html>
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_ends_with_the_app() {
        assert_eq!(document_title(&[], false), "iter");
        assert_eq!(document_title(&["Acme"], false), "Acme - iter");
        assert_eq!(
            document_title(&["Edit organization", "Acme"], true),
            "Error: Edit organization - Acme - iter"
        );
    }
}
