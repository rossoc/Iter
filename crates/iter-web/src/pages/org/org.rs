//! The organization page (`/org/{id}`): route, loading and view of the tabs; the Report tab is `pages/org/org_report.rs`.

use crate::{
    assets::{Asset, serve},
    load::states_of,
    pages::org::{
        org_report::{
            self, Report, report_url, report_view, share_dialog as share_dialog_of, tab_url,
        },
        share_dialog::{Outcome, ShareDialog, preview_modal, recorded, share_modal},
    },
    parts::all::*,
    prelude::*,
};
use chrono::{NaiveDate, NaiveDateTime};
use iter_core::{
    db::{Db, Table},
    front::query::TaskQuery,
    models::{Configured, Organization, Project, Task, TaskState},
};
use std::collections::HashMap;

pub(super) fn assets(builder: RouterBuilder) -> RouterBuilder {
    serve(builder, &[(asset::ORG_JS, &ORG_JS)])
}

static ORG_JS: Asset = Asset::js(include_str!("org.js"));

pub struct Loaded {
    pub org: Organization,
    pub projects: Vec<Project>,
    pub tasks: Vec<(String, Task)>,
    /// What each of `tasks` is doing now.
    pub states: HashMap<i64, TaskState>,
    pub task_count: usize,
    pub notes: NotesTab,
    pub report: Option<Report>,
}

pub fn load(
    db: &Db,
    id: i64,
    section: Section,
    from: Option<&str>,
    to: Option<&str>,
    q: Option<&str>,
    now: NaiveDateTime,
) -> Result<Loaded> {
    let org = db.get::<Organization>(id)?.ok_or_not_found()?;
    let projects = db.projects_in::<Organization>(id)?;
    // only the Tasks tab lists (and filters) tasks; the badge is the total, the rows the ones
    // the search lets by: its status and tag terms in SQL, the rest here
    let (tasks, task_count) = match section {
        Section::Tasks => {
            let query = TaskQuery::of(q);
            let (rows, total) =
                db.tasks_matching_counted::<Organization>(id, &query.list_filter())?;
            (query.keep(rows), total)
        }
        _ => (Vec::new(), db.count_tasks_in::<Organization>(id)?),
    };
    let states = states_of(db, tasks.iter().map(|(_, t)| t))?;
    let report = match section {
        Section::Report => Some(org_report::load(db, &projects, from, to, now)?),
        _ => None,
    };
    let notes = NotesTab::load(iter_core::notes::org_dir(&org), section == Section::Notes);
    Ok(Loaded {
        org,
        projects,
        tasks,
        states,
        task_count,
        notes,
        report,
    })
}

#[page("/org/{id}")]
pub(super) async fn show(cx: &Cx) -> Result<impl View> {
    let id = path_id(cx)?;
    let query = query_params::<TabQuery>(cx)?;
    // an organization has no Wiki tab (its wiki is read with `iter wiki -o`)
    let section = match Section::of(query.tab.as_deref()) {
        Section::Wiki => Section::Tasks,
        other => other,
    };
    let q = landing_query(query.tab.as_deref(), query.q.as_deref());
    let now = now();
    let db = fresh_db()?;
    let recorded = match (section, query.pushed.as_deref()) {
        (Section::Report, Some(hash)) => recorded(&db, id, hash)?,
        _ => None,
    };
    let page = load(
        &db,
        id,
        section,
        query.from.as_deref(),
        query.to.as_deref(),
        q,
        now,
    )?;
    let task_create = match (section, query.new.as_deref()) {
        (Section::Tasks, Some(NEW_TASK)) => TaskCreate::in_org(id, &page.projects, q),
        _ => None,
    };
    let project_create = match (section, query.new.as_deref()) {
        (Section::Projects, Some(NEW_PROJECT)) => {
            Some(Home::Org(id).create(query.name.as_deref(), query.base_path.as_deref())?)
        }
        _ => None,
    };
    let share_dialog = match (section, query.share.as_deref(), &page.report) {
        (Section::Report, Some(_), Some(report)) if !report.projects.is_empty() => {
            let base = org_url(id);
            let close = report_url(&base, &report.range);
            Some(share_dialog_of(&page.org, &base, report, close))
        }
        _ => None,
    };
    Ok(view! {
        screen(page: &page, section: section, today: now.date(), q: q, task_create: task_create.as_ref(), project_create: project_create.as_ref(), share_dialog: share_dialog.as_ref(), share: recorded.as_ref())
    })
}

#[component]
async fn info(org: &Organization) -> Result<impl View> {
    Ok(view! {
        info_columns(
            <div>
                prose_text(text: &org.description)
                if !org.notes_path.is_empty() {
                    mono_value(id: "notes-path-title", label: "Notes path", value: &org.notes_path)
                }
            </div>
            settings_panel(s: org.settings())
        )
    })
}

#[component]
async fn projects_tab(
    org: &Organization,
    projects: &[Project],
    q: Option<&str>,
    add: String,
) -> Result<impl View> {
    let search = project_search_in(org_url(org.id()), "projects", q);
    Ok(view! {
        projects_section(projects: projects, empty: NO_PROJECTS, search: Some(search), add: Some(add), titled: false)
    })
}

#[component]
pub async fn screen(
    page: &Loaded,
    section: Section,
    today: NaiveDate,
    #[default] q: Option<&str>,
    #[default] task_create: Option<&TaskCreate>,
    #[default] project_create: Option<&ProjectCreate>,
    #[default] share: Option<&Outcome>,
    #[default] share_dialog: Option<&ShareDialog>,
) -> Result<impl View> {
    let Loaded {
        org,
        projects,
        tasks,
        states,
        task_count,
        notes,
        report,
    } = page;
    let base = org_url(org.id());
    let items = org_tabs(
        &base,
        section,
        projects.len(),
        *task_count,
        notes,
        tab_url(&base, today),
    );
    let parts = [section.title("Organization"), org.name.as_str()];
    let crumbs = trail(&None, None);
    let rows = group_rows(tasks, states);
    // the first row of Tasks opens New task, when there is a project to put it in
    let add_task = (!projects.is_empty()).then(|| TaskHome::Org(org.id()).open_url(q));
    let add_project = Home::Org(org.id()).open_url();
    // a push preview is a pop-up too; closing it goes back to the report
    let preview = match (share, report) {
        (Some(Outcome::Preview(p)), Some(r)) => {
            Some((p.as_ref(), base.clone(), report_url(&base, &r.range)))
        }
        _ => None,
    };
    let dialog = match (task_create, project_create, share_dialog, preview) {
        (Some(create), ..) => Some(Child::new(view! { task_modal(create: create) })),
        (None, Some(create), ..) => Some(Child::new(view! { project_modal(create: create) })),
        (None, None, Some(dialog), _) => Some(Child::new(view! { share_modal(dialog: dialog) })),
        (None, None, None, Some((p, base, close))) => Some(Child::new(
            view! { preview_modal(base: base, p: p, close: close) },
        )),
        (None, None, None, None) => None,
    };
    let refused = task_create
        .and_then(|c| c.error.as_ref())
        .or_else(|| project_create.and_then(|c| c.error.as_ref()));
    Ok(view! {
        site_frame(
            title: &parts,
            error: refused,
            dialog: dialog,
            page_header(title: &org.name, kicker: Kicker::Crumbs(&crumbs))
            tabs(label: "Sections", items: &items)
            if section == Section::Tasks {
                tasks_tab(rows: &rows, caption: "Tasks in this organization", total: *task_count, search: search(&base, q), add: add_task)
            } else if section == Section::Notes {
                notes_section(base: &base, notes: notes)
            } else if section == Section::Projects {
                projects_tab(org: org, projects: projects, q: q, add: add_project)
            } else if let Some(r) = report {
                report_view(base: &base, report: r, today: today, shared: share)
            } else {
                info(org: org)
            }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::{fixtures, models::Settings};

    /// Task 171 R6: off the Tasks tab there is nothing to filter, so `?q=` with a tag term runs
    /// no tag query: with the tags table gone, every other tab still loads. Failed before #171:
    /// the old filter asked for the (empty) rows' tags.
    #[test]
    fn only_the_tasks_tab_filters() {
        let db = fixtures::db();
        let org = db
            .insert(&Organization {
                name: "acme".into(),
                ..Organization::template(&Settings::default())
            })
            .expect("org");
        let mut p = fixtures::project("app");
        p.organization_id = Some(org);
        let project = db.insert(&p).expect("project");
        fixtures::add_task(&db, project, "Fix it");
        db.drop_task_tags();
        let now = fixtures::dt("2026-09-04 18:00");
        // (the Notes tab reads a folder: left out, it reads no tasks either)
        for section in [Section::Info, Section::Report, Section::Projects] {
            let page = load(&db, org, section, None, None, Some("tag:x"), now);
            assert!(
                page.is_ok(),
                "{section:?} read the tags: {:?}",
                page.as_ref().err()
            );
            assert_eq!(page.expect("loads").task_count, 1);
        }
    }
}
