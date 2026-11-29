//! V7 of task 344: a closed conversation is ingested into the wiki of each project whose name
//! the transcript says as a word, else the current project, else none (the command is printed).

use crate::ingest::targets;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// A project named in the transcript gets it, whatever the case whisper wrote it in.
#[test]
fn a_project_named_as_a_word_gets_the_transcript() {
    let projects = names(&["iter", "garden", "home lab"]);
    let text = "# 2026-11-29 14:05\n\n- 14:05:12 Make a task in Iter to fix the menu.\n";
    assert_eq!(targets(text, &projects, Some("garden")), ["iter"]);
}

/// Inside another word is no mention: "iteration" does not name `iter`.
#[test]
fn a_name_inside_another_word_is_no_mention() {
    let projects = names(&["iter", "app"]);
    let text = "- 10:00:00 The next iteration of the happy path.\n";
    assert!(targets(text, &projects, None).is_empty());
}

/// Several projects named: each, once, in the order of the project list.
#[test]
fn every_project_named_gets_it_once() {
    let projects = names(&["iter", "garden", "my-app"]);
    let text = "- 10:00:00 In my-app and in garden.\n- 10:01:00 Garden again, and MY-APP.\n";
    assert_eq!(targets(text, &projects, Some("iter")), ["garden", "my-app"]);
}

/// A name of two words matches the two words, with any spacing a line gives.
#[test]
fn a_name_of_two_words_matches_them_together() {
    let projects = names(&["home lab", "lab"]);
    assert_eq!(
        targets("- 09:00:00 The Home Lab server is down.\n", &projects, None),
        ["home lab"]
    );
}

/// No project named: the current one (the tmux session's), else nothing.
#[test]
fn no_name_falls_back_to_the_current_project_then_to_none() {
    let projects = names(&["iter", "garden"]);
    let text = "- 10:00:00 Remind me to call the plumber.\n";
    assert_eq!(targets(text, &projects, Some("garden")), ["garden"]);
    assert!(targets(text, &projects, None).is_empty());
}
