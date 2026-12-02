//! The projects page (`/projects`, a nav entry): a grid of the organizations with their projects,
//! the projects of none in a "No organization" card. It was the home page before the chat (#358).

use crate::{
    load::{Grouped, grouped},
    parts::all::*,
    prelude::*,
};
use iter_core::{
    db::Table,
    models::{Organization, Project},
};

#[page("/projects")]
pub(super) async fn projects_page() -> Result<impl View> {
    let Grouped { groups, loose } = grouped::<Organization>(&*fresh_db()?)?;
    Ok(view! { overview(orgs: &groups, loose: &loose) })
}

#[component]
async fn org_card(org: Option<&Organization>, projects: &[Project]) -> Result<impl View> {
    let items = project_items(projects);
    Ok(view! {
        group_card(
            title: org.map_or("No organization", |o| o.name.as_str()),
            href: org.map(|o| org_url(o.id())),
            note: org.map_or("", |o| first_line(&o.description)),
            items: &items,
            none: NO_PROJECTS
        )
    })
}

#[component]
async fn overview(orgs: &[(Organization, Vec<Project>)], loose: &[Project]) -> Result<impl View> {
    let empty = orgs.is_empty() && loose.is_empty();
    Ok(view! {
        frame(
            title: &["Projects"],
            current: PROJECTS,
            page_header(title: "Projects", kicker: Kicker::Eyebrow("By organization"))
            lede("Select an organization or a project.")
            if empty {
                empty_state(
                    svg: FOLDER,
                    "No projects yet. Create one with "<code>"iter init"</code>" or "<code>"iter new <path>"</code>"."
                )
            } else {
                card_grid(
                    for (org, projects) in orgs.iter() {
                        org_card(org: Some(org), projects: projects)
                    }
                    if !loose.is_empty() {
                        org_card(org: None, projects: loose)
                    }
                )
            }
        )
    })
}
