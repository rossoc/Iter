//! The URLs of the pages, built in one place so no call site concatenates
//! a path by hand.

use chrono::NaiveDate;
use iter_core::{front::query::DEFAULT, reporting::fmt_date, text::percent_encode};

pub fn page_url(base: &str, params: &[(&str, Option<&str>)]) -> String {
    let mut url = base.to_string();
    let mut sep = if base.contains('?') { '&' } else { '?' };
    for (key, value) in params {
        if let Some(value) = value {
            url.push(sep);
            url.push_str(key);
            url.push('=');
            url.push_str(&encode(value));
            sep = '&';
        }
    }
    url
}

// The query parameters' names and the values the pages test, written once (task 176): the views'
// fields, the URL builders below and the readers all name them from here.

/// `?side=off`: a board's side column is folded ([`is_folded`]).
pub const SIDE: &str = "side";
pub const FOLDED: &str = "off";
/// `?pick=<task>`: a board page in pick mode.
pub const PICK: &str = "pick";
/// `?moved=<task>`: a board page after a pick moved the card.
pub const MOVED: &str = "moved";
/// `?new=`: the pop-up open over a page, one of the `NEW_*` values.
pub const NEW: &str = "new";
pub const NEW_TASK: &str = "task";
pub const NEW_PROJECT: &str = "project";
pub const NEW_SESSION: &str = "session";
pub const NEW_NOTE: &str = "note";
pub const NEW_AGENT: &str = "agent";
pub const NEW_INSTRUCTION: &str = "instruction";
/// `?tab=`: the tab of a page with tabs.
pub const TAB: &str = "tab";
/// `?q=`: a list's search.
pub const Q: &str = "q";
/// `?from=` / `?to=`: a report's or retrospective's period.
pub const FROM: &str = "from";
pub const TO: &str = "to";
/// `?date=`: a board's day.
pub const DATE: &str = "date";

/// Whether a board's `?side=` folds its side column: only [`FOLDED`] does.
pub fn is_folded(side: Option<&str>) -> bool {
    side == Some(FOLDED)
}

fn encode(value: &str) -> String {
    percent_encode(value, b"-._~")
}

pub const SETTINGS: &str = "/settings";

pub const BOARDS: &str = "/boards";

/// The organizations with their projects (the home before the chat took `/`).
pub const PROJECTS: &str = "/projects";

pub fn org_url(id: i64) -> String {
    format!("/org/{id}")
}

pub fn project_url(id: i64) -> String {
    format!("/project/{id}")
}

pub fn task_url(id: i64) -> String {
    format!("/task/{id}")
}

pub fn edit_url(url: &str) -> String {
    format!("{url}/edit")
}

pub fn org_edit_url(id: i64) -> String {
    edit_url(&org_url(id))
}

pub fn task_edit_url(id: i64) -> String {
    edit_url(&task_url(id))
}

pub fn project_edit_url(id: i64) -> String {
    edit_url(&project_url(id))
}

pub fn board_url(id: i64) -> String {
    format!("/board/{id}")
}

pub fn board_day_url(id: i64, day: NaiveDate) -> String {
    page_url(&board_url(id), &[(DATE, Some(&fmt_date(day)))])
}

/// `side=off` when `folded`: every link of a board keeps it, so the column stays as it was left.
pub fn with_side(url: String, folded: bool) -> String {
    if !folded {
        return url;
    }
    let (base, fragment) = match url.split_once('#') {
        Some((base, fragment)) => (base, Some(fragment)),
        None => (url.as_str(), None),
    };
    let folded = page_url(base, &[(SIDE, Some(FOLDED))]);
    match fragment {
        Some(fragment) => format!("{folded}#{fragment}"),
        None => folded,
    }
}

pub fn board_matrix_url(id: i64) -> String {
    format!("{}/matrix", board_url(id))
}

pub fn board_info_url(id: i64) -> String {
    format!("{}/info", board_url(id))
}

/// A board's Retrospective tab (task 152); `period` (its start) is `?from=`, none this period.
pub fn board_retro_url(id: i64, period: Option<NaiveDate>) -> String {
    let from = period.map(fmt_date);
    page_url(
        &format!("{}/retrospective", board_url(id)),
        &[(FROM, from.as_deref())],
    )
}

pub fn board_schedule_url(id: i64) -> String {
    format!("{}/schedule", board_url(id))
}

pub fn board_edit_url(id: i64) -> String {
    edit_url(&board_url(id))
}

/// Every link into the Tasks tab spells out the default search (`iter_core::front::query::DEFAULT`), since a list with no `q` is unfiltered.
pub fn tasks_tab_url(base: &str) -> String {
    tasks_list_url(base, Some(DEFAULT))
}

/// `None` (what an emptied search box sends) is no filter at all.
pub fn tasks_list_url(base: &str, q: Option<&str>) -> String {
    page_url(base, &[(TAB, Some("tasks")), (Q, q)])
}

fn tab(base: &str, name: &str) -> String {
    page_url(base, &[(TAB, Some(name))])
}

/// An organization's or project's Info tab; the bare URL is its Tasks tab (design/04 P2).
pub fn info_tab_url(base: &str) -> String {
    tab(base, "info")
}

pub fn notes_tab_url(base: &str) -> String {
    tab(base, "notes")
}

pub fn sessions_tab_url(base: &str) -> String {
    tab(base, "sessions")
}

pub fn projects_tab_url(base: &str) -> String {
    tab(base, "projects")
}

pub fn instructions_url() -> String {
    "/instructions".to_string()
}

pub fn instruction_url(name: &str, project: Option<i64>) -> String {
    let project = project.map(|p| p.to_string());
    page_url(
        &format!("/instruction/{}", encode(name)),
        &[("project", project.as_deref())],
    )
}

pub fn agent_tab_url(base: &str) -> String {
    tab(base, "agent")
}

pub fn wiki_tab_url(base: &str) -> String {
    tab(base, "wiki")
}

/// The URL builder and the route read the same words from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WikiAction {
    Accept,
    Revert,
    Ingest,
}

impl WikiAction {
    pub fn as_str(self) -> &'static str {
        match self {
            WikiAction::Accept => "accept",
            WikiAction::Revert => "revert",
            WikiAction::Ingest => "ingest",
        }
    }
}

impl std::str::FromStr for WikiAction {
    type Err = String;

    fn from_str(word: &str) -> Result<Self, String> {
        [WikiAction::Accept, WikiAction::Revert, WikiAction::Ingest]
            .into_iter()
            .find(|a| a.as_str() == word)
            .ok_or_else(|| format!("'{word}' is not an action"))
    }
}

pub fn wiki_action_url(project_id: i64, action: WikiAction) -> String {
    format!("{}/wiki/{}", project_url(project_id), action.as_str())
}

pub fn task_step_url(id: i64, step: &str) -> String {
    page_url(
        &task_url(id),
        &[(TAB, Some("agent")), ("step", Some(step))],
    )
}

pub fn plan_step_url(id: i64, step: &str) -> String {
    format!("{}/plan/{}", task_url(id), encode(step))
}

/// Which folder of a task a file is in: notes are written by hand and edited here, sketches are the agents' and read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskFile {
    Note,
    Sketch,
}

impl TaskFile {
    pub fn folder(self) -> &'static str {
        match self {
            TaskFile::Note => "notes",
            TaskFile::Sketch => "sketches",
        }
    }
}

/// The page of a task's note or sketch (`/task/{id}/notes/{name}`).
pub fn task_file_url(id: i64, kind: TaskFile, name: &str) -> String {
    format!("{}/{}/{}", task_url(id), kind.folder(), encode(name))
}

/// The tab of a task note's page; the Info tab is the bare URL.
pub fn task_file_tab_url(id: i64, kind: TaskFile, name: &str, tab: NoteTab) -> String {
    let tab = (tab != NoteTab::Info).then(|| tab.as_str());
    page_url(&task_file_url(id, kind, name), &[(TAB, tab)])
}

pub fn runs_url(id: i64) -> String {
    format!("{}/runs", task_url(id))
}

pub fn agents_url() -> String {
    "/agents".to_string()
}

pub fn agent_url(id: i64, n: u32) -> String {
    format!("/agent/{id}/{n}")
}

pub fn run_post_url(id: i64, n: u32) -> String {
    format!("{}/{n}", runs_url(id))
}

/// The URL and the routes (`pages/agent/task_runs.rs`) read the same words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    Run,
    Cancel,
}

impl RunAction {
    pub fn as_str(self) -> &'static str {
        match self {
            RunAction::Run => "run",
            RunAction::Cancel => "cancel",
        }
    }
}

pub fn run_action_url(id: i64, n: u32, action: RunAction) -> String {
    format!("{}/{}", run_post_url(id, n), action.as_str())
}

pub fn note_url(base: &str, day: NaiveDate) -> String {
    format!("{base}/notes/{}", fmt_date(day))
}

/// The one place the names are spelled: `url::note_tab_url` and the parser both go through here.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum NoteTab {
    #[default]
    Info,
    Edit,
}

impl NoteTab {
    pub const ALL: [NoteTab; 2] = [NoteTab::Info, NoteTab::Edit];

    pub fn as_str(self) -> &'static str {
        match self {
            NoteTab::Info => "info",
            NoteTab::Edit => "edit",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            NoteTab::Info => "Info",
            NoteTab::Edit => "Edit",
        }
    }

    pub fn of(tab: Option<&str>) -> NoteTab {
        tab.and_then(|t| t.parse().ok()).unwrap_or_default()
    }
}

impl std::str::FromStr for NoteTab {
    type Err = ();

    fn from_str(text: &str) -> Result<NoteTab, ()> {
        NoteTab::ALL
            .into_iter()
            .find(|t| t.as_str() == text)
            .ok_or(())
    }
}

pub fn note_tab_url(base: &str, day: NaiveDate, tab: NoteTab) -> String {
    let name = (tab != NoteTab::Info).then(|| tab.as_str());
    page_url(&note_url(base, day), &[(TAB, name)])
}

pub fn notes_today_url(base: &str) -> String {
    format!("{base}/notes/today")
}

/// Where the New task form posts.
pub const NEW_TASK_URL: &str = "/task/new";

pub fn quick_board_project_url(id: i64) -> String {
    format!("{}/project/quick", board_url(id))
}

pub fn quick_project_url(id: i64) -> String {
    format!("{}/project/quick", org_url(id))
}

pub fn project_tasks_url(id: i64) -> String {
    tasks_tab_url(&project_url(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_url_skips_none_and_encodes() {
        assert_eq!(page_url("/org/1", &[("tab", None)]), "/org/1");
        assert_eq!(
            page_url(
                "/org/1",
                &[("tab", Some("report")), ("from", Some("")), ("to", None)]
            ),
            "/org/1?tab=report&from="
        );
        assert_eq!(
            page_url("/a?x=1", &[("y", Some("a b&c"))]),
            "/a?x=1&y=a%20b%26c"
        );
    }

    #[test]
    fn step_urls_open_the_agent_tab_and_post_to_the_step() {
        assert_eq!(task_step_url(5, "s3"), "/task/5?tab=agent&step=s3");
        assert_eq!(plan_step_url(5, "s3"), "/task/5/plan/s3");
        assert_eq!(instruction_url("fix", None), "/instruction/fix");
        assert_eq!(
            instruction_url("fix", Some(3)),
            "/instruction/fix?project=3"
        );
        assert_eq!(projects_tab_url("/org/3"), "/org/3?tab=projects");
        assert_eq!(runs_url(5), "/task/5/runs");
        assert_eq!(agent_url(5, 2), "/agent/5/2");
        assert_eq!(agents_url(), "/agents");
        assert_eq!(
            run_action_url(5, 2, RunAction::Cancel),
            "/task/5/runs/2/cancel"
        );
        assert_eq!(wiki_tab_url("/task/5"), "/task/5?tab=wiki");
        assert_eq!(
            wiki_action_url(5, WikiAction::Accept),
            "/project/5/wiki/accept"
        );
        for action in [WikiAction::Accept, WikiAction::Revert, WikiAction::Ingest] {
            assert_eq!(action.as_str().parse(), Ok(action));
        }
        assert!("explode".parse::<WikiAction>().is_err());
        // whatever the id, it is one path segment
        assert_eq!(plan_step_url(5, "a/b c"), "/task/5/plan/a%2Fb%20c");
    }

    #[test]
    fn entity_urls() {
        assert_eq!(org_url(3), "/org/3");
        assert_eq!(project_url(4), "/project/4");
        assert_eq!(task_url(5), "/task/5");
        assert_eq!(edit_url(&org_url(3)), "/org/3/edit");
        assert_eq!(org_edit_url(3), "/org/3/edit");
        assert_eq!(task_edit_url(5), "/task/5/edit");
        assert_eq!(project_edit_url(4), "/project/4/edit");
        assert_eq!(board_url(2), "/board/2");
        assert_eq!(board_matrix_url(2), "/board/2/matrix");
        let day = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
        assert_eq!(board_day_url(2, day), "/board/2?date=2026-09-05");
        assert_eq!(board_info_url(2), "/board/2/info");
        assert_eq!(board_edit_url(2), "/board/2/edit");
        assert_eq!(board_schedule_url(2), "/board/2/schedule");
        assert_eq!(board_retro_url(2, None), "/board/2/retrospective");
        assert_eq!(
            board_retro_url(2, Some(day)),
            "/board/2/retrospective?from=2026-09-05"
        );
        assert_eq!(tasks_tab_url("/org/3"), "/org/3?tab=tasks&q=is%3Aopen");
        assert_eq!(project_tasks_url(4), "/project/4?tab=tasks&q=is%3Aopen");
        assert_eq!(tasks_list_url("/org/3", None), "/org/3?tab=tasks");
        assert_eq!(
            tasks_list_url("/org/3", Some("is:done tag:x")),
            "/org/3?tab=tasks&q=is%3Adone%20tag%3Ax"
        );
        assert_eq!(quick_project_url(3), "/org/3/project/quick");
        assert_eq!(quick_board_project_url(2), "/board/2/project/quick");
    }

    #[test]
    fn the_nav_links_to_the_boards() {
        assert_eq!(super::super::ui::frame::NAV[0].1, PROJECTS);
        assert_eq!(super::super::ui::frame::NAV[1].1, BOARDS);
        assert_eq!(super::super::ui::frame::NAV[2].1, agents_url());
        assert_eq!(super::super::ui::frame::NAV[4].1, SETTINGS);
    }

    #[test]
    fn note_tab_urls_name_the_tab() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 29).unwrap();
        assert_eq!(
            note_tab_url("/org/1", d, NoteTab::Info),
            "/org/1/notes/2026-10-29"
        );
        assert_eq!(
            note_tab_url("/org/1", d, NoteTab::Edit),
            "/org/1/notes/2026-10-29?tab=edit"
        );
    }

    #[test]
    fn note_tab_names_round_trip() {
        for tab in NoteTab::ALL {
            assert_eq!(tab.as_str().parse(), Ok(tab));
            assert_eq!(NoteTab::of(Some(tab.as_str())), tab);
        }
        assert_eq!(NoteTab::of(None), NoteTab::Info);
        assert_eq!(NoteTab::of(Some("bogus")), NoteTab::Info);
    }

    /// Characterisation: a query value keeps only `-._~` and letters and
    /// digits; the other marks `encodeURIComponent` keeps (`!*'()`) and `/` are encoded.
    #[test]
    fn a_query_value_keeps_only_the_rfc_unreserved_characters() {
        assert_eq!(encode("a b/c"), "a%20b%2Fc");
        assert_eq!(encode("-._~"), "-._~");
        assert_eq!(encode("!*'()"), "%21%2A%27%28%29");
        assert_eq!(encode("é&=+"), "%C3%A9%26%3D%2B");
        assert_eq!(encode(""), "");
    }
}
