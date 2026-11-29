//! V7 of task 344, round 3 finding 4: a closed conversation is ingested into the wiki of each
//! project the agent says it was about. At close the agent answers with project names, one per
//! line; the lines that equal a known project (any case, spaces around trimmed) count, nothing
//! else does (prose, unknown names). The word matcher over the transcript (`targets`) is gone:
//! "notes" said in passing no longer sends a conversation to a project called notes.
//!
//! Round 4, s34: an ingest only when it is worth a run. The user saw a test ("Hello, can you hear
//! me?") about to be ingested into iter, the current project. So there is no fallback to the
//! current project any more: with no name from the agent (chit-chat, a failed closing turn, or
//! `--no-agent`, which asks nothing) nothing is chosen and the command is only printed. This
//! replaces the two round 3 tests that pinned the fallback.

use crate::ingest::chosen;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

/// The lines that are project names get the ingest, written as the project is named, whatever
/// case the agent used.
#[test]
fn the_names_the_agent_gives_get_the_ingest() {
    let projects = names(&["iter", "garden", "home lab"]);
    assert_eq!(
        sorted(chosen(&names(&["Iter", "  home lab "]), &projects)),
        ["home lab", "iter"]
    );
}

/// A name iter does not know is ignored; the known ones still count.
#[test]
fn an_unknown_name_is_ignored() {
    let projects = names(&["iter", "garden"]);
    assert_eq!(chosen(&names(&["iter", "kitchen"]), &projects), ["iter"]);
}

/// Each project once, however many times the agent says it.
#[test]
fn each_project_gets_it_once() {
    let projects = names(&["iter", "garden"]);
    assert_eq!(
        chosen(&names(&["garden", "Garden", "GARDEN"]), &projects),
        ["garden"]
    );
}

/// haiku may answer in prose: a line that is not exactly a name is no name, even if a project's
/// name is inside it, and then nothing is chosen.
#[test]
fn prose_names_nothing() {
    let projects = names(&["iter", "garden"]);
    let prose = names(&["The conversation was about iter and the garden."]);
    assert!(chosen(&prose, &projects).is_empty());
}

/// s34: a conversation the agent says was about no project (a test, chit-chat: an empty answer,
/// or a line like "None.") starts no ingest, whatever project the user stands in.
#[test]
fn an_answer_of_no_project_starts_nothing() {
    let projects = names(&["iter", "garden"]);
    assert!(chosen(&[], &projects).is_empty());
    assert!(chosen(&names(&["None."]), &projects).is_empty());
    assert!(chosen(&names(&["none"]), &projects).is_empty());
}

/// s34: with `--no-agent` nobody is asked, so the loop closes with no lines and nothing is
/// chosen: the command is printed, never run (see also
/// `listen_tests::without_a_brain_the_turns_are_only_written`, which pins the empty lines).
#[test]
fn without_the_agent_nothing_is_chosen() {
    let projects = names(&["iter"]);
    let no_lines: Vec<String> = Vec::new();
    assert!(chosen(&no_lines, &projects).is_empty());
}

/// A project whose name is a common word gets the ingest only when the agent names it: the
/// answer decides, not the words in the transcript.
#[test]
fn a_common_word_counts_only_as_the_agents_answer() {
    let projects = names(&["notes", "iter"]);
    assert_eq!(chosen(&names(&["iter"]), &projects), ["iter"]);
    assert_eq!(chosen(&names(&["notes"]), &projects), ["notes"]);
}
