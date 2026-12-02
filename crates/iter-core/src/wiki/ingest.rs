//! Turning notes into wiki pages: pending notes, the ingest prompts, and the `ingest` setting. The caller runs the agent.
//! The setting lives in `wiki/settings.yaml` of the project or its organization (inherited).

use super::check::{Dirty, dirty_notes};
use super::graph::{Level, Wiki};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Manual,
    OnTaskStart,
    OnTaskDone,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Manual => "manual",
            Mode::OnTaskStart => "on_task_start",
            Mode::OnTaskDone => "on_task_done",
        }
    }
}

#[derive(Deserialize, Default)]
struct Settings {
    ingest: Option<Mode>,
}

/// The mode of the first of `levels` (innermost first) that sets one, else `Manual`; an unreadable settings file is skipped and its reason returned.
pub fn mode(levels: &[Level]) -> (Mode, Vec<String>) {
    let mut problems = Vec::new();
    for level in levels {
        let path = level.dir.join("wiki").join("settings.yaml");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        match serde_yaml::from_str::<Settings>(&text) {
            Ok(Settings { ingest: Some(mode) }) => return (mode, problems),
            Ok(_) => {}
            Err(e) => problems.push(format!("{}: {e}", path.display())),
        }
    }
    (Mode::Manual, problems)
}

#[derive(Debug, PartialEq)]
pub struct Waiting {
    /// As the wiki writes it, from the project level (`2026-10-27`).
    pub id: String,
    pub path: PathBuf,
    pub why: Dirty,
}

/// Project-level notes no page was made from since they changed, oldest name first.
pub fn waiting(wiki: &Wiki) -> Vec<Waiting> {
    let mut out: Vec<Waiting> = dirty_notes(wiki)
        .into_iter()
        .filter(|(i, _)| wiki.nodes[*i].level == 0)
        .map(|(i, why)| Waiting {
            id: wiki.id(i, 0),
            path: wiki.nodes[i].path.clone(),
            why,
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub struct Job<'a> {
    pub project: &'a str,
    pub notes_dir: &'a Path,
    /// Flags pointing `iter wiki` at this project (`--project app`), shell-quoted.
    pub scope: &'a str,
    /// `YYYY-MM-DDTHH:MM:SS`, local time: what `updated` is set to.
    pub now: &'a str,
    pub schema: &'a str,
}

fn fill(template: &str, job: &Job, extra: &[(&str, String)]) -> String {
    let own = [
        ("project", job.project.to_string()),
        // the project as one shell word, for the commands the prompt gives (`iter task new`)
        ("project.arg", crate::process::shell_word(job.project)),
        ("notes.dir", job.notes_dir.display().to_string()),
        ("wiki.dir", job.notes_dir.join("wiki").display().to_string()),
        ("now", job.now.to_string()),
        ("scope", job.scope.to_string()),
    ];
    let pairs = own
        .into_iter()
        .chain(extra.iter().map(|(k, v)| (*k, v.clone())));
    let text = pairs.fold(template.to_string(), |text, (key, value)| {
        text.replace(&format!("{{{{{key}}}}}"), &value)
    });
    // last, so nothing in the rules is read as a placeholder
    text.replace("{{schema}}", job.schema)
}

/// The prompt that ingests `notes`; `task` (`<project>/<task>`) is a finished task whose sketches,
/// notes and commits are read as sources too; `transcript` is a conversation of `iter listen`, a
/// second source where the notes win. Every source is named by the command or file that reads it.
pub fn ingest_prompt(
    job: &Job,
    notes: &[Waiting],
    task: Option<&str>,
    transcript: Option<&Path>,
) -> String {
    let dirty = if notes.is_empty() {
        match transcript {
            Some(_) => "(none: only the transcript below)".to_string(),
            None => "(none: only the task below)".to_string(),
        }
    } else {
        notes
            .iter()
            .map(|n| {
                let why = match n.why {
                    Dirty::New => "new",
                    Dirty::Changed => "changed since it was ingested",
                };
                format!(
                    "- `{}` ({why}): `iter note read {}`",
                    n.id,
                    crate::process::shell_word(&n.id)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let extra = match task {
        Some(task) => {
            let t = crate::process::shell_word(task);
            format!(
                "\n### The task {t}\n\n\
                 The task is finished. Keep what the project should remember: decisions and their \
                 reasons, causes, dead ends.\n\n\
                 - Its sketches, the working memory of the agents that did it: \
                 `iter note sketch list --task {t}`, then `iter note sketch read <name> --task {t}`.\n\
                 - Its notes, the user's: `iter note task list --task {t}`, then \
                 `iter note task read <name> --task {t}`.\n\
                 - Its commits: the short shas under `## Commits` in the sketch `result`; read \
                 each with `git show --stat <sha>` (what changed where; the message says why).\n\n\
                 The wiki cannot see a task's files, so a page made from one must not name it \
                 in `source` (that would be a dangling reference): say in the body which task \
                 and which sketch or commit it comes from, and leave `source` for the notes.\n"
            )
        }
        None => String::new(),
    };
    let extra = match transcript {
        Some(path) => extra + &transcript_section(path),
        None => extra,
    };
    // sorting a daily note's ideas into pages and tasks: only when there is one (or a
    // conversation) to sort, not for a task alone
    let sort = if notes.is_empty() && transcript.is_none() {
        ""
    } else {
        include_str!("prompts/ingest_sort.md")
    };
    let template = include_str!("prompts/ingest.md").replace("{{sort}}\n", sort);
    fill(
        &number_steps(&template),
        job,
        &[("dirty", dirty), ("extra", extra)],
    )
}

/// The template's steps are written `#. `: each such line gets the next number, so a step left
/// out leaves no gap.
fn number_steps(template: &str) -> String {
    let mut n = 0;
    template
        .split_inclusive('\n')
        .map(|line| match line.strip_prefix("#. ") {
            Some(rest) => {
                n += 1;
                format!("{n}. {rest}")
            }
            None => line.to_string(),
        })
        .collect()
}

/// The section of [`ingest_prompt`] for a voice transcript: what the user said aloud to
/// `iter listen`, one timestamped line per turn.
fn transcript_section(path: &Path) -> String {
    format!(
        "\n### The transcript\n\n\
         `{}` is what the user said aloud to `iter listen` in one conversation, one timestamped \
         line per turn (only the user's words: the assistant's replies are not in it). Read it \
         with your Read tool. Speech is a second source: whisper mishears names, and a spoken \
         thought is less settled than a written one, so where it and a note disagree, the notes \
         win. Keep what the project should remember: decisions, ideas, problems, new work.\n\n\
         The wiki cannot see the transcripts folder, so a page made from it must not name it in \
         `source` (that would be a dangling reference): say in the body that it comes from a \
         conversation of that day, and leave `source` for the notes.\n",
        path.display()
    )
}

pub fn concept_prompt(job: &Job, name: &str, ideas: &[String]) -> String {
    let list = ideas
        .iter()
        .map(|i| format!("- `{i}`"))
        .collect::<Vec<_>>()
        .join("\n");
    fill(
        include_str!("prompts/concept.md"),
        job,
        &[("ideas", list), ("name", name.to_string())],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wiki::ontology::LevelKind;

    fn level(name: &str, settings: Option<&str>) -> Level {
        let dir = crate::fixtures::scratch(&format!("ingest-{name}"));
        std::fs::create_dir_all(dir.join("wiki")).unwrap();
        if let Some(text) = settings {
            std::fs::write(dir.join("wiki/settings.yaml"), text).unwrap();
        }
        Level {
            kind: LevelKind::Project,
            label: name.into(),
            title: name.into(),
            dir,
            parent: None,
        }
    }

    #[test]
    fn the_nearest_level_that_sets_a_mode_decides() {
        let project = level("p1", None);
        let org = level("o1", Some("ingest: on_task_done\n"));
        assert_eq!(mode(&[project, org]).0, Mode::OnTaskDone);
        let own = level("p2", Some("ingest: on_task_start\n"));
        let org = level("o2", Some("ingest: on_task_done\n"));
        assert_eq!(mode(&[own, org]).0, Mode::OnTaskStart);
        assert_eq!(mode(&[level("p3", None)]), (Mode::Manual, vec![]));
    }

    #[test]
    fn a_broken_settings_file_is_reported_and_skipped() {
        let broken = level("p4", Some("ingest: sometimes\n"));
        let org = level("o4", Some("ingest: on_task_done\n"));
        let (mode, problems) = mode(&[broken, org]);
        assert_eq!(mode, Mode::OnTaskDone);
        assert_eq!(problems.len(), 1);
    }

    fn job() -> Job<'static> {
        Job {
            project: "app",
            notes_dir: Path::new("/n/app"),
            scope: "--project app",
            now: "2026-10-30T12:00:00",
            schema: "RULES",
        }
    }

    fn new_note() -> [Waiting; 1] {
        [Waiting {
            id: "2026-10-27".into(),
            path: PathBuf::from("/n/app/2026-10-27.md"),
            why: Dirty::New,
        }]
    }

    #[test]
    fn the_prompts_name_the_notes_and_leave_no_placeholder() {
        let (job, notes) = (job(), new_note());
        let text = ingest_prompt(&job, &notes, Some("app/Fix it"), None);
        assert!(text.contains("- `2026-10-27` (new): `iter note read 2026-10-27`"));
        assert!(text.contains("iter wiki check --project app"));
        assert!(
            text.contains(r"iter note sketch list --task app/Fix\ it") && text.contains("RULES")
        );
        assert!(!text.contains("/n/app/tasks"));
        assert!(text.contains("must not name it in `source`"));
        assert!(!text.contains("{{"));
        let concept = concept_prompt(&job, "retries", &["ideas/a".into(), "ideas/b".into()]);
        assert!(concept.contains("- `ideas/b`") && concept.contains("concepts/retries.md"));
        assert!(!concept.contains("{{"));
    }

    /// The ingest instruction is laid out like a CLAUDE.md (sources, workflow, rules: task 345
    /// folded the purpose into the rules) and reads only through iter commands.
    #[test]
    fn the_ingest_instruction_has_the_claude_md_sections_and_reads_through_iter() {
        let text = ingest_prompt(&job(), &new_note(), None, None);
        let mut at = 0;
        for section in ["## Sources", "## Workflow", "## Rules"] {
            let found = text[at..]
                .find(section)
                .unwrap_or_else(|| panic!("{section} missing or out of order: {text}"));
            at += found + section.len();
        }
        for command in [
            "iter note read",
            "iter wiki find --project app",
            "iter wiki show",
            "iter wiki neighbors",
            "iter wiki check --project app",
        ] {
            assert!(text.contains(command), "{command}: {text}");
        }
        for word in ["contradicts", "supersedes"] {
            assert!(text.contains(word), "{word}: {text}");
        }
        // cross-links both ways
        assert!(text.contains("`nb`") || text.contains("nb:"), "{text}");
        assert!(text.contains("2026-10-27") && text.contains("RULES"));
        assert!(!text.contains("{{"), "{text}");
    }

    /// R5 of task 303: the user writes one note a day and leaves the sorting to the ingest. A
    /// Sort step in the Workflow sends each idea of a daily note where it belongs: a speculation
    /// to an Idea with `confidence: low`, grounded knowledge to a Concept, a bug or new work to a
    /// task made with `iter task new` (tagged `bug` or `idea`), after looking for a duplicate
    /// with `iter task list`. The report names the tasks it made, and the Rules allow both
    /// commands.
    #[test]
    fn the_ingest_sorts_a_daily_notes_ideas_into_pages_and_tasks() {
        let text = ingest_prompt(&job(), &new_note(), None, None);
        let workflow = &text[text.find("## Workflow").expect("a Workflow")..];
        let workflow = &workflow[..workflow.find("## Rules").expect("Rules after the Workflow")];
        assert!(workflow.contains("**Sort"), "no Sort step: {workflow}");
        let sort = &workflow[workflow.find("**Sort").unwrap()..];
        for needle in [
            "confidence: low",
            "Concept",
            "iter task new",
            "--tag bug",
            "--tag idea",
            "iter task list",
        ] {
            assert!(
                sort.contains(needle),
                "{needle} missing from the Sort step: {sort}"
            );
        }
        // the duplicate check names the project, so it lists only this project's tasks
        assert!(sort.contains("iter task list --project"), "{sort}");
        // the task is created in this project
        assert!(sort.contains("iter task new app"), "{sort}");
        // the report lists the tasks it created
        let report = &workflow[workflow.find("**Report").expect("a Report step")..];
        assert!(report.contains("task"), "{report}");
        // the Rules let it run both commands
        let rules = &text[text.find("## Rules").unwrap()..];
        assert!(
            rules.contains("iter task new") && rules.contains("iter task list"),
            "{rules}"
        );
        assert!(!text.contains("{{"), "{text}");
    }

    /// V7 of task 344: a voice transcript is a second source. The prompt names its file (the
    /// agent reads it with its own Read tool), says the notes win where the two disagree, and that
    /// no page names it in `source` (the wiki cannot see it, as with a task's sketches).
    #[test]
    fn a_transcript_is_a_source_of_its_own_section_where_the_notes_win() {
        let path = Path::new("/c/iter/transcripts/2026-11-29/1405.md");
        let text = ingest_prompt(&job(), &new_note(), None, Some(path));
        let at = text
            .find("### The transcript")
            .unwrap_or_else(|| panic!("no transcript section: {text}"));
        let section = &text[at..];
        let section = &section[..section[3..].find("\n## ").map_or(section.len(), |e| e + 3)];
        assert!(section.contains(&path.display().to_string()), "{section}");
        assert!(section.contains("the notes win"), "{section}");
        assert!(
            section.contains("must not name it in `source`"),
            "{section}"
        );
        // the notes waiting are still listed: speech is a second source, not the only one
        assert!(text.contains("- `2026-10-27` (new): `iter note read 2026-10-27`"));
        assert!(!text.contains("{{"), "{text}");
        // with neither notes nor a task, the transcript alone is something to ingest
        let alone = ingest_prompt(&job(), &[], None, Some(path));
        assert!(alone.contains("### The transcript"), "{alone}");
        assert!(!alone.contains("(none: only the task below)"), "{alone}");
    }

    /// The Workflow section of a rendered ingest prompt.
    fn workflow_of(text: &str) -> &str {
        let workflow = &text[text.find("## Workflow").expect("a Workflow")..];
        &workflow[..workflow.find("## Rules").expect("Rules after the Workflow")]
    }

    /// The numbers of the Workflow's top-level steps (`<n>. ` at the start of a line), in order.
    fn step_numbers(workflow: &str) -> Vec<u32> {
        workflow
            .lines()
            .filter_map(|l| l.split_once(". ").and_then(|(n, _)| n.parse().ok()))
            .collect()
    }

    /// R3 of task 345: the Sort step (daily notes into pages and tasks) is there only when notes
    /// wait or a transcript is given; for a task alone it is gone. Either way the steps are
    /// numbered 1..n with no gap and no placeholder is left. Fails today: Sort is always there.
    #[test]
    fn the_sort_step_is_there_only_when_notes_or_a_transcript_are() {
        let path = Path::new("/c/iter/transcripts/2026-11-29/1405.md");
        let task_alone = ingest_prompt(&job(), &[], Some("app/Fix it"), None);
        let workflow = workflow_of(&task_alone);
        assert!(
            !workflow.contains("Sort"),
            "a task alone has no Sort step: {workflow}"
        );
        assert!(
            !task_alone.to_lowercase().contains("daily note"),
            "{task_alone}"
        );
        assert_eq!(
            step_numbers(workflow),
            (1..=6).collect::<Vec<_>>(),
            "{workflow}"
        );
        assert!(!task_alone.contains("{{"), "{task_alone}");
        for (what, text) in [
            ("notes", ingest_prompt(&job(), &new_note(), None, None)),
            (
                "notes and a task",
                ingest_prompt(&job(), &new_note(), Some("app/Fix it"), None),
            ),
            ("a transcript", ingest_prompt(&job(), &[], None, Some(path))),
        ] {
            let workflow = workflow_of(&text);
            assert!(
                workflow.contains("**Sort"),
                "{what}: no Sort step: {workflow}"
            );
            assert_eq!(
                step_numbers(workflow),
                (1..=7).collect::<Vec<_>>(),
                "{what}: {workflow}"
            );
            assert!(!text.contains("{{"), "{what}: {text}");
        }
    }

    /// R4 of task 345: no `## Purpose`; what it said is in the Rules, so "never edit" a note is
    /// said once, and nothing else of it is lost (the notes are the user's words and the source
    /// of truth; one idea per page, linked; fold each idea into a page that exists, else a new
    /// one). Fails today: Purpose is there and says "never edit" a second time.
    #[test]
    fn the_purpose_is_folded_into_the_rules() {
        for text in [
            ingest_prompt(&job(), &new_note(), None, None),
            ingest_prompt(&job(), &[], Some("app/Fix it"), None),
        ] {
            assert!(!text.contains("## Purpose"), "{text}");
            let lower = text.to_lowercase();
            assert_eq!(
                lower.matches("never edit").count(),
                1,
                "\"never edit\" said once: {text}"
            );
            let rules = &lower[lower.find("## rules").expect("a Rules section")..];
            let rules = &rules[..rules.find("## the wiki's schema").unwrap_or(rules.len())];
            for needle in [
                "never edit",
                "source of truth",
                "user's",
                "one idea per page",
                "link",
                "prefer updating",
            ] {
                assert!(
                    rules.contains(needle),
                    "{needle} missing from the Rules: {rules}"
                );
            }
        }
    }

    /// Without a transcript the prompt has no transcript section.
    #[test]
    fn no_transcript_no_section() {
        let text = ingest_prompt(&job(), &new_note(), Some("app/Fix it"), None);
        assert!(!text.contains("### The transcript"), "{text}");
    }

    /// R5 of task 303: the shipped ingest instruction says it makes tasks too.
    #[test]
    fn the_ingest_instructions_description_says_it_makes_tasks() {
        let text = crate::fixtures::shipped("ingest");
        let description = text
            .lines()
            .find_map(|l| l.strip_prefix("description:"))
            .expect("front matter has a description");
        assert!(description.contains("and tasks"), "{description}");
    }
}
