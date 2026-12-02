//! The page's title block: a kicker above the `h1`. It carries no actions: changing the entity
//! is its Settings tab, adding to a list the list's first row (design/04 P4).

use super::{all::*, kit::*};

#[derive(Default)]
pub enum Kicker<'a> {
    #[default]
    None,
    Crumbs(&'a [Crumb]),
}

#[component]
pub async fn page_header(title: &str, #[default] kicker: Kicker<'_>) -> Result<impl View> {
    Ok(view! {
        <div class="head">
            <div>
                match kicker {
                    Kicker::Crumbs(items) => breadcrumb(items: items),
                    Kicker::None => "",
                }
                <h1>(title)</h1>
            </div>
        </div>
    })
}

#[component]
pub async fn lede(child: Child<'_>) -> Result<impl View> {
    Ok(view! { <p class="lede">(child)</p> })
}
