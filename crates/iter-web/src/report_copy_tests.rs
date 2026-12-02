//! Task 171 R5: the Report tab sends its task list once. The Share pop-up's form no longer
//! repeats the status list (`data-status`); its Copy builds that text from the rendered rows in
//! `pages/org/org.js`, run under node against `tests/org_js/harness.js` (skipped, and says so,
//! when `node` is not installed).

use super::toast_tests::{get, isolated_in};
use iter_core::{
    config::config,
    db::Db,
    fixtures::{self, dt},
    models::{Organization, Settings, Task, TaskStatus},
};
use std::{io::ErrorKind, path::PathBuf, process::Command};

fn harness() -> (PathBuf, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    (
        dir.join("tests/org_js/harness.js"),
        dir.join("src/pages/org/org.js"),
    )
}

/// Runs one scenario of the harness against `org.js`; passes when it prints `ok`.
fn scenario(name: &str) {
    let (harness, script) = harness();
    let out = match Command::new("node")
        .arg(&harness)
        .arg(&script)
        .arg(name)
        .output()
    {
        Ok(out) => out,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("node is not installed: the org.js scenario {name} is skipped");
            return;
        }
        Err(e) => panic!("node runs: {e}"),
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.trim_end().ends_with("ok"),
        "org.js, {name}:\n{stdout}{stderr}"
    );
}

const SCENARIOS: [&str; 2] = [
    "the_status_copy_is_built_from_the_rows",
    "the_worklog_copy_is_the_form_text",
];

/// The harness has exactly the scenarios below, so none is left without a test.
#[test]
fn every_scenario_of_the_org_harness_has_a_test() {
    let (harness, script) = harness();
    let Ok(out) = Command::new("node")
        .arg(&harness)
        .arg(&script)
        .arg("--list")
        .output()
    else {
        eprintln!("node is not installed: skipped");
        return;
    };
    let mut listed: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    listed.sort();
    let mut tested = SCENARIOS.map(str::to_string).to_vec();
    tested.sort();
    assert_eq!(listed, tested);
}

/// R5: Copy with the "Status list" format copies what `status_list` wrote, built from the
/// report's rows. Fails today: the form carries no `data-status` in the harness, so "" is copied.
#[test]
fn the_status_copy_is_built_from_the_rows() {
    scenario("the_status_copy_is_built_from_the_rows");
}

/// Guard: the worklog is still copied from the form. Passes today.
#[test]
fn the_worklog_copy_is_the_form_text() {
    scenario("the_worklog_copy_is_the_form_text");
}

/// R5: the Report tab with the Share pop-up open holds the status list in no attribute: the
/// rows show each task, the form does not repeat them. Fails today: `data-status` is there.
#[test]
fn the_share_form_does_not_repeat_the_status_list() {
    let name = "the_share_form_does_not_repeat_the_status_list";
    if isolated_in(module_path!(), name, None) {
        return;
    }
    let db = Db::open(config().db_path().expect("a scratch database path")).expect("opens");
    let org = db
        .insert(&Organization {
            name: "acme".into(),
            ..Organization::template(&Settings::default())
        })
        .expect("organization inserts");
    let mut p = fixtures::project("app");
    p.organization_id = Some(org);
    let project = db.insert(&p).expect("project inserts");
    let task = db
        .insert(&Task {
            status: TaskStatus::Wip,
            ..fixtures::task(project, "Quokka task")
        })
        .expect("task inserts");
    fixtures::add_session(
        &db,
        task,
        dt("2026-09-04 09:00"),
        Some(dt("2026-09-04 10:00")),
    );
    let page = get(&format!(
        "/org/{org}?tab=report&from=2026-09-04&to=2026-09-04&share=1"
    ));
    assert_eq!(page.status.as_u16(), 200, "{}", page.body);
    let form = page
        .body
        .find(r#"class="form sharing""#)
        .map(|at| &page.body[page.body[..at].rfind('<').expect("the form tag")..])
        .expect("the Share pop-up is open");
    let tag = &form[..form.find('>').expect("the tag closes")];
    assert!(
        !tag.contains("data-status"),
        "the form repeats the status list: {tag}"
    );
    assert!(
        !page.body.contains("Quokka task: work in progress"),
        "a status line is in the page"
    );
    assert!(page.body.contains("Quokka task"), "the rows show the task");
}
