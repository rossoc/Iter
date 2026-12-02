//! A titled block of the Info body: a small-caps heading over its content.

use super::{all::*, kit::*};

/// `id` is the heading's unique id; `count` adds a badge, `noun` is what a screen reader hears after it.
#[component]
pub async fn labelled_section(
    id: &str,
    label: &str,
    #[default] count: Option<usize>,
    #[default] noun: &str,
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <section class="labelled" aria-labelledby=(id)>
            <h2 id=(id) class="label">
                (label)
                if let Some(n) = count {
                    count_badge(n: n, noun: noun)
                }
            </h2>
            (child)
        </section>
    })
}

/// A labelled value in mono (a path).
#[component]
pub async fn mono_value(id: &str, label: &str, value: &str) -> Result<impl View> {
    Ok(view! {
        labelled_section(id: id, label: label,
            <p class="value mono"><bdi>(value)</bdi></p>
        )
    })
}

/// A labelled list of values in mono (commands, tool names), one per line.
#[component]
pub async fn mono_list(id: &str, label: &str, values: &[String]) -> Result<impl View> {
    Ok(view! {
        labelled_section(id: id, label: label,
            <ul class="values">
                for value in values.iter() {
                    <li class="value mono"><bdi>(value.as_str())</bdi></li>
                }
            </ul>
        )
    })
}
