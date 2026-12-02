//! The task edit form (`/task/{id}/edit`) and its write; the controls are in `parts/task_fields.rs`, the page around them in `parts/edit_page.rs`.

use crate::{
    forms::{
        FINISHES, TaskForm,
        edit::{Loaded, load, submit},
        joined,
    },
    load::{Parents, parents_of},
    pages::agent::task_agent::run_count,
    parts::all::*,
    prelude::*,
};
use iter_core::{
    agent::task,
    db::{Db, Table},
    error::Result as IterResult,
    models::{Project, Task, TaskStatus},
};

pub fn values(db: &Db, task: &Task) -> IterResult<TaskForm> {
    Ok(TaskForm::of(task, &joined(&db.tags_for_task(task.id())?)))
}

fn project_options(db: &Db) -> IterResult<Vec<(String, String)>> {
    Ok(db
        .list::<Project>()?
        .into_iter()
        .map(|p| (p.id().to_string(), p.name))
        .collect())
}

#[page("/task/{id}/edit")]
pub(super) async fn show(cx: &Cx) -> Result<impl View> {
    let id = path_id(cx)?;
    let page: Loaded<Task, _> = load(id, |db, task: &Task| {
        Ok((
            parents_of(db, task.project_id)?,
            values(db, task)?,
            project_options(db)?,
        ))
    })?;
    let (task, (parents, values, projects)) = (page.row, page.extra);
    Ok(view! {
        screen(stored: &task, parents: &parents, projects: &projects, values: &values)
    })
}

#[page(POST "/task/{id}/edit")]
pub(super) async fn save(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<impl View> {
    let id = path_id(cx)?;
    let form = TaskForm::parse(&pairs);
    let refused = submit(id, &form, |db, task| {
        Ok((parents_of(db, task.project_id)?, project_options(db)?))
    })?;
    let (parents, projects) = refused.extra;
    Ok(view! {
        screen(stored: &refused.stored, parents: &parents, projects: &projects, values: &form, error: Some(&refused.error))
    })
}

#[component]
pub async fn screen(
    stored: &Task,
    parents: &Parents,
    projects: &[(String, String)],
    values: &TaskForm,
    #[default] error: Option<&FormError>,
) -> Result<impl View> {
    let base = task_url(stored.id());
    let crumbs = trail(&parents.org, Some(&parents.project), Crumb::label("Task"));
    let db = fresh_db()?;
    let sessions = db.sessions_for_task(stored.id())?.len();
    let agents = run_count(&db, &parents.project, stored);
    let sections = task_tabs(&base, TaskSection::Settings, sessions, agents);
    let finish = finish_choice(&db, &parents.project, stored, values)?;
    Ok(view! {
        edit_page(
            kind: "task",
            subject: &stored.name,
            name: &values.name,
            description: &values.description,
            crumbs: &crumbs,
            sections: Some(&sections),
            action: task_edit_url(stored.id()),
            cancel: base,
            error: error,
            select(name: TaskForm::MOVE_TO, label: "Project", options: projects, current: &values.move_to, required: true, error: error,
                hint: "Moving a task needs its session torn down first.")
            task_fields(form: values, error: error)
            if let Some(finish) = &finish {
                finish_fields(choice: finish, error: error)
            }
        )
    })
}

/// What the "When done" choice offers: shown only for a task not yet done that has a worktree.
pub struct FinishChoice {
    /// `(value, label)` per way to finish.
    options: Vec<(String, String)>,
    current: String,
    /// A box per commit of the branch the default branch lacks, oldest first.
    commits: Vec<CheckOption>,
}

fn finish_choice(
    db: &Db,
    project: &Project,
    task: &Task,
    values: &TaskForm,
) -> IterResult<Option<FinishChoice>> {
    if task.status == TaskStatus::Done {
        return Ok(None);
    }
    let Some(session_config) = db
        .find_session_config_by_task(task.id())?
        .filter(|c| c.worktree_path.is_some())
    else {
        return Ok(None);
    };
    let default_branch = project.default_branch.as_str();
    let options = FINISHES
        .iter()
        .map(|&value| {
            let label = match value {
                "merge" => format!("Merge its branch into {default_branch}"),
                "pick" => format!("Pick the commits ticked below onto {default_branch}"),
                "discard" => "Discard the worktree and session".to_string(),
                _ => "Keep the worktree and session".to_string(),
            };
            (value.to_string(), label)
        })
        .collect();
    let commits = task::pickable_commits(project, &session_config)
        .into_iter()
        .map(|c| CheckOption {
            on: values.pick.contains(&c.sha),
            label: c.subject,
            note: c.sha.chars().take(7).collect(),
            value: c.sha,
        })
        .collect();
    Ok(Some(FinishChoice {
        options,
        current: values.finish.clone(),
        commits,
    }))
}

#[component]
async fn finish_fields(
    choice: &FinishChoice,
    #[default] error: Option<&FormError>,
) -> Result<impl View> {
    Ok(view! {
        field_group(
            title: "When done",
            select(name: TaskForm::FINISH, label: "Worktree", options: &choice.options, current: &choice.current, error: error,
                hint: "What happens to the task's branch, worktree and tmux session when this save sets the status to Done.")
            checklist(name: TaskForm::PICK, label: "Commits to pick", options: &choice.commits, error: error,
                hint: "Oldest first; picked in this order whatever is ticked.",
                empty: "The branch has no commits of its own yet.")
        )
    })
}
