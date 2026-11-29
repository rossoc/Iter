//! Which wikis a closed conversation goes to: the projects the agent named when asked at close,
//! else the current project, else none.

/// The projects of `projects` that a line of `lines` equals (any case, spaces around trimmed),
/// each once, written as the project is named; anything else (prose, an unknown name) is ignored.
/// With none: `current`, else none.
pub fn chosen(lines: &[String], projects: &[String], current: Option<&str>) -> Vec<String> {
    let found: Vec<String> = projects
        .iter()
        .filter(|p| {
            let name = p.trim().to_lowercase();
            lines.iter().any(|l| l.trim().to_lowercase() == name)
        })
        .cloned()
        .collect();
    match (found.is_empty(), current) {
        (false, _) => found,
        (true, Some(current)) => vec![current.to_string()],
        (true, None) => Vec::new(),
    }
}
