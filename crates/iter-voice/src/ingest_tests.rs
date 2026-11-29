//! V7 of task 344, round 3 finding 4: a closed conversation is ingested into the wiki of each
//! project the agent says it was about. At close the agent answers with project names, one per
//! line; the lines that equal a known project (any case, spaces around trimmed) count, nothing
//! else does (prose, unknown names). With none: the current project, else none (the command is
//! printed). The word matcher over the transcript (`targets`) is gone: "notes" said in passing no
//! longer sends a conversation to a project called notes.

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
        sorted(chosen(
            &names(&["Iter", "  home lab "]),
            &projects,
            Some("garden")
        )),
        ["home lab", "iter"]
    );
}

/// A name iter does not know is ignored; the known ones still count.
#[test]
fn an_unknown_name_is_ignored() {
    let projects = names(&["iter", "garden"]);
    assert_eq!(
        chosen(&names(&["iter", "kitchen"]), &projects, None),
        ["iter"]
    );
}

/// Each project once, however many times the agent says it.
#[test]
fn each_project_gets_it_once() {
    let projects = names(&["iter", "garden"]);
    assert_eq!(
        chosen(&names(&["garden", "Garden", "GARDEN"]), &projects, None),
        ["garden"]
    );
}

/// haiku may answer in prose: a line that is not exactly a name is no name, even if a project's
/// name is inside it. With nothing named, the current project, else none.
#[test]
fn prose_names_nothing_and_falls_back_to_the_current_project() {
    let projects = names(&["iter", "garden"]);
    let prose = names(&["The conversation was about iter and the garden."]);
    assert_eq!(chosen(&prose, &projects, Some("garden")), ["garden"]);
    assert!(chosen(&prose, &projects, None).is_empty());
}

/// No answer (no agent, or the closing turn failed): the current project, else none.
#[test]
fn no_answer_falls_back_to_the_current_project_then_to_none() {
    let projects = names(&["iter", "garden"]);
    assert_eq!(chosen(&[], &projects, Some("iter")), ["iter"]);
    assert!(chosen(&[], &projects, None).is_empty());
}

/// A project whose name is a common word gets the ingest only when the agent names it: the
/// answer decides, not the words in the transcript.
#[test]
fn a_common_word_counts_only_as_the_agents_answer() {
    let projects = names(&["notes", "iter"]);
    assert_eq!(chosen(&names(&["iter"]), &projects, None), ["iter"]);
    assert_eq!(chosen(&names(&["notes"]), &projects, None), ["notes"]);
}
