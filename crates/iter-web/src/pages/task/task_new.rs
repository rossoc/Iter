//! New task: the pop-up over a Tasks tab (`?new=task`, `ui/modal.rs`) and its write, `POST /task/new`.

use crate::{
    forms::{TaskForm, edit::create_to},
    load::project_of,
    pages::{
        org::org::{load as load_org, screen as org_screen},
        project::project::{load as load_project, screen as project_screen},
    },
    parts::all::*,
    prelude::*,
};
use iter_core::{db::Table, front::query::DEFAULT};
use serde::Deserialize;

/// What the pop-up asks (design/04 P6); the rest is the project's template (the config's
/// status, the project's branch prefix) and is changed on the task's Settings tab.
#[derive(Deserialize)]
pub(super) struct NewTask {
    project: String,
    org: Option<String>,
    q: Option<String>,
    name: String,
    #[serde(default)]
    description: String,
}

impl NewTask {
    /// Built from ids, never from text the request carries (besides the search).
    fn home(&self, project: i64) -> TaskHome {
        match self.org.as_deref().and_then(|o| o.trim().parse().ok()) {
            Some(org) => TaskHome::Org(org),
            None => TaskHome::Project(project),
        }
    }
}

#[page("/project/{id}/task/new")]
pub(super) async fn old_form(cx: &Cx) -> Result<()> {
    let id = path_id(cx)?;
    Err(see_other(TaskHome::Project(id).open_url(Some(DEFAULT))).into())
}

#[page(POST "/task/new")]
pub(super) async fn save(Form(new): Form<NewTask>) -> Result<impl View> {
    let id: i64 = new
        .project
        .trim()
        .parse()
        .map_err(|_| bad_request("Unknown project."))?;
    let home = new.home(id);
    let NewTask {
        project: chosen,
        q,
        name,
        description,
        ..
    } = new;
    let db = fresh_db()?;
    let project = project_of(&db, id)?;
    let start = template(&project);
    let typed = TaskForm {
        name,
        description,
        ..TaskForm::of(&start, "")
    };
    let refused = create_to(
        &typed,
        |_| Ok((start, ())),
        |_, ()| Ok(()),
        |_| home.list_url(q.as_deref()),
    )?;
    let now = now();
    let (org_page, project_page) = match home {
        TaskHome::Org(org) => (
            Some(load_org(
                &db,
                org,
                Section::Tasks,
                None,
                None,
                q.as_deref(),
                now,
            )?),
            None,
        ),
        TaskHome::Project(_) => (
            None,
            Some(load_project(&db, id, Section::Tasks, q.as_deref())?),
        ),
    };
    let blank = match &org_page {
        Some(page) => TaskCreate::in_org(page.org.id(), &page.projects, q.as_deref()),
        None => Some(TaskCreate::in_project(&project, q.as_deref())),
    }
    .ok_or_else(|| bad_request("Unknown project."))?;
    let create = TaskCreate {
        project: chosen,
        values: typed,
        error: Some(refused.error),
        ..blank
    };
    Ok(view! {
        if let Some(page) = &org_page {
            org_screen(page: page, section: Section::Tasks, today: now.date(), q: q.as_deref(), task_create: Some(&create))
        } else if let Some(page) = &project_page {
            project_screen(project: &page.parents.project, org: &page.parents.org, tasks: &page.tasks, states: &page.states, task_count: page.task_count, section: Section::Tasks, q: q.as_deref(), task_create: Some(&create))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(org: Option<&str>) -> NewTask {
        NewTask {
            project: "4".into(),
            org: org.map(String::from),
            q: None,
            name: "Fix it".into(),
            description: String::new(),
        }
    }

    #[test]
    fn a_new_task_lands_on_the_list_it_came_from() {
        assert_eq!(new(None).home(4).list_url(None), "/project/4?tab=tasks");
        assert_eq!(new(Some("3")).home(4).list_url(None), "/org/3?tab=tasks");
        assert_eq!(
            TaskHome::Org(3).list_url(Some("is:done")),
            "/org/3?tab=tasks&q=is%3Adone"
        );
        // an org that is not a number is not followed
        assert_eq!(new(Some("x/../")).home(4), TaskHome::Project(4));
    }
}
