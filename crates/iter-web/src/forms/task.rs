//! The task form, shared by Edit task and New task.

use super::{names, optional, text};
use crate::{
    forms::edit::{EditForm, name_field},
    prelude::*,
};
use iter_core::{
    db::Db,
    error::{IterError, Result},
    models::{
        Duration, Project, Task, TaskStatus, duration_error, parse_start_time, require_name,
        start_time_error,
    },
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct TaskForm {
    pub name: String,
    pub description: String,
    pub github_issue: String,
    pub status: String,
    pub branch_prefix: String,
    pub start_time: String,
    pub duration: String,
    pub tags: String,
    /// Empty or absent leaves the task where it is; only the edit form shows it.
    #[serde(default)]
    pub move_to: String,
}

impl TaskForm {
    pub const BRANCH_PREFIX: &'static str = "branch_prefix";
    pub const STATUS: &'static str = "status";
    pub const GITHUB_ISSUE: &'static str = "github_issue";
    pub const START_TIME: &'static str = "start_time";
    pub const DURATION: &'static str = "duration";
    pub const TAGS: &'static str = "tags";
    pub const MOVE_TO: &'static str = "move_to";

    /// A refused submission is shown again as typed (also an issue number that doesn't parse).
    pub fn of(task: &Task, tags: &str) -> TaskForm {
        TaskForm {
            name: task.name.clone(),
            description: task.description.clone(),
            github_issue: task.github_issue.map(|n| n.to_string()).unwrap_or_default(),
            status: task.status.as_str().to_string(),
            branch_prefix: task.branch_prefix.clone(),
            start_time: task.start_text(),
            duration: task.duration_text(),
            tags: tags.to_string(),
            move_to: task.project_id.to_string(),
        }
    }

    /// Checked before anything is written ([`Db::checked_tag_ids`]), so an unknown name writes nothing.
    fn tag_ids(&self, db: &Db, task: &Task) -> Result<Vec<i64>> {
        db.checked_tag_ids(task, &names(&self.tags))
    }
}

impl EditForm for TaskForm {
    type Row = Task;

    fn field(error: &IterError) -> Option<&'static str> {
        match error {
            IterError::InvalidStatus(_) => Some(Self::STATUS),
            IterError::NotFound { kind: "tag", .. } => Some(Self::TAGS),
            IterError::NotFound {
                kind: "project", ..
            }
            | IterError::TaskHasSession(_) => Some(Self::MOVE_TO),
            IterError::InvalidField { field: name, .. } => Some(name),
            _ => name_field(error),
        }
    }

    fn saved(id: i64) -> String {
        task_url(id)
    }

    /// A field that doesn't parse keeps the row's old value; the first such
    /// error is the one reported.
    fn apply(&self, mut task: Task) -> (Task, Result<()>) {
        let mut valid = require_name("task", &self.name);
        valid = valid.and(optional(
            &mut task.github_issue,
            &self.github_issue,
            |s| s.parse().ok(),
            |raw| IterError::InvalidField {
                field: Self::GITHUB_ISSUE,
                message: format!(
                    "GitHub issue '{raw}' is not valid. Use a whole number such as 42."
                ),
            },
        ));
        match TaskStatus::parse(&self.status) {
            Some(status) => task.status = status,
            None => valid = valid.and(Err(IterError::InvalidStatus(self.status.clone()))),
        }
        valid = valid.and(optional(
            &mut task.start_time,
            &self.start_time,
            parse_start_time,
            |raw| IterError::InvalidField {
                field: Self::START_TIME,
                message: start_time_error(raw),
            },
        ));
        valid = valid.and(optional(
            &mut task.duration,
            &self.duration,
            Duration::parse,
            |raw| IterError::InvalidField {
                field: Self::DURATION,
                message: duration_error(raw),
            },
        ));
        task.name = self.name.trim().to_string();
        task.description = text(&self.description);
        task.branch_prefix = self.branch_prefix.trim().to_string();
        (task, valid)
    }

    /// Tags are resolved first, so an unknown tag is reported before a taken name (only the write checks the name).
    /// A save that makes the task done bridges its notes as `iter task done` does (see [`became_done`]).
    fn save(&self, db: &Db, id: i64, task: &Task) -> Result<()> {
        let tag_ids = self.tag_ids(db, task)?;
        let was_done = db
            .get::<Task>(id)?
            .is_some_and(|stored| stored.status == TaskStatus::Done);
        let mut task = task.clone();
        if let Ok(target) = self.move_to.trim().parse::<i64>()
            && target != task.project_id
        {
            let project = db.get::<Project>(target)?.ok_or(IterError::NotFound {
                kind: "project",
                name: self.move_to.clone(),
            })?;
            let from = db
                .get::<Project>(task.project_id)?
                .ok_or(IterError::NotFound {
                    kind: "project",
                    name: task.project_id.to_string(),
                })?;
            db.move_task(id, &mut task, &from, &project)?;
        }
        db.save_task(Some(id), &task, &tag_ids)?;
        if !was_done && task.status == TaskStatus::Done {
            became_done(db, id, &task);
        }
        Ok(())
    }

    fn insert(&self, db: &Db, task: &Task) -> Result<i64> {
        db.save_task(None, task, &self.tag_ids(db, task)?)
    }
}

/// A task the form just made done gets what every done task gets (its notes into today's note
/// of the project, maybe the wiki ingest). The row is already saved, so a problem here is only
/// reported in the server's log, never a refusal of the form.
fn became_done(db: &Db, id: i64, task: &Task) {
    let outcome = (|| -> topcoat::Result<_> {
        let project = db
            .get::<Project>(task.project_id)?
            .ok_or(IterError::NotFound {
                kind: "project",
                name: task.project_id.to_string(),
            })?;
        Ok(iter_core::agent::task::on_done(
            &crate::cx::app()?,
            &project,
            task,
        ))
    })();
    match outcome {
        Ok(finished) => {
            if let Err(e) = finished.bridged {
                eprintln!("iter: the notes of task #{id} were not added to today's note: {e}");
            }
            if let iter_core::agent::ingest_job::Auto::Failed(e) = finished.ingest {
                eprintln!("iter: the wiki ingest for task #{id} did not start: {e}");
            }
        }
        Err(e) => eprintln!("iter: task #{id} is done but its notes were not bridged: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::edit::NAME;
    use iter_core::fixtures;
    use iter_core::models::Tag;

    fn task_form(name: &str, issue: &str, status: &str) -> TaskForm {
        TaskForm {
            name: name.into(),
            description: "a\r\nb".into(),
            github_issue: issue.into(),
            status: status.into(),
            branch_prefix: "feat/".into(),
            start_time: String::new(),
            duration: String::new(),
            tags: String::new(),
            move_to: String::new(),
        }
    }

    fn task() -> Task {
        iter_core::fixtures::task(7, "")
    }

    #[test]
    fn task_errors_name_their_field() {
        let error = |form: TaskForm| form.apply(task()).1.expect_err("refused");
        let mut form = task_form("x", "abc", "wip");
        assert_eq!(TaskForm::field(&error(form)), Some(TaskForm::GITHUB_ISSUE));
        form = task_form(" ", "", "wip");
        assert_eq!(TaskForm::field(&error(form)), Some(NAME));
        form = task_form("x", "", "nope");
        assert_eq!(TaskForm::field(&error(form)), Some(TaskForm::STATUS));
        form = task_form("x", "", "wip");
        form.start_time = "tomorrow".into();
        assert_eq!(TaskForm::field(&error(form)), Some(TaskForm::START_TIME));
        form = task_form("x", "", "wip");
        form.duration = "1h".into();
        assert_eq!(TaskForm::field(&error(form)), Some(TaskForm::DURATION));
        let db = fixtures::db();
        let unknown = db
            .ids_by_name::<Tag>(&["typo".to_string()])
            .expect_err("unknown tag");
        assert_eq!(TaskForm::field(&unknown), Some(TaskForm::TAGS));
    }

    /// Task 174 R5: a field that does not parse is an `InvalidField` naming its field, whose
    /// text is only the message; the field is told by the variant, never by the message's words.
    #[test]
    fn a_bad_field_is_an_invalid_field_error_mapped_by_its_field() {
        let error = |form: TaskForm| form.apply(task()).1.expect_err("refused");
        let issue = task_form("x", "abc", "wip");
        let mut start = task_form("x", "", "wip");
        start.start_time = "tomorrow".into();
        let mut duration = task_form("x", "", "wip");
        duration.duration = "1h".into();
        for (form, want, typed) in [
            (issue, TaskForm::GITHUB_ISSUE, "abc"),
            (start, TaskForm::START_TIME, "tomorrow"),
            (duration, TaskForm::DURATION, "1h"),
        ] {
            let e = error(form);
            match &e {
                IterError::InvalidField {
                    field: got,
                    message,
                } => {
                    assert_eq!(*got, want);
                    assert_eq!(e.to_string(), *message);
                    assert!(message.contains(typed), "{message}");
                }
                other => panic!("{want}: not an InvalidField: {other:?}"),
            }
            assert_eq!(TaskForm::field(&e), Some(want));
        }
        for words in ["Start time 'x' is bad", "Duration 'x'", "GitHub issue 'x'"] {
            let failed = IterError::CommandFailed(words.into());
            assert_eq!(TaskForm::field(&failed), None, "{words}");
        }
    }

    #[test]
    fn a_task_makes_the_form_that_applies_back_to_it() {
        let mut t = task();
        t.name = "x".into();
        t.github_issue = Some(9);
        t.duration = Some(Duration(90));
        let form = TaskForm::of(&t, "Urgent");
        assert_eq!(
            (form.github_issue.as_str(), form.duration.as_str()),
            ("9", "01:30")
        );
        assert_eq!(form.status, "queue");
        let (back, valid) = form.apply(task());
        assert!(valid.is_ok());
        assert_eq!(
            (back.name, back.github_issue, back.duration),
            ("x".to_string(), Some(9), Some(Duration(90)))
        );
    }

    /// Atomic: a refusal (bad issue, unknown tag) leaves no task behind.
    #[test]
    fn create_writes_the_task_with_its_tags_or_nothing() {
        let db = fixtures::db();
        let project = fixtures::add_project(&db, "p");
        let template = || Task::template(project, String::new(), TaskStatus::Queue);
        let mut form = task_form("x", "", "wip");
        form.tags = "Urgent".into();
        let create = |form: &TaskForm| {
            let (task, valid) = form.apply(template());
            valid.and_then(|()| form.insert(&db, &task))
        };
        let id = create(&form).expect("created");
        assert_eq!(db.tags_for_task(id).expect("tags").len(), 1);
        form.name = "y".into();
        form.github_issue = "abc".into();
        assert!(create(&form).is_err());
        form.github_issue = String::new();
        form.tags = "Nope".into();
        assert!(create(&form).is_err());
        assert_eq!(db.tasks_for_project(project).expect("rows").len(), 1);
    }

    /// Task 428 R2: the edit form's move to another project is part of the save's transaction,
    /// so a save that fails at its tags leaves the task in its old project.
    #[test]
    fn a_form_move_that_fails_at_its_tags_leaves_the_old_project() {
        let db = fixtures::db();
        let project = fixtures::add_project(&db, "p");
        let other = fixtures::add_project(&db, "other");
        let id = db
            .insert(&fixtures::task(project, "t"))
            .expect("task inserts");
        db.fail_task_tag_writes();
        let mut form = task_form("t", "", "wip");
        form.tags = "Urgent".into();
        form.move_to = other.to_string();

        let stored: Task = db.get(id).expect("reload").expect("task");
        let (task, valid) = form.apply(stored);
        valid.expect("the form is valid");
        form.save(&db, id, &task).expect_err("the tag step fails");

        let task: Task = db.get(id).expect("reload").expect("task");
        assert_eq!(task.project_id, project, "the move is not half-saved");
        assert!(
            db.tasks_for_project(other).expect("rows").is_empty(),
            "nothing landed in the other project"
        );
    }

    #[test]
    fn task_form_keeps_the_project_and_normalizes_newlines() {
        let (t, valid) = task_form(" x ", "12", "wip").apply(task());
        assert!(valid.is_ok());
        assert_eq!((t.project_id, t.name.as_str()), (7, "x"));
        assert_eq!((t.github_issue, t.status), (Some(12), TaskStatus::Wip));
        assert_eq!(t.description, "a\nb");
    }

    #[test]
    fn task_form_rejects_bad_input_but_keeps_what_was_typed() {
        let bad = |name, issue, status| task_form(name, issue, status).apply(task());
        assert!(matches!(
            bad(" ", "", "wip").1,
            Err(IterError::EmptyName("task"))
        ));
        assert!(bad("x", "abc", "wip").1.is_err());
        let (t, valid) = bad("x", "", "nope");
        assert!(matches!(valid, Err(IterError::InvalidStatus(_))));
        assert_eq!((t.name.as_str(), t.status), ("x", TaskStatus::Queue));
        assert_eq!(bad("x", "", "done").0.github_issue, None);
    }

    #[test]
    fn task_form_sets_flags_schedule_and_tags() {
        let mut form = task_form("x", "", "queue");
        form.start_time = "2026-09-28 09:30".into();
        form.duration = "01:45".into();
        form.tags = " Urgent, ,work ".into();
        let (t, valid) = form.apply(task());
        assert!(valid.is_ok());
        assert_eq!(t.duration, Some(Duration(105)));
        assert!(t.start_time.is_some());
        assert_eq!(names(&form.tags), ["Urgent", "work"]);

        form.duration = "1h".into();
        assert!(form.apply(task()).1.is_err());
        form.duration = String::new();
        form.start_time = "tomorrow".into();
        assert!(form.apply(task()).1.is_err());
    }
}
