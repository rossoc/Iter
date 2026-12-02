//! The inputs of a task, read back by `TaskForm`: shared by the new-task
//! form and the task edit form (the write-side twin of the task page).

use crate::{forms::TaskForm, prelude::*};
use iter_core::models::{TaskStatus, duration_hint, start_time_hint};

/// `(value, label)` per status, in workflow order (a `<select>`'s options).
pub(crate) fn status_options() -> Vec<(String, String)> {
    TaskStatus::ALL
        .iter()
        .map(|s| (s.as_str().to_string(), s.label().to_string()))
        .collect()
}

#[component]
pub async fn task_fields(
    form: &TaskForm,
    #[default] error: Option<&FormError>,
) -> Result<impl View> {
    let statuses = status_options();
    let (start_hint, length_hint) = (start_time_hint(), duration_hint());
    Ok(view! {
        select(name: TaskForm::STATUS, label: "Status", options: &statuses, current: &form.status, error: error)
        field(name: TaskForm::TAGS, label: "Tags", value: &form.tags, identifier: true, error: error,
            hint: "The task's tags, comma-separated. Urgent and Important flag the task. Leave empty for none.")
        field_group(
            title: "Schedule",
            field(name: TaskForm::START_TIME, label: "Start", value: &form.start_time, identifier: true, error: error,
                hint: start_hint.as_str())
            field(name: TaskForm::DURATION, label: "Duration", value: &form.duration, identifier: true, error: error,
                hint: length_hint.as_str())
        )
        field_group(
            title: "GitHub",
            field(name: TaskForm::GITHUB_ISSUE, label: "GitHub issue", value: &form.github_issue, identifier: true, numeric: true, error: error,
                hint: "The GitHub issue this task tracks, such as 42. Leave empty for none.")
            field(name: TaskForm::BRANCH_PREFIX, label: "Branch prefix", value: &form.branch_prefix, identifier: true,
                hint: "Put in front of the task's name to make its branch, such as feat/. Leave empty to follow the project's template.")
        )
    })
}
