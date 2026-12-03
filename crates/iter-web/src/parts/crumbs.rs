//! The crumbs of the pages under an organization and/or project: which
//! entity is a crumb, and where it links. A trail names the ancestors only, rooted at the nav
//! page that lists them; never the page's type nor its current tab (design/04 P3).

use crate::prelude::*;
use iter_core::{
    db::Table,
    models::{Organization, Project},
};

fn org_crumb(org: &Organization) -> Crumb {
    Crumb::link(org.name.as_str(), org_url(org.id()))
}

/// Projects, then the organization and the project above the page: a page of a task sits under
/// the project's Tasks tab. A page deeper down pushes its own ancestors after these.
pub fn trail(org: &Option<Organization>, project: Option<&Project>) -> Vec<Crumb> {
    let mut crumbs = vec![Crumb::link("Projects", PROJECTS)];
    crumbs.extend(org.iter().map(org_crumb));
    if let Some(p) = project {
        crumbs.push(Crumb::link(p.name.as_str(), project_tasks_url(p.id())));
    }
    crumbs
}

pub fn boards_crumb() -> Crumb {
    Crumb::link("Boards", BOARDS)
}

pub fn agents_crumb() -> Crumb {
    Crumb::link("Agents", agents_url())
}

/// The Instructions list a page of one instruction sits under: the site's or a project's.
pub fn instructions_crumb(href: impl Into<String>) -> Crumb {
    Crumb::link("Instructions", href)
}

/// The Notes tab of the page at `base` (a task, a project, an organization).
pub fn notes_crumb(base: &str) -> Crumb {
    Crumb::link("Notes", notes_tab_url(base))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(crumbs: &[Crumb]) -> Vec<(&str, Option<&str>, bool)> {
        crumbs
            .iter()
            .map(|c| (c.label.as_str(), c.href.as_deref(), c.current))
            .collect()
    }

    #[test]
    fn a_trail_runs_from_projects_to_the_parent() {
        let project = Project {
            id: Some(4),
            name: "app".into(),
            ..Project::default()
        };
        assert_eq!(
            labels(&trail(&None, Some(&project))),
            [
                ("Projects", Some("/projects"), false),
                ("app", Some("/project/4?tab=tasks&q=is%3Aopen"), false),
            ]
        );
        let org = Some(Organization {
            id: Some(2),
            name: "acme".into(),
            ..Organization::default()
        });
        assert_eq!(
            labels(&trail(&org, None)),
            [
                ("Projects", Some("/projects"), false),
                ("acme", Some("/org/2"), false)
            ]
        );
    }
}
