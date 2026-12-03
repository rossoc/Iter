//! The skeleton of every edit and create page: frame, header, form with error box, Name and Description, Save / Cancel.

use crate::{
    parts::{form_groups::*, site_frame::site_frame},
    prelude::*,
};

fn heading(kind: &str, subject: &str, creating: bool) -> (String, [String; 2]) {
    if creating {
        let title = format!("New {kind}");
        (title.clone(), [title, subject.to_string()])
    } else {
        (
            format!("Edit {subject}"),
            [format!("Edit {kind}"), subject.to_string()],
        )
    }
}

/// A component only so the two parts can borrow from its parameters (`site_frame` takes `&str`s).
#[component]
async fn titled(
    head: &str,
    subject: &str,
    error: Option<&FormError>,
    current: &str,
    child: Child<'_>,
) -> Result<impl View> {
    let parts = [head, subject];
    Ok(view! {
        site_frame(title: &parts, error: error, current: current, (child))
    })
}

#[component]
pub async fn edit_page(
    kind: &str,
    subject: &str,
    name: &str,
    description: &str,
    crumbs: &[Crumb],
    #[into] action: String,
    #[into] cancel: String,
    #[default] error: Option<&FormError>,
    #[default] creating: bool,
    #[default("Save")] submit_label: &str,
    #[default] current: &str,
    #[default] sections: Option<&[Tab]>,
    child: Child<'_>,
) -> Result<impl View> {
    let (mut title, mut parts) = heading(kind, subject, creating);
    // an edit with the page's tab row is the page's Settings tab: its name is the title
    if let (Some(_), false) = (sections, creating) {
        title = subject.to_string();
        parts = ["Settings".to_string(), subject.to_string()];
    }
    Ok(view! {
        titled(
            head: &parts[0],
            subject: &parts[1],
            error: error,
            current: current,
            page_header(title: &title, kicker: Kicker::Crumbs(crumbs))
            if let Some(items) = sections {
                tabs(label: "Sections", items: items)
            }
            form_shell(action: action, error: error, cancel: Some(cancel.as_str()), submit_label: submit_label,
                name_and_description(name: name, description: description, error: error)
                (child)
            )
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heading_says_edit_or_new() {
        let (title, parts) = heading("project", "app", false);
        assert_eq!(title, "Edit app");
        assert_eq!(parts, ["Edit project", "app"]);
        let (title, parts) = heading("task", "app", true);
        assert_eq!(title, "New task");
        assert_eq!(parts, ["New task", "app"]);
    }
}
