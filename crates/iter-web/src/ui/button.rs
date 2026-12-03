//! `.button` (look in `button.css`) and the "+" add row link.

use super::{all::*, kit::*};

/// The "+" link that adds an entity: first row of a list or table, opens the New pop-up.
#[component]
pub async fn add_link(href: &str, label: &str) -> Result<impl View> {
    Ok(view! {
        <a class="add-link" href=(href)>(icon(PLUS)) (label)</a>
    })
}

/// The add row's POST form, looking like [`add_link`].
#[component]
pub async fn add_post(action: &str, label: &str) -> Result<impl View> {
    Ok(view! {
        <form class="add-form" method="post" action=(action)>
            <button type="submit" class="add-link">(icon(PLUS)) (label)</button>
        </form>
    })
}

/// A button that posts hidden `fields` to `action`; `small` is the row size, `class` a variant.
#[component]
pub async fn post_button(
    #[into] action: String,
    fields: Vec<(&'static str, String)>,
    #[default] small: bool,
    #[default] class: &str,
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <form class=(format!("post-form {class}")) method="post" action=(action.as_str())>
            for (name, value) in fields.iter() {
                <input type="hidden" name=(*name) value=(value.as_str())>
            }
            <button class=(if small { "button small" } else { "button" }) type="submit">(child)</button>
        </form>
    })
}

/// A small icon-only button that posts to `action`, `label` naming it for assistive technology
/// and as a tooltip (a run's start, drop and stop).
#[component]
pub async fn icon_post_button(
    #[into] action: String,
    label: &str,
    svg: &'static str,
) -> Result<impl View> {
    Ok(view! {
        <form class="post-form" method="post" action=(action.as_str())>
            <button class="button small icon-only" type="submit" title=(label) aria-label=(label)>(icon(svg))</button>
        </form>
    })
}
