//! The query box of a task list (`?q=`): a few GitHub-style terms in one
//! text field, parsed here and matched against tasks. Pure, no markup.

use crate::db::{Db, ListFilter};
use crate::error::Result;
use crate::models::{ProjectGroup, Task, TaskStatus};
use std::collections::HashMap;

/// The tags of the tasks with the given ids (what `Db::tag_names_for_tasks` answers): handed in by
/// the caller, so a query that never asks about tags reads none.
pub type TagsOf<'a> = &'a dyn Fn(&[i64]) -> Result<HashMap<i64, Vec<String>>>;

/// What a list starts with: the tasks that are not done. The links into a
/// list spell it out (`url::tasks_tab_url`); no `q` at all is no filter.
pub const DEFAULT: &str = "is:open";

#[derive(Debug, PartialEq)]
enum Kind {
    Status(Vec<TaskStatus>),
    Tag(String),
    Project(String),
    Name(String),
    Issue(i64),
}

#[derive(Debug, PartialEq)]
struct Term {
    negated: bool,
    kind: Kind,
}

#[derive(Debug, PartialEq)]
pub struct TaskQuery {
    terms: Vec<Term>,
}

fn words(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in q.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(word);
    }
    out
}

fn status_of(value: &str) -> Option<Vec<TaskStatus>> {
    match value.to_lowercase().as_str() {
        "open" => Some(vec![TaskStatus::Queue, TaskStatus::Wip]),
        "all" => Some(TaskStatus::ALL.to_vec()),
        "done" | "closed" => Some(vec![TaskStatus::Done]),
        "wip" => Some(vec![TaskStatus::Wip]),
        "queue" | "queued" => Some(vec![TaskStatus::Queue]),
        _ => None,
    }
}

fn kind_of(word: &str) -> Option<Kind> {
    if word.is_empty() {
        return None;
    }
    if let Some((key, value)) = word.split_once(':') {
        let value = value.trim();
        match key.to_lowercase().as_str() {
            "is" => {
                if let Some(statuses) = status_of(value) {
                    return Some(Kind::Status(statuses));
                }
            }
            "tag" if !value.is_empty() => return Some(Kind::Tag(value.to_lowercase())),
            "project" if !value.is_empty() => return Some(Kind::Project(value.to_lowercase())),
            _ => {}
        }
    }
    if let Some(issue) = word.strip_prefix('#').and_then(|n| n.parse().ok()) {
        return Some(Kind::Issue(issue));
    }
    Some(Kind::Name(word.to_lowercase()))
}

/// Whether `text` lowercased is `lower` (a `str::to_lowercase`), without making the lowercase
/// copy. Char by char a capital sigma lowers to `σ`, where `to_lowercase` writes `ς` at a word's
/// end: both sides read `ς` as `σ`, so whatever `to_lowercase` equates still matches.
fn same_lowercase(text: &str, lower: &str) -> bool {
    let sigma = |c: char| if c == 'ς' { 'σ' } else { c };
    text.chars()
        .flat_map(char::to_lowercase)
        .map(sigma)
        .eq(lower.chars().map(sigma))
}

impl TaskQuery {
    pub fn parse(q: &str) -> TaskQuery {
        let terms = words(q)
            .iter()
            .filter_map(|word| {
                // a lone `-` has nothing to negate: it is skipped
                let (negated, rest) = match word.strip_prefix('-') {
                    Some(rest) if !rest.is_empty() => (true, rest),
                    Some(_) => return None,
                    None => (false, word.as_str()),
                };
                kind_of(rest).map(|kind| Term { negated, kind })
            })
            .collect();
        TaskQuery { terms }
    }

    pub fn of(q: Option<&str>) -> TaskQuery {
        TaskQuery::parse(q.unwrap_or(""))
    }

    pub fn text(q: Option<&str>) -> &str {
        q.unwrap_or("")
    }

    pub fn needs_tags(&self) -> bool {
        self.terms.iter().any(|t| matches!(t.kind, Kind::Tag(_)))
    }

    pub fn matches(&self, task: &Task, project: &str, tags: &[String]) -> bool {
        self.holds(task, project, Some(tags))
    }

    /// [`Self::matches`] on the terms SQL does not decide (name, `project:`, `#n`): what is left
    /// once a query has kept only the rows its [`Self::statuses`] and [`Self::tags`] let by.
    pub fn matches_rest(&self, task: &Task, project: &str) -> bool {
        self.holds(task, project, None)
    }

    /// The status terms, each as (negated, the statuses it names).
    pub fn statuses(&self) -> impl Iterator<Item = (bool, &[TaskStatus])> {
        self.terms.iter().filter_map(|t| match &t.kind {
            Kind::Status(statuses) => Some((t.negated, statuses.as_slice())),
            _ => None,
        })
    }

    /// The tag terms, each as (negated, the tag's name lowercased).
    pub fn tags(&self) -> impl Iterator<Item = (bool, &str)> {
        self.terms.iter().filter_map(|t| match &t.kind {
            Kind::Tag(name) => Some((t.negated, name.as_str())),
            _ => None,
        })
    }

    /// Whether every term holds; with no `tags`, status and tag terms are taken as holding (SQL
    /// decided them). The task and project names are lowercased at most once each, and only
    /// when a term reads them; a tag is compared without being copied.
    fn holds(&self, task: &Task, project: &str, tags: Option<&[String]>) -> bool {
        let mut name: Option<String> = None;
        let mut project_lower: Option<String> = None;
        self.terms.iter().all(|term| {
            let holds = match (&term.kind, tags) {
                (Kind::Status(_) | Kind::Tag(_), None) => return true,
                (Kind::Status(statuses), Some(_)) => statuses.contains(&task.status),
                (Kind::Tag(wanted), Some(tags)) => tags.iter().any(|t| same_lowercase(t, wanted)),
                (Kind::Project(part), _) => project_lower
                    .get_or_insert_with(|| project.to_lowercase())
                    .contains(part.as_str()),
                (Kind::Name(part), _) => name
                    .get_or_insert_with(|| task.name.to_lowercase())
                    .contains(part.as_str()),
                (Kind::Issue(n), _) => task.github_issue == Some(*n),
            };
            holds != term.negated
        })
    }

    /// Keeps the rows whose task and project name match; tags are read (one query) only when the
    /// query asks about them.
    fn filter<T>(
        &self,
        tags_of: TagsOf,
        rows: Vec<T>,
        view: impl Fn(&T) -> (&Task, &str),
    ) -> Result<Vec<T>> {
        let tags = match self.needs_tags() {
            true => tags_of(&rows.iter().filter_map(|r| view(r).0.id).collect::<Vec<_>>())?,
            false => HashMap::new(),
        };
        Ok(rows
            .into_iter()
            .filter(|row| {
                let (task, project) = view(row);
                let mine = task.id.and_then(|id| tags.get(&id));
                self.matches(task, project, mine.map_or(&[], Vec::as_slice))
            })
            .collect())
    }

    pub fn filter_tasks(
        &self,
        tags_of: TagsOf,
        tasks: Vec<Task>,
        project: &str,
    ) -> Result<Vec<Task>> {
        let rows = tasks.into_iter().map(|t| (project, t)).collect();
        let kept = self.filter(tags_of, rows, |(p, t)| (t, p))?;
        Ok(kept.into_iter().map(|(_, t)| t).collect())
    }

    pub fn filter_named(
        &self,
        tags_of: TagsOf,
        rows: Vec<(String, Task)>,
    ) -> Result<Vec<(String, Task)>> {
        self.filter(tags_of, rows, |(p, t)| (t, p))
    }

    /// The terms SQL decides ([`Self::statuses`] and [`Self::tags`]), for the list queries.
    pub fn sql_part(&self) -> ListFilter<'_> {
        ListFilter {
            statuses: self.statuses().collect(),
            tags: self.tags().collect(),
        }
    }

    /// Of the rows the [`Self::sql_part`] let by, those the other terms match, by project, name
    /// and id: the few that are kept are sorted, not every row read.
    fn keep_rest(&self, rows: Vec<(String, Task)>) -> Vec<(String, Task)> {
        let mut kept: Vec<(String, Task)> = rows
            .into_iter()
            .filter(|(project, task)| self.matches_rest(task, project))
            .collect();
        kept.sort_by(|(a, x), (b, y)| (a, &x.name, x.id).cmp(&(b, &y.name, y.id)));
        kept
    }
}

/// The Tasks tabs' lists: the status and tag terms of a query are a SQL `WHERE`
/// ([`Db::listed_tasks_in`]), name, `project:` and `#n` terms are matched here.
impl Db {
    /// The Tasks tab of group `id` (an organization): the tasks of its projects that `query` lets
    /// by, each with its project's name, by project, name and id.
    pub fn tasks_matching<G: ProjectGroup>(
        &self,
        id: i64,
        query: &TaskQuery,
    ) -> Result<Vec<(String, Task)>> {
        Ok(self.tasks_matching_counted::<G>(id, query)?.0)
    }

    /// [`Self::tasks_matching`] with how many tasks group `id` holds (the tab's badge): the rows
    /// read when SQL filtered none out, else one `COUNT`.
    pub fn tasks_matching_counted<G: ProjectGroup>(
        &self,
        id: i64,
        query: &TaskQuery,
    ) -> Result<(Vec<(String, Task)>, usize)> {
        let filter = query.sql_part();
        let rows = self.listed_tasks_in::<G>(id, &filter)?;
        let total = match filter.is_empty() {
            true => rows.len(),
            false => self.count_tasks_in::<G>(id)?,
        };
        Ok((query.keep_rest(rows), total))
    }

    /// The Tasks tab of a project: its tasks that `query` lets by, by name and id. No tag row of
    /// a task is read, and a listed task comes without its long text (`description`,
    /// `branch_prefix`).
    pub fn project_tasks_matching(&self, project_id: i64, query: &TaskQuery) -> Result<Vec<Task>> {
        let rows = self.listed_project_tasks(project_id, &query.sql_part())?;
        Ok(query
            .keep_rest(rows)
            .into_iter()
            .map(|(_, task)| task)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Table;
    use crate::fixtures;

    fn task(name: &str, status: TaskStatus, issue: Option<i64>) -> Task {
        Task {
            status,
            github_issue: issue,
            ..fixtures::task(1, name)
        }
    }

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn hits(q: &str, t: &Task, project: &str, tag: &[&str]) -> bool {
        TaskQuery::parse(q).matches(t, project, &tags(tag))
    }

    #[test]
    fn words_split_on_blanks_and_keep_quoted_stretches() {
        assert_eq!(words("a  b"), ["a", "b"]);
        assert_eq!(words(r#"tag:"two words" x"#), ["tag:two words", "x"]);
        assert_eq!(words(r#""a b""#), ["a b"]);
        assert_eq!(words(r#"-tag:"a b""#), ["-tag:a b"]);
        assert!(words("   ").is_empty());
    }

    #[test]
    fn the_default_is_open_and_no_query_is_everything() {
        let open = task("a", TaskStatus::Wip, None);
        let done = task("a", TaskStatus::Done, None);
        let default = TaskQuery::of(Some(DEFAULT));
        assert!(default.matches(&open, "p", &[]) && !default.matches(&done, "p", &[]));
        for all in [
            TaskQuery::of(None),
            TaskQuery::of(Some("")),
            TaskQuery::of(Some("is:all")),
        ] {
            assert!(all.matches(&open, "p", &[]) && all.matches(&done, "p", &[]));
        }
        assert!(TaskQuery::of(Some("a")).matches(&done, "p", &[]));
        assert_eq!(TaskQuery::text(None), "");
        assert_eq!(TaskQuery::text(Some("is:open")), "is:open");
    }

    #[test]
    fn statuses() {
        let q = task("a", TaskStatus::Queue, None);
        let w = task("a", TaskStatus::Wip, None);
        let d = task("a", TaskStatus::Done, None);
        assert!(hits("is:queue", &q, "", &[]) && !hits("is:queue", &w, "", &[]));
        assert!(hits("is:wip", &w, "", &[]) && !hits("is:wip", &d, "", &[]));
        assert!(hits("is:done", &d, "", &[]) && !hits("is:done", &q, "", &[]));
        assert!(hits("IS:Open", &w, "", &[]));
        assert!(hits("-is:done", &w, "", &[]) && !hits("-is:done", &d, "", &[]));
    }

    #[test]
    fn tags_are_matched_whole_and_case_insensitively() {
        let t = task("a", TaskStatus::Queue, None);
        assert!(hits("tag:agent", &t, "", &["Agent", "x"]));
        assert!(!hits("tag:age", &t, "", &["Agent"]));
        assert!(hits(r#"tag:"two words""#, &t, "", &["Two Words"]));
        assert!(hits("-tag:agent", &t, "", &["x"]));
        assert!(!hits("-tag:agent", &t, "", &["agent"]));
        assert!(TaskQuery::parse("tag:x").needs_tags());
        assert!(!TaskQuery::parse("is:open x").needs_tags());
    }

    #[test]
    fn project_and_free_text() {
        let t = task("Fix the Login bug", TaskStatus::Queue, Some(12));
        assert!(hits("project:app", &t, "my-App", &[]));
        assert!(!hits("project:web", &t, "my-App", &[]));
        assert!(hits("login", &t, "", &[]));
        assert!(hits("fix bug", &t, "", &[]), "words are ANDed");
        assert!(!hits("fix nothing", &t, "", &[]));
        assert!(hits("-nothing", &t, "", &[]));
        assert!(hits("#12", &t, "", &[]) && !hits("#13", &t, "", &[]));
        assert!(
            hits(r#""the login""#, &t, "", &[]),
            "a quoted phrase is one term"
        );
    }

    #[test]
    fn unknown_terms_are_name_text_never_errors() {
        let t = task("see http://x and foo:bar", TaskStatus::Queue, None);
        assert!(hits("foo:bar", &t, "", &[]));
        assert!(hits(
            "is:weird",
            &task("is:weird", TaskStatus::Queue, None),
            "",
            &[]
        ));
        assert!(!hits("is:weird", &t, "", &[]));
        // bare key with nothing after it is text too
        assert!(hits(
            "tag:",
            &task("x tag: y", TaskStatus::Queue, None),
            "",
            &[]
        ));
        assert_eq!(TaskQuery::parse("-"), TaskQuery::parse(""));
    }

    #[test]
    fn filter_reads_tags_only_when_asked() {
        let db = fixtures::db();
        let project = fixtures::add_project(&db, "p");
        let mut ids = Vec::new();
        for n in ["one", "two"] {
            let mut t = Task::template(project, String::new(), TaskStatus::Queue);
            t.name = n.into();
            ids.push(db.insert(&t).expect("task"));
        }
        let agent = db
            .ids_by_name::<crate::models::Tag>(&["Urgent".to_string()])
            .expect("tag");
        db.set_task_tags(ids[0], &agent).expect("tagged");
        let rows = db.tasks_for_project(project).expect("rows");
        let names = |q: &str| -> Vec<String> {
            TaskQuery::parse(q)
                .filter_tasks(&|ids| db.tag_names_for_tasks(ids), rows.clone(), "p")
                .expect("filtered")
                .into_iter()
                .map(|t| t.name)
                .collect()
        };
        assert_eq!(names("tag:urgent"), ["one"]);
        assert_eq!(names("-tag:urgent"), ["two"]);
        assert_eq!(names(""), ["one", "two"]);
    }

    /// Task 171 R1: organization `acme` with projects `web` (made first) and `app`, tags `X`,
    /// `Ärger` and `Two Words`, and a tagged task of a project outside it; its id and `app`'s.
    fn query_world(db: &Db) -> (i64, i64) {
        use crate::models::{Organization, Settings, Tag};
        let org = db
            .insert(&Organization {
                name: "acme".into(),
                ..Organization::template(&Settings::default())
            })
            .expect("org");
        let project = |name: &str, org: Option<i64>| {
            let mut p = fixtures::project(name);
            p.organization_id = org;
            db.insert(&p).expect("project")
        };
        let (web, app, other) = (
            project("web", Some(org)),
            project("app", Some(org)),
            project("other", None),
        );
        for name in ["X", "Ärger", "Two Words"] {
            db.insert(&Tag {
                id: None,
                name: name.into(),
                color: "#123456".into(),
                description: String::new(),
            })
            .expect("tag");
        }
        // project, name, status, issue, tags
        type Row<'a> = (i64, &'a str, TaskStatus, Option<i64>, &'a [&'a str]);
        let rows: [Row; 7] = [
            (web, "zeta login", TaskStatus::Queue, Some(12), &["X"]),
            (web, "alpha", TaskStatus::Done, None, &["Ärger"]),
            (web, "mid", TaskStatus::Wip, None, &[]),
            (
                app,
                "Login form",
                TaskStatus::Wip,
                None,
                &["X", "Two Words"],
            ),
            (app, "beta", TaskStatus::Queue, None, &["Ärger"]),
            (app, "old", TaskStatus::Done, None, &["X"]),
            (other, "stray", TaskStatus::Queue, None, &["X"]),
        ];
        for (project, name, status, issue, tags) in rows {
            let task = Task {
                status,
                github_issue: issue,
                description: format!("all about {name}"),
                ..fixtures::task(project, name)
            };
            let names: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
            let ids = db.ids_by_name::<Tag>(&names).expect("tags");
            db.save_task(None, &task, &ids).expect("task");
        }
        (org, app)
    }

    /// The Tasks tab's queries and the rows (by name, in order) the organization shows for each.
    const QUERY_TABLE: [(&str, &[&str]); 16] = [
        (
            "",
            &["Login form", "beta", "old", "alpha", "mid", "zeta login"],
        ),
        ("is:open", &["Login form", "beta", "mid", "zeta login"]),
        ("is:done", &["old", "alpha"]),
        ("-is:done", &["Login form", "beta", "mid", "zeta login"]),
        ("tag:x", &["Login form", "old", "zeta login"]),
        ("-tag:x", &["beta", "alpha", "mid"]),
        ("tag:ÄRGER", &["beta", "alpha"]),
        ("tag:nosuch", &[]),
        (
            "-tag:nosuch",
            &["Login form", "beta", "old", "alpha", "mid", "zeta login"],
        ),
        ("tag:x login", &["Login form", "zeta login"]),
        ("is:open -tag:x", &["beta", "mid"]),
        (r#"tag:"two words""#, &["Login form"]),
        ("project:we", &["alpha", "mid", "zeta login"]),
        ("#12", &["zeta login"]),
        ("-#12 is:done", &["old", "alpha"]),
        ("tag:x tag:ärger", &[]),
    ];

    /// The organization's Tasks tab for `q`, by the SQL path (the table was checked against the
    /// old `tasks_in` + `filter_named` first).
    fn org_rows(db: &Db, org: i64, q: &str) -> Vec<String> {
        db.tasks_matching::<crate::models::Organization>(org, &TaskQuery::parse(q))
            .expect("rows")
            .into_iter()
            .map(|(_, t)| t.name)
            .collect()
    }

    /// The project's Tasks tab for `q`, by the SQL path.
    fn project_rows(db: &Db, project: i64, q: &str) -> Vec<String> {
        db.project_tasks_matching(project, &TaskQuery::parse(q))
            .expect("rows")
            .into_iter()
            .map(|t| t.name)
            .collect()
    }

    /// Task 171 R1 (characterisation): status and tag terms filtered in SQL, the rest in Rust,
    /// keep the rows and their order that loading everything then filtering gave, on the
    /// organization's and the project's Tasks tab; a tag term matches Unicode case-insensitively
    /// and one naming no tag matches nothing (negated: everything).
    #[test]
    fn the_sql_filter_keeps_the_rows_and_order_of_load_then_filter() {
        let db = fixtures::db();
        let (org, app) = query_world(&db);
        let in_app = ["Login form", "beta", "old"];
        for (q, expected) in QUERY_TABLE {
            assert_eq!(org_rows(&db, org, q), expected, "organization, q={q:?}");
            let mine: Vec<&str> = expected
                .iter()
                .copied()
                .filter(|n| in_app.contains(n))
                .collect();
            assert_eq!(project_rows(&db, app, q), mine, "project, q={q:?}");
        }
    }

    /// Task 171 R2: the list reads only what a row shows, not the long text of a task.
    #[test]
    fn the_listed_tasks_come_without_their_long_text() {
        let db = fixtures::db();
        let (org, app) = query_world(&db);
        let query = TaskQuery::parse("");
        let listed = db
            .tasks_matching::<crate::models::Organization>(org, &query)
            .expect("rows")
            .into_iter()
            .map(|(_, t)| t)
            .chain(db.project_tasks_matching(app, &query).expect("rows"));
        let mut seen = 0;
        for task in listed {
            seen += 1;
            let stored = db.get::<Task>(task.id()).expect("read").expect("row");
            assert!(!stored.description.is_empty());
            assert_eq!(
                task.description, "",
                "{} came with its description",
                task.name
            );
            assert_eq!(
                (task.name, task.status, task.github_issue, task.project_id),
                (
                    stored.name,
                    stored.status,
                    stored.github_issue,
                    stored.project_id
                )
            );
        }
        assert_eq!(seen, 9);
    }

    /// Task 171 R3: `matches` agrees with a plain reference (lowercase everything, compare) on
    /// names, projects and tags, non-ASCII included; the matcher's allocations are for review.
    #[test]
    fn matches_agrees_with_the_reference_on_unicode() {
        let reference = |q: &str, task: &Task, project: &str, tags: &[String]| -> bool {
            let mut all = true;
            for word in words(q) {
                let (negated, word) = match word.strip_prefix('-') {
                    Some(rest) if !rest.is_empty() => (true, rest.to_string()),
                    _ => (false, word.clone()),
                };
                let lower = word.to_lowercase();
                let holds = if let Some(tag) = lower.strip_prefix("tag:") {
                    tags.iter().any(|t| t.to_lowercase() == tag)
                } else if let Some(part) = lower.strip_prefix("project:") {
                    project.to_lowercase().contains(part)
                } else {
                    task.name.to_lowercase().contains(&lower)
                };
                all &= holds != negated;
            }
            all
        };
        let tasks = [
            task("Ärger mit Öl", TaskStatus::Queue, None),
            task("CAFÉ crème", TaskStatus::Queue, None),
            task("plain ascii", TaskStatus::Queue, None),
        ];
        let tag_sets = [tags(&["ÄRGER"]), tags(&["Café", "x"]), tags(&[])];
        let projects = ["Straße", "WEB", "app"];
        for q in [
            "ärger",
            "ÄRGER öl",
            "café",
            "-crème",
            "tag:ärger",
            "tag:CAFÉ",
            "-tag:café",
            "project:STRASSE",
            "project:straße",
            "project:web ascii",
            "tag:x -ärger",
        ] {
            for t in &tasks {
                for tags in &tag_sets {
                    for p in projects {
                        assert_eq!(
                            TaskQuery::parse(q).matches(t, p, tags),
                            reference(q, t, p, tags),
                            "q={q:?} task={:?} project={p:?} tags={tags:?}",
                            t.name
                        );
                    }
                }
            }
        }
    }
}
