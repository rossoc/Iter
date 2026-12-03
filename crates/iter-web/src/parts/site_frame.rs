//! The frame of a page with the site footer: what every page renders. `ui::frame` writes the
//! document but takes the footer as a slot, since the footer reads the database and no `ui`
//! component does (the layer order in `lib.rs`).

use crate::{parts::footer::site_footer_for, prelude::*};

/// [`frame`] with the same parameters, plus the site footer unless `chat_page`: the chat's
/// composer is the page's end (tasks 351, 358).
#[component]
pub async fn site_frame(
    title: &[&str],
    #[default] error: Option<&FormError>,
    #[default] said: &str,
    #[default] current: &str,
    #[default] dialog: Option<Child<'_>>,
    #[default] chat_page: bool,
    child: Child<'_>,
) -> Result<impl View> {
    let footer = (!chat_page).then(|| Child::new(view! { site_footer_for() }));
    Ok(view! {
        frame(
            title: title,
            error: error,
            said: said,
            current: current,
            dialog: dialog,
            chat_page: chat_page,
            footer: footer,
            (child)
        )
    })
}
