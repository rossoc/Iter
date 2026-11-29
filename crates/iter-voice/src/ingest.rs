//! Which wikis a closed conversation goes to: the projects the agent named when asked at close,
//! and no other. A conversation it names no project for (a test, chit-chat, `--no-agent`) is
//! not worth an ingest run: its command is only printed.

/// The projects of `projects` that a line of `lines` equals (any case, spaces around trimmed),
/// each once, written as the project is named; anything else (prose, an unknown name) is ignored.
pub fn chosen(lines: &[String], projects: &[String]) -> Vec<String> {
    projects
        .iter()
        .filter(|p| {
            let name = p.trim().to_lowercase();
            lines.iter().any(|l| l.trim().to_lowercase() == name)
        })
        .cloned()
        .collect()
}
