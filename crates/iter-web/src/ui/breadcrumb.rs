//! A trail of crumbs (built in `parts/crumbs.rs`): the page's ancestors, and the page itself
//! only as `Crumb::here` (`aria-current="page"`) when it has no tabs to mark.

use super::kit::*;

pub struct Crumb {
    pub label: String,
    pub href: Option<String>,
    pub current: bool,
}

impl Crumb {
    /// An ancestor, linked.
    pub fn link(label: impl Into<String>, href: impl Into<String>) -> Crumb {
        Crumb {
            label: label.into(),
            href: Some(href.into()),
            current: false,
        }
    }

    /// The current page (no link).
    pub fn here(label: impl Into<String>) -> Crumb {
        Crumb {
            label: label.into(),
            href: None,
            current: true,
        }
    }
}

#[component]
pub async fn breadcrumb(items: &[Crumb]) -> Result<impl View> {
    Ok(view! {
        <nav class="crumbs" aria-label="Breadcrumb">
            <ol class="label">
                for c in items.iter() {
                    <li>
                        if let Some(href) = &c.href {
                            <a href=(href.as_str())>(c.label.as_str())</a>
                        } else {
                            <span if c.current { aria-current="page" }>(c.label.as_str())</span>
                        }
                    </li>
                }
            </ol>
        </nav>
    })
}
