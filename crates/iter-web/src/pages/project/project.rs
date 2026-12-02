//! The project page (`/project/{id}`): route, loading and view, built from shared components.

use crate::pages::project::project_wiki;
use crate::{
    load::{Parents, parents_of, states_of},
    pages::project::project_wiki::{WikiTab, wiki_tab},
    parts::all::*,
    prelude::*,
};
use iter_core::{
    db::{Db, Table},
    front::query::TaskQuery,
    models::{Configured, Organization, Project, Task, TaskState},
};
use std::collections::HashMap;

/// A project has no Report tab: that value falls to Info.
pub fn section(tab: Option<&str>) -> Section {
    match Section::of(tab) {
        Section::Report => Section::Info,
        other => other,
    }
}

pub struct Loaded {
    pub parents: Parents,
    pub tasks: Vec<Task>,
    /// What each of `tasks` is doing now.
    pub states: HashMap<i64, TaskState>,
    pub task_count: usize,
    pub notes: NotesTab,
    /// The Wiki tab's review, when that tab is open.
    pub wiki: Option<WikiTab>,
}

pub fn load(db: &Db, id: i64, section: Section, q: Option<&str>) -> Result<Loaded> {
    let parents = parents_of(db, id)?;
    // only the Tasks tab lists (and filters) tasks; the badge is the total, the rows the ones
    // the search lets by: its status and tag terms in SQL, the rest here
    let tasks = match section {
        Section::Tasks => {
            let query = TaskQuery::of(q);
            let rows = db.project_tasks_matching(id, &query.list_filter())?;
            query.keep(rows).into_iter().map(|(_, task)| task).collect()
        }
        _ => Vec::new(),
    };
    let task_count = db.count_tasks_for_project(id)?;
    let states = states_of(db, &tasks)?;
    let notes = NotesTab::load(
        iter_core::notes::project_dir(&parents.project, &parents.org),
        section == Section::Notes,
    );
    let wiki = (section == Section::Wiki).then(|| project_wiki::load(db, &parents.project));
    Ok(Loaded {
        parents,
        tasks,
        states,
        task_count,
        notes,
        wiki,
    })
}

#[page("/project/{id}")]
pub(super) async fn show(cx: &Cx) -> Result<impl View> {
    let id = path_id(cx)?;
    let query = query_params::<TabQuery>(cx)?;
    let tab = section(query.tab.as_deref());
    let page = load(&*fresh_db()?, id, tab, query.q.as_deref())?;
    let Loaded {
        parents: Parents { project, org },
        tasks,
        states,
        task_count,
        notes,
        wiki,
    } = page;
    let q = query.q.as_deref();
    let create = (tab == Section::Tasks && query.new.as_deref() == Some("task"))
        .then(|| TaskCreate::in_project(&project, q));
    Ok(view! {
        screen(project: &project, org: &org, tasks: &tasks, states: &states, task_count: task_count, notes: Some(&notes), wiki: wiki.as_ref(), section: tab, q: q, task_create: create.as_ref())
    })
}

#[component]
async fn project_info(project: &Project) -> Result<impl View> {
    Ok(view! {
        info_columns(
            <div>
                prose_text(text: &project.description)
                mono_value(id: "path-title", label: "Base path", value: &project.base_path)
                if !project.notes_path.is_empty() {
                    mono_value(id: "notes-path-title", label: "Notes path", value: &project.notes_path)
                }
                if !project.agent_commands.is_empty() {
                    mono_list(id: "agent-commands-title", label: "Agent commands", values: &project.agent_commands)
                }
            </div>
            settings_panel(s: project.settings())
        )
    })
}

#[component]
pub async fn screen(
    project: &Project,
    org: &Option<Organization>,
    tasks: &[Task],
    states: &HashMap<i64, TaskState>,
    task_count: usize,
    section: Section,
    #[default] notes: Option<&NotesTab>,
    #[default] wiki: Option<&WikiTab>,
    #[default] q: Option<&str>,
    #[default] task_create: Option<&TaskCreate>,
) -> Result<impl View> {
    let base = project_url(project.id());
    let items = project_tabs(&base, section, task_count, notes);
    let parts = [section.title("Project"), project.name.as_str()];
    // The page has tabs, so the current tab is the current item; the crumb
    // is plain text, and with no organization the kicker is just a label.
    let crumbs = trail(org, None, Crumb::label("Project"));
    let rows = project_rows(tasks, states);
    let add = TaskHome::Project(project.id()).open_url(q);
    let dialog = task_create.map(|create| Child::new(view! { task_modal(create: create) }));
    let refused = task_create.and_then(|c| c.error.as_ref());
    Ok(view! {
        frame(
            title: &parts,
            error: refused,
            dialog: dialog,
            page_header(title: &project.name, kicker: if org.is_some() { Kicker::Crumbs(&crumbs) } else { Kicker::Eyebrow("Project") })
            tabs(label: "Sections", items: &items)
            if section == Section::Tasks {
                tasks_tab(rows: &rows, caption: "Tasks in this project", total: task_count, search: search(&base, q), add: Some(add))

            } else if let (Section::Notes, Some(notes)) = (section, notes) {
                notes_section(base: &base, notes: notes)
            } else if let (Section::Wiki, Some(wiki)) = (section, wiki) {
                wiki_tab(tab: wiki)
            } else {
                project_info(project: project)
            }
        )
    })
}
