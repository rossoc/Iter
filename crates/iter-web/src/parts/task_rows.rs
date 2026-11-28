//! Maps tasks to the task table (`ui::task_table`) and their tags to chips: the one place a task's links, issue label and chips are built.

use crate::prelude::*;
use iter_core::{
    db::Table,
    front::query::TaskQuery,
    models::{Tag, Task, TaskState},
};
use std::collections::HashMap;

const SYNTAX: &[(&str, &str)] = &[
    ("is:open", "queued or in progress (the default)"),
    ("(empty)", "every task: no filter"),
    ("is:done", "finished; also is:wip, is:queue, is:all"),
    ("tag:name", "has the tag; tag:\"two words\" for a long one"),
    ("project:name", "the project's name contains it"),
    ("-tag:name", "a minus turns any term around"),
    ("words, #12", "in the task's name, or the GitHub issue"),
];

pub fn search(base: &str, q: Option<&str>) -> Search {
    let text = TaskQuery::text(q).trim();
    Search {
        action: base.to_string(),
        tab: "tasks",
        q: text.to_string(),
        label: "Filter tasks",
        clear: (!text.is_empty()).then(|| tasks_list_url(base, None)),
        syntax: SYNTAX,
    }
}

pub fn issue_label(issue: Option<i64>) -> String {
    issue.map(|n| format!("#{n}")).unwrap_or_default()
}

pub fn chips(tags: &[Tag]) -> Vec<Chip<'_>> {
    tags.iter()
        .map(|t| Chip {
            name: &t.name,
            color: &t.color,
        })
        .collect()
}

/// A row; its status is the state in `states`, else the stored one.
fn task_row<'a>(
    task: &'a Task,
    project: Option<ProjectLink<'a>>,
    states: &HashMap<i64, TaskState>,
) -> TaskRow<'a> {
    TaskRow {
        name: &task.name,
        href: task_url(task.id()),
        project,
        status: states
            .get(&task.id())
            .copied()
            .unwrap_or(task.status.into()),
        issue: issue_label(task.github_issue),
    }
}

pub fn project_rows<'a>(
    tasks: &'a [Task],
    states: &HashMap<i64, TaskState>,
) -> Vec<TaskRow<'a>> {
    tasks.iter().map(|t| task_row(t, None, states)).collect()
}

pub fn group_rows<'a>(
    tasks: &'a [(String, Task)],
    states: &HashMap<i64, TaskState>,
) -> Vec<TaskRow<'a>> {
    tasks
        .iter()
        .map(|(project, t)| {
            let link = ProjectLink {
                name: project,
                href: project_url(t.project_id),
            };
            task_row(t, Some(link), states)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::models::TaskStatus;

    fn task(id: i64, project_id: i64, issue: Option<i64>) -> Task {
        Task {
            id: Some(id),
            status: TaskStatus::Wip,
            github_issue: issue,
            ..iter_core::fixtures::task(project_id, &format!("t{id}"))
        }
    }

    #[test]
    fn rows_link_the_task_and_label_the_issue() {
        let tasks = [task(1, 9, Some(12)), task(2, 9, None)];
        let rows = project_rows(&tasks, &HashMap::new());
        assert_eq!(rows[0].href, "/task/1");
        assert_eq!(
            (rows[0].issue.as_str(), rows[1].issue.as_str()),
            ("#12", "")
        );
        assert!(rows.iter().all(|r| r.project.is_none()));
    }

    #[test]
    fn chips_carry_the_tags_name_and_color() {
        let tags = [Tag {
            id: None,
            name: "Urgent".into(),
            color: "#facc15".into(),
            description: String::new(),
        }];
        let chips = chips(&tags);
        assert_eq!((chips[0].name, chips[0].color), ("Urgent", "#facc15"));
        assert!(super::chips(&[]).is_empty());
    }

    #[test]
    fn the_search_clears_to_no_filter() {
        let all = search("/project/4", None);
        assert_eq!((all.q.as_str(), all.clear.as_deref()), ("", None));
        let open = search("/project/4", Some("is:open"));
        assert_eq!(open.clear.as_deref(), Some("/project/4?tab=tasks"));
        assert!(search("/project/4", Some(" ")).clear.is_none());
    }

    #[test]
    fn group_rows_carry_their_project() {
        let pairs = [("app".to_string(), task(3, 9, None))];
        let rows = group_rows(&pairs, &HashMap::new());
        let p = rows[0].project.as_ref().expect("project");
        assert_eq!((p.name, p.href.as_str()), ("app", "/project/9"));
    }
}
