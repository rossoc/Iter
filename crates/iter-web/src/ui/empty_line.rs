//! "Nothing here", as a quiet line ("No tasks."). `class` adds a variant (`note`: a remark set
//! apart under a table).

use super::kit::*;

#[component]
pub async fn empty_line(#[default] class: &str, child: Child<'_>) -> Result<impl View> {
    let class = if class.is_empty() {
        "empty-line".to_string()
    } else {
        format!("empty-line {class}")
    };
    Ok(view! { <p class=(class)>(child)</p> })
}
