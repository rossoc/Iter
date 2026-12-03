//! [`Task`] and what it holds: [`TaskStatus`], the schedule ([`Duration`], `start_time`) and
//! [`TaskEdit`], the editor's view of one.

use chrono::NaiveDateTime;
use iter_macros::{MarkdownBody, Table};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    #[default]
    Queue,
    Wip,
    Done,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 3] = [TaskStatus::Queue, TaskStatus::Wip, TaskStatus::Done];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Queue => "queue",
            TaskStatus::Wip => "wip",
            TaskStatus::Done => "done",
        }
    }

    /// Spelled out for report headings, where `wip`/`queue` reads as jargon.
    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Queue => "queued",
            TaskStatus::Wip => "work in progress",
            TaskStatus::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == s)
    }
}

/// What the database decides of a task list's search (`?q=`): its status and tag terms, as
/// `front::query::TaskQuery` hands them over; the other terms are matched by the caller.
#[derive(Debug, Default)]
pub struct ListFilter<'a> {
    /// Each (negated, statuses): the task's status is (not) one of them.
    pub statuses: Vec<(bool, &'a [TaskStatus])>,
    /// Each (negated, name lowercased): the task carries (not) a tag whose name lowercases to it.
    pub tags: Vec<(bool, &'a str)>,
}

impl ListFilter<'_> {
    /// Whether the filter keeps every task (no status nor tag term).
    pub fn is_empty(&self) -> bool {
        self.statuses.is_empty() && self.tags.is_empty()
    }
}

/// A unit of work under a project. `project_id` is set by the caller (`--project` or the
/// existing row), so it is skipped in serde.
#[derive(Debug, Clone, Serialize, Deserialize, Table, MarkdownBody)]
#[table(name = "tasks", order_by = "name")]
pub struct Task {
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub id: Option<i64>,

    #[serde(skip)]
    pub project_id: i64,

    pub name: String,

    #[serde(skip)]
    pub description: String,

    /// Issue number in the project's repo, if this task tracks one.
    #[serde(default)]
    pub github_issue: Option<i64>,

    #[serde(default)]
    pub status: TaskStatus,

    /// Prepended to the slugified name for the branch, e.g. `"feat/"`. Pre-filled from the project's
    /// `branch_template` on creation, then editable. Empty means the project's current template.
    #[serde(default)]
    pub branch_prefix: String,

    /// Whether the task was dropped onto the Eisenhower matrix; flags alone can't say, since a
    /// flagless task is either in the side list or the gray quadrant.
    #[serde(default)]
    pub matrix_placed: bool,

    /// When the task is scheduled to begin, as `yyyy-mm-dd hh:mm`. Together
    /// with `duration` this places the task on the board's agenda.
    #[serde(default, with = "datetime_opt")]
    #[table(with = "datetime::opt")]
    pub start_time: Option<NaiveDateTime>,

    /// Expected length as `hh:mm`; the slot end is `start_time + duration`, not stored.
    #[serde(default)]
    pub duration: Option<Duration>,
}

/// The format `start_time` is typed and shown in (chrono's ISO 8601 `T` form isn't hand-editable).
pub const START_TIME_FMT: &str = "%Y-%m-%d %H:%M";

/// How a moment is shown to read (an agenda pick, a retrospective row): "Wed 30 Sep, 09:00".
pub const MOMENT_FMT: &str = "%a %-d %b, %H:%M";

/// When a span from `start` ended, as shown: just the time on the start's day, else the full
/// [`START_TIME_FMT`].
pub fn end_text(start: NaiveDateTime, end: NaiveDateTime) -> String {
    let fmt = if end.date() == start.date() {
        "%H:%M"
    } else {
        START_TIME_FMT
    };
    end.format(fmt).to_string()
}

/// The one parser for [`START_TIME_FMT`] timestamps.
pub fn parse_start_time(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.trim(), START_TIME_FMT).ok()
}

// The wording of the schedule fields, the one place the web form, its hints, the agenda drop and
// the editor buffer take it from. Each example is a fixed value rendered by the parser's own
// format, so it always parses.

/// A start time as it is typed, rendered with [`START_TIME_FMT`].
pub fn start_time_example() -> String {
    chrono::NaiveDate::from_ymd_opt(2026, 9, 29)
        .and_then(|day| day.and_hms_opt(14, 30, 0))
        .expect("a valid example date")
        .format(START_TIME_FMT)
        .to_string()
}

/// The start-time field's hint.
pub fn start_time_hint() -> String {
    format!(
        "When the task starts, as year-month-day hours:minutes, for example {}. Leave empty for none.",
        start_time_example()
    )
}

/// The refusal of a start time `raw` that does not parse.
pub fn start_time_error(raw: &str) -> String {
    format!(
        "Start time '{raw}' is not valid. Use year-month-day hours:minutes, such as {}.",
        start_time_example()
    )
}

/// A duration as it is typed, rendered by [`Duration`]'s `Display`.
pub fn duration_example() -> String {
    Duration(90).to_string()
}

/// The duration field's hint.
pub fn duration_hint() -> String {
    format!(
        "How long the task takes, as hours:minutes, for example {}. Leave empty for none.",
        duration_example()
    )
}

/// The refusal of a duration `raw` that does not parse.
pub fn duration_error(raw: &str) -> String {
    format!(
        "Duration '{raw}' is not valid. Use hours:minutes, such as {}.",
        duration_example()
    )
}

mod datetime_opt {
    use super::{START_TIME_FMT, parse_start_time, start_time_error};
    use chrono::NaiveDateTime;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        value: &Option<NaiveDateTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(dt) => serializer.collect_str(&dt.format(START_TIME_FMT)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<NaiveDateTime>, D::Error> {
        let raw = Option::<String>::deserialize(deserializer)?;
        match raw.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(text) => parse_start_time(text)
                .map(Some)
                .ok_or_else(|| serde::de::Error::custom(start_time_error(text))),
        }
    }
}

/// A span of time in whole minutes, written `hh:mm` (hours may exceed 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duration(pub i64);

/// The duration a task gets when it is scheduled without one.
pub const DEFAULT_DURATION: Duration = Duration(60);

/// The longest duration `hh:mm` accepts: a year of hours.
const MAX_HOURS: i64 = 24 * 366;

impl Duration {
    pub fn minutes(self) -> i64 {
        self.0
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (hours, minutes) = text.trim().split_once(':')?;
        let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !all_digits(hours) || !all_digits(minutes) {
            return None;
        }
        let (hours, minutes): (i64, i64) = (hours.parse().ok()?, minutes.parse().ok()?);
        // Capped at a year: a huge `hours` would overflow `Task::end_time`.
        (minutes < 60 && hours <= MAX_HOURS).then(|| Duration(hours * 60 + minutes))
    }
}

impl std::fmt::Display for Duration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}:{:02}", self.0 / 60, self.0 % 60)
    }
}

impl Serialize for Duration {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Duration {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Duration::parse(&text).ok_or_else(|| serde::de::Error::custom(duration_error(text.trim())))
    }
}

/// What `iter task new`/`edit` open: the task plus its tag names (which also mark it urgent or
/// important, see [`crate::models::Priority`]).
#[derive(Debug, Serialize, Deserialize)]
pub struct TaskEdit {
    #[serde(flatten)]
    pub task: Task,

    #[serde(default)]
    pub tags: Vec<String>,

    /// Name of the project the task belongs to. Change it to move the task;
    /// left empty it means "stay where it is".
    #[serde(default)]
    pub project: String,
}

impl crate::models::MarkdownBody for TaskEdit {
    fn description(&self) -> &str {
        &self.task.description
    }

    fn set_description(&mut self, description: String) {
        self.task.description = description;
    }

    fn carry_over(&mut self, original: &Self) {
        self.task.carry_over(&original.task);
    }

    fn from_front_matter(front: &str) -> serde_yaml::Result<Self> {
        let (task, tags) = crate::models::read_wrapped(front, "tags")?;
        // Read off the mapping rather than through the row, so a bare
        // `project: 2025` still arrives as the text it was typed as.
        let mapping: serde_yaml::Mapping = serde_yaml::from_str(front)?;
        let project = match mapping.get("project") {
            Some(serde_yaml::Value::String(name)) => name.clone(),
            Some(serde_yaml::Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        Ok(TaskEdit {
            task,
            tags,
            project,
        })
    }
}

impl Task {
    pub fn end_time(&self) -> Option<NaiveDateTime> {
        let span = chrono::Duration::try_minutes(self.duration?.minutes())?;
        self.start_time?.checked_add_signed(span)
    }

    pub fn start_text(&self) -> String {
        self.start_time
            .map(|t| t.format(START_TIME_FMT).to_string())
            .unwrap_or_default()
    }

    pub fn duration_text(&self) -> String {
        self.duration.map(|d| d.to_string()).unwrap_or_default()
    }

    /// A blank (or issue-prefilled) template for `iter task new`. `branch_prefix` comes from the
    /// project's `branch_template`; `status` from the config file.
    pub fn template(project_id: i64, branch_prefix: String, status: TaskStatus) -> Self {
        Task {
            id: None,
            project_id,
            name: String::new(),
            description: String::new(),
            github_issue: None,
            status,
            branch_prefix,
            matrix_placed: false,
            start_time: None,
            duration: None,
        }
    }

    /// The template of a new task of `project`, everywhere one is made (CLI, web, agent, sync):
    /// the project's id and the branch prefix of its `branch_template`.
    pub fn for_project(project: &crate::models::Project, status: TaskStatus) -> Self {
        Task::template(
            crate::models::Table::id(project),
            project.branch_prefix(),
            status,
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_end_on_the_start_day_is_only_the_time() {
        let at = |s| parse_start_time(s).unwrap();
        let start = at("2026-09-28 23:30");
        assert_eq!(end_text(start, at("2026-09-28 23:45")), "23:45");
        assert_eq!(end_text(start, at("2026-09-29 01:00")), "2026-09-29 01:00");
    }

    #[test]
    fn a_slot_ends_after_its_duration_and_only_when_both_are_set() {
        let mut t = Task::template(1, String::new(), TaskStatus::Queue);
        assert_eq!(t.end_time(), None);
        t.start_time = parse_start_time(" 2026-09-28 23:30 ");
        assert_eq!(t.end_time(), None);
        t.duration = Some(Duration(90));
        assert_eq!(t.end_time(), parse_start_time("2026-09-29 01:00"));
        assert_eq!(
            (t.start_text(), t.duration_text()),
            ("2026-09-28 23:30".to_string(), "01:30".to_string())
        );
        assert_eq!(parse_start_time("tomorrow"), None);
    }

    use super::*;

    /// Task 174 R3: a new task of a project takes the project's id and the branch prefix of its
    /// branch template, and the status asked for.
    #[test]
    fn a_task_for_a_project_takes_its_id_and_branch_prefix() {
        let project = crate::models::Project {
            id: Some(5),
            branch_template: "hotfix/{task}".into(),
            ..Default::default()
        };
        let task = Task::for_project(&project, TaskStatus::Wip);
        assert_eq!(
            (task.id, task.project_id, task.branch_prefix.as_str()),
            (None, 5, "hotfix/")
        );
        assert_eq!(task.status, TaskStatus::Wip);
        assert_eq!(task.name, "");
    }

    /// `branch_prefix` reaches the YAML editor as an ordinary field, unlike `project_id`/`description`.
    #[test]
    fn a_new_task_carries_its_branch_prefix_into_the_editor() {
        let template = Task::template(3, "hotfix/".to_string(), TaskStatus::Queue);
        let yaml = serde_yaml::to_string(&template).expect("a task serializes");
        assert!(
            yaml.contains("branch_prefix: hotfix/"),
            "branch_prefix missing from the editor template:\n{yaml}"
        );
        assert!(!yaml.contains("project_id"));
    }

    #[test]
    fn an_edited_prefix_parses_back_out() {
        let task: Task = serde_yaml::from_str("name: t\nbranch_prefix: chore/\n")
            .expect("front matter parses back into a task");
        assert_eq!(task.branch_prefix, "chore/");
    }

    /// Front matter without the field still loads, blank (meaning: use the project's template).
    #[test]
    fn a_missing_prefix_defaults_to_blank() {
        let task: Task = serde_yaml::from_str("name: t\n").expect("front matter parses");
        assert_eq!(task.branch_prefix, "");
    }

    #[test]
    fn scheduling_fields_default_when_absent() {
        let task: Task = serde_yaml::from_str("name: t\n").expect("front matter parses");
        assert_eq!(task.start_time, None);
        assert_eq!(task.duration, None);
    }

    #[test]
    fn scheduling_fields_round_trip_in_the_editor_format() {
        let task: Task =
            serde_yaml::from_str("name: t\nstart_time: 2026-09-28 09:30\nduration: 01:45\n")
                .expect("front matter parses");
        assert_eq!(task.duration, Some(Duration(105)));
        let yaml = serde_yaml::to_string(&task).expect("a task serializes");
        assert!(yaml.contains("2026-09-28 09:30"), "{yaml}");
        assert!(yaml.contains("01:45"), "{yaml}");
        let back: Task = serde_yaml::from_str(&yaml).expect("round trip parses");
        assert_eq!(back.start_time, task.start_time);
        assert_eq!(back.duration, task.duration);
    }

    #[test]
    fn a_blank_schedule_serializes_as_null_and_parses_back() {
        let template = Task::template(1, String::new(), TaskStatus::Queue);
        let yaml = serde_yaml::to_string(&template).expect("a task serializes");
        assert!(yaml.contains("start_time: null"), "{yaml}");
        let back: Task = serde_yaml::from_str(&yaml).expect("parses");
        assert_eq!((back.start_time, back.duration), (None, None));
    }

    /// Hours too big for the minutes to fit are a parse failure, not an overflow; a year of hours
    /// is the longest slot.
    #[test]
    fn a_duration_too_long_to_count_is_rejected() {
        for (text, minutes) in [
            ("999999999999999999:00", None),
            ("99999999999999:00", None),
            ("1000:30", Some(60_030)),
            ("8784:00", Some(8784 * 60)),
            ("8785:00", None),
        ] {
            assert_eq!(Duration::parse(text), minutes.map(Duration), "{text}");
        }
    }

    #[test]
    fn malformed_schedule_values_are_rejected() {
        for front in [
            "name: t\nstart_time: tomorrow\n",
            "name: t\nduration: 1:75\n",
            "name: t\nduration: soon\n",
        ] {
            assert!(serde_yaml::from_str::<Task>(front).is_err(), "{front:?}");
        }
    }

    /// Task 174 R6/R8: the start-time and duration wording lives here. Each example parses with
    /// its own parser and is rendered back the same, and the hint and the error name that one
    /// example; the error also quotes what was typed.
    #[test]
    fn every_hint_and_error_names_an_example_that_parses() {
        let start = start_time_example();
        let at = parse_start_time(&start).unwrap_or_else(|| panic!("{start} parses"));
        assert_eq!(at.format(START_TIME_FMT).to_string(), start);
        let length = duration_example();
        let span = Duration::parse(&length).unwrap_or_else(|| panic!("{length} parses"));
        assert_eq!(span.to_string(), length);
        for (example, hint, error) in [
            (&start, start_time_hint(), start_time_error("tomorrow")),
            (&length, duration_hint(), duration_error("tomorrow")),
        ] {
            assert!(hint.contains(example.as_str()), "{hint}");
            assert!(error.contains(example.as_str()), "{error}");
            assert!(error.contains("tomorrow"), "{error}");
        }
    }

    /// Task 174 R6: the editor buffer's parse errors say what the form says.
    #[test]
    fn a_bad_schedule_in_the_editor_is_reported_in_the_shared_wording() {
        let error = |front: &str| {
            serde_yaml::from_str::<Task>(front)
                .expect_err("refused")
                .to_string()
        };
        let start = error("name: t\nstart_time: tomorrow\n");
        assert!(start.contains(&start_time_error("tomorrow")), "{start}");
        let length = error("name: t\nduration: soon\n");
        assert!(length.contains(&duration_error("soon")), "{length}");
    }

    #[test]
    fn the_end_of_a_slot_past_the_calendar_is_none_not_a_panic() {
        let mut task = Task::template(1, String::new(), TaskStatus::Queue);
        task.start_time = Some(NaiveDateTime::MAX);
        task.duration = Some(Duration(60));
        assert_eq!(task.end_time(), None);
    }
}
