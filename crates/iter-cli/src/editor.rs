//! Editing a record in `$EDITOR`: the YAML-front-matter buffer, the save-or-abort decision and the
//! plain-text variant.

use iter_core::config::{DEFAULT_EDITOR, config};
use iter_core::error::{IterError, Result};
use iter_core::models::MarkdownBody;
use iter_core::process;
use iter_core::text::split_front;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::OnceLock;

/// Renders `item` as the editor buffer: YAML front matter between `---` lines, then the description.
fn render_template<T: Serialize + MarkdownBody>(item: &T) -> Result<String> {
    let mut out = String::from("---\n");
    out.push_str(&serde_yaml::to_string(item)?);
    out.push_str("---\n\n");
    out.push_str(item.description());
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// `--print`: the buffer the editor would open on `template`, on standard output byte for byte,
/// for an agent to change and hand back with `--from-file`.
pub fn print_buffer<T: Serialize + MarkdownBody>(template: &T) -> Result<()> {
    print!("{}", render_template(template)?);
    Ok(())
}

/// Splits an editor buffer into YAML front matter and markdown body; the opening is optional and
/// an unclosed front matter is all front.
fn split_front_matter(content: &str) -> (&str, &str) {
    let split = split_front(content);
    match split.front {
        Some(front) => (front, split.body),
        None => (split.body, ""),
    }
}

/// Decides whether the edit counts as a save: unchanged content is `Ok(None)` (abort). Front
/// matter that doesn't parse is an error, not `None`: reading a YAML slip as "no changes" would
/// discard the only copy of the buffer.
pub fn resolve_edit<T: DeserializeOwned + MarkdownBody>(
    original: &str,
    edited: &str,
) -> std::result::Result<Option<T>, serde_yaml::Error> {
    if edited == original {
        return Ok(None);
    }
    let (front, body) = split_front_matter(edited);
    let mut item = T::from_front_matter(front)?;
    // The blank line under the front matter is separator, not description. The end is trimmed of
    // all whitespace to match `github::normalize_body`, else a description never equals its issue
    // and every `task push --body` rewrites it.
    item.set_description(body.trim_start_matches('\n').trim_end().to_string());
    Ok(Some(item))
}

/// The editor to open, first named of: `$ITER_EDITOR`, iter.yaml's `editor`, `$VISUAL`,
/// `$EDITOR`; else `nvim`. A blank value names none.
pub fn choose_editor(
    iter_editor: Option<String>,
    configured: Option<&str>,
    visual: Option<String>,
    editor: Option<String>,
) -> String {
    [iter_editor, configured.map(str::to_string), visual, editor]
        .into_iter()
        .flatten()
        .map(|name| name.trim().to_string())
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| DEFAULT_EDITOR.to_string())
}

/// [`choose_editor`] from this process's environment and config, chosen once (`run_status` takes
/// a `&'static str`).
fn editor() -> &'static str {
    static CHOSEN: OnceLock<String> = OnceLock::new();
    CHOSEN.get_or_init(|| {
        let var = |key| std::env::var(key).ok();
        choose_editor(
            var("ITER_EDITOR"),
            config().editor_named(),
            var("VISUAL"),
            var("EDITOR"),
        )
    })
}

/// The buffer `--from-file` gave: every editor round trip of this process reads it instead of
/// opening the editor.
static BUFFER: OnceLock<String> = OnceLock::new();

/// The text of a file argument: the file at `path`, or standard input for `-`.
pub fn read_arg(flag: &str, path: &str) -> Result<String> {
    use std::io::Read;
    let mut text = String::new();
    let read = match path {
        "-" => std::io::stdin().read_to_string(&mut text).map(|_| ()),
        path => std::fs::read_to_string(path).map(|t| text = t),
    };
    read.map_err(|e| IterError::CommandFailed(format!("{flag} {path}: {e}")))?;
    Ok(text)
}

/// `--from-file <path|->`: from now on the editor is not opened; the buffer is this file's (or
/// standard input's) text, saved as the editor's save would be. Read once, before any round trip.
pub fn buffer_from(path: &str) -> Result<()> {
    let text = read_arg("--from-file", path)?;
    let _ = BUFFER.set(text);
    Ok(())
}

/// [`buffer_from`] when `--from-file` was given.
pub fn buffer_from_arg(path: Option<&str>) -> Result<()> {
    match path {
        Some(path) => buffer_from(path),
        None => Ok(()),
    }
}

/// Opens `template` in the configured editor (`nvim` by default), or takes the `--from-file`
/// buffer ([`buffer_from`]). `Ok(None)` if it exited without saving or the buffer is the one it
/// was given. Unparseable front matter is an error carrying the path the buffer is left at.
pub fn edit_in_editor<T: Serialize + DeserializeOwned + MarkdownBody>(
    template: &T,
) -> Result<Option<T>> {
    let original = render_template(template)?;
    if let Some(given) = BUFFER.get() {
        return match resolve_edit::<T>(&original, given) {
            Ok(item) => Ok(item.map(|mut item| {
                item.carry_over(template);
                item
            })),
            Err(source) => Err(IterError::CommandFailed(format!(
                "--from-file: the front matter does not read: {source}"
            ))),
        };
    }

    let path = iter_core::files::temp_buffer(&original)?;

    let saved = process::run_status(editor(), None, &[&path])?;

    let outcome = match saved {
        true => read_edited(&path, &original).map(|item: Option<T>| {
            item.map(|mut item| {
                item.carry_over(template);
                item
            })
        }),
        false => Ok(None),
    };

    // Unparseable front matter leaves the buffer on disk, named in the error: it is the only copy
    // of what was typed.
    if !matches!(outcome, Err(IterError::InvalidBuffer { .. })) {
        let _ = std::fs::remove_file(&path);
    }
    outcome
}

/// Reads the buffer back and resolves it against `original`; the one place deciding whether the
/// file stays.
fn read_edited<T: DeserializeOwned + MarkdownBody>(
    path: &std::path::Path,
    original: &str,
) -> Result<Option<T>> {
    let edited = std::fs::read_to_string(path)?;
    resolve_edit(original, &edited).map_err(|source| IterError::InvalidBuffer {
        path: path.display().to_string(),
        source,
    })
}

/// Opens `initial` as plain markdown in the configured editor. `None` if the
/// editor quit without saving, or saved it unchanged.
pub fn edit_text(initial: &str) -> Result<Option<String>> {
    let path = iter_core::files::temp_buffer(initial)?;
    let saved = process::run_status(editor(), None, &[&path]);
    let text = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    Ok(match (saved?, text?) {
        (true, text) if text != initial => Some(text),
        _ => None,
    })
}

/// Opens the file at `path` in the configured editor, as it is: the editor writes it.
pub fn open_file(path: &std::path::Path) -> Result<()> {
    let path = path.display().to_string();
    process::run_status(editor(), None, &[&path])?;
    Ok(())
}

/// Opens `template` and hands the result to `save`, which writes and returns the line to print.
/// Nothing saved prints the shared no-change line and is [`IterError::Unchanged`] (exit 2).
pub fn edited<T: Serialize + DeserializeOwned + MarkdownBody>(
    template: &T,
    noun: &str,
    verb: &str,
    save: impl FnOnce(T) -> Result<String>,
) -> Result<()> {
    match edit_in_editor(template)? {
        Some(item) => println!("{}", save(item)?),
        None => return unchanged(noun, verb),
    }
    Ok(())
}

pub fn no_changes(noun: &str, verb: &str) -> String {
    format!("no changes -- {noun} not {verb}")
}

/// Says nothing was saved ("no changes -- project not updated") and ends the command with the
/// no-change status.
pub fn unchanged(noun: &str, verb: &str) -> Result<()> {
    println!("{}", no_changes(noun, verb));
    Err(IterError::Unchanged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Thing {
        name: String,
        #[serde(skip)]
        description: String,
    }

    impl MarkdownBody for Thing {
        fn description(&self) -> &str {
            &self.description
        }

        fn set_description(&mut self, description: String) {
            self.description = description;
        }
    }

    fn thing(name: &str, description: &str) -> Thing {
        Thing {
            name: name.to_string(),
            description: description.to_string(),
        }
    }

    /// Task 184 R4: `ITER_EDITOR`, then the config's `editor`, then `$VISUAL`, `$EDITOR`, nvim.
    #[test]
    fn the_editor_is_the_first_named() {
        let some = |s: &str| Some(s.to_string());
        let all = choose_editor(some("mine"), Some("vim"), some("code"), some("nano"));
        assert_eq!(all, "mine");
        assert_eq!(choose_editor(None, Some("vim"), some("code"), None), "vim");
        assert_eq!(
            choose_editor(some(" "), None, some("code"), some("nano")),
            "code"
        );
        assert_eq!(choose_editor(None, None, None, some("nano")), "nano");
        assert_eq!(choose_editor(None, None, None, None), "nvim");
    }

    #[test]
    fn template_is_fenced_front_matter_then_the_description() {
        let rendered = render_template(&thing("hello", "some *markdown*\n- one\n- two")).unwrap();
        assert_eq!(
            rendered,
            "---\nname: hello\n---\n\nsome *markdown*\n- one\n- two\n"
        );
    }

    #[test]
    fn unchanged_file_means_no_save() {
        let original = render_template(&thing("", "")).unwrap();
        assert_eq!(resolve_edit::<Thing>(&original, &original).unwrap(), None);
    }

    #[test]
    fn edited_and_valid_parses_through() {
        let original = render_template(&thing("", "")).unwrap();
        let edited = "---\nname: hello\n---\n\nsome notes\n";
        assert_eq!(
            resolve_edit::<Thing>(&original, edited).unwrap(),
            Some(thing("hello", "some notes"))
        );
    }

    #[test]
    fn edited_but_unparseable_front_matter_is_an_error_not_a_no_save() {
        let original = render_template(&thing("", "")).unwrap();
        // Changed from the original, but the front matter doesn't parse
        // into `Thing` (no `name`).
        let edited = "---\nother_field: 5\n---\n\nnotes\n";
        assert!(resolve_edit::<Thing>(&original, edited).is_err());
        // ...as is front matter that isn't YAML at all.
        let broken = "---\nname: hello: there\n---\n\nnotes\n";
        assert!(resolve_edit::<Thing>(&original, broken).is_err());
    }

    /// Trailing whitespace comes off, matching `github::normalize_body`.
    #[test]
    fn a_description_keeps_no_trailing_whitespace() {
        let original = render_template(&thing("", "")).unwrap();
        let edited = "---\nname: hello\n---\n\nsome notes   \n\n";
        assert_eq!(
            resolve_edit::<Thing>(&original, edited).unwrap(),
            Some(thing("hello", "some notes"))
        );
    }

    #[test]
    fn an_organization_edit_round_trips_its_projects() {
        use iter_core::models::Settings;
        use iter_core::models::{GroupEdit, Organization};

        let mut organization = Organization::template(&Settings::default());
        organization.id = Some(7);
        organization.name = "acme".to_string();
        organization.description = "notes".to_string();
        let edit = GroupEdit {
            group: organization,
            projects: vec!["one".to_string(), "two".to_string()],
        };
        let rendered = render_template(&edit).unwrap();
        assert!(rendered.contains("projects:\n- one\n- two\n"), "{rendered}");

        let back = resolve_edit::<GroupEdit<Organization>>("", &rendered)
            .unwrap()
            .unwrap();
        assert_eq!(back.projects, ["one", "two"]);
        assert_eq!(back.group.id, Some(7));
        assert_eq!(back.group.name, "acme");
        assert_eq!(back.group.description, "notes");
        assert_eq!(back.group.tmux, edit.group.tmux);

        let without = rendered.replace("projects:\n- one\n- two\n", "");
        let back = resolve_edit::<GroupEdit<Organization>>("", &without)
            .unwrap()
            .unwrap();
        assert!(back.projects.is_empty());
    }

    #[test]
    fn carry_over_restores_only_the_fields_the_buffer_hides() {
        use iter_core::models::Project;
        use iter_core::models::Settings;

        let mut original = Project::template(&Settings::default());
        original.organization_id = Some(3);
        original.board_id = Some(4);
        original.name = "before".to_string();
        let rendered = render_template(&original).unwrap();
        let edited = rendered.replace("name: before", "name: after");

        let mut back = resolve_edit::<Project>(&rendered, &edited)
            .unwrap()
            .unwrap();
        assert_eq!((back.organization_id, back.board_id), (None, None));
        back.carry_over(&original);
        assert_eq!((back.organization_id, back.board_id), (Some(3), Some(4)));
        assert_eq!(back.name, "after");
    }

    #[test]
    fn a_task_edit_round_trips_its_tags() {
        use iter_core::models::{Task, TaskEdit, TaskStatus};

        let mut task = Task::template(9, String::new(), TaskStatus::Queue);
        task.name = "t".to_string();
        let edit = TaskEdit {
            task,
            tags: vec!["Urgent".to_string()],
            project: "alpha".to_string(),
        };
        let rendered = render_template(&edit).unwrap();
        assert!(rendered.contains("tags:\n- Urgent\n"), "{rendered}");
        assert!(rendered.contains("project: alpha\n"), "{rendered}");
        let mut back = resolve_edit::<TaskEdit>("", &rendered).unwrap().unwrap();
        back.carry_over(&edit);
        assert_eq!(
            (back.task.project_id, back.tags),
            (9, vec!["Urgent".to_string()])
        );
    }

    #[test]
    fn description_is_optional() {
        let original = render_template(&thing("", "")).unwrap();
        // Front matter left open, with no body under it -- description
        // stays empty.
        let edited = "---\nname: hello\n";
        assert_eq!(
            resolve_edit::<Thing>(&original, edited).unwrap(),
            Some(thing("hello", ""))
        );
    }

    #[test]
    fn a_rendered_template_round_trips() {
        for item in [thing("hello", "notes\n\nmore notes"), thing("hello", "")] {
            let rendered = render_template(&item).unwrap();
            // An empty `original`, so the buffer counts as edited rather
            // than as the untouched one `resolve_edit` reads as "no save".
            assert_eq!(resolve_edit::<Thing>("", &rendered).unwrap(), Some(item));
        }
    }

    #[test]
    fn wrapped_buffers_take_bare_scalars_as_typed_text() {
        use iter_core::models::{GroupEdit, Organization, Task, TaskEdit, TaskStatus};
        let original = render_template(&TaskEdit {
            task: Task::template(1, String::new(), TaskStatus::Queue),
            tags: Vec::new(),
            project: String::new(),
        })
        .unwrap();
        let edited = original.replacen("name: ''", "name: 2024", 1);
        let task = resolve_edit::<TaskEdit>(&original, &edited)
            .unwrap()
            .unwrap();
        assert_eq!((task.task.name.as_str(), task.tags.len()), ("2024", 0));

        let front = "name: ~\ndefault_branch: 1.10\ngithub_project: true\nprojects: [a, b]\n";
        let group = GroupEdit::<Organization>::from_front_matter(front).unwrap();
        assert_eq!(
            (
                group.group.name.as_str(),
                group.group.default_branch.as_str(),
                group.group.github_project.as_str(),
            ),
            ("~", "1.10", "true")
        );
        assert_eq!(group.projects, vec!["a".to_string(), "b".to_string()]);
    }
}
