//! What a headless run may and may not do, worked out in one place: iter.yaml's
//! `agent.allowed_tools`, the project's `agent_commands` and the instruction's `permission`
//! front matter (opencode style), read for Claude's `--allowedTools` / `--disallowedTools`.
//!
//! `permission` keys iter reads (any other key, and `ask`, add nothing: nobody can approve in a
//! headless run):
//! - `bash: allow` allows every command (`Bash`); `bash: deny` takes every `Bash` entry away and
//!   denies `Bash`; `bash: { "<pattern>": allow | deny }` allows or denies `Bash(<pattern>)`;
//! - `edit: deny` denies `Edit`, `Write` and `NotebookEdit` (`edit: allow` is already the case:
//!   runs accept edits);
//! - `webfetch: allow | deny` allows or denies `WebFetch`.

use crate::agent::instruction::{Front, Layers, find};
use crate::models::Project;
use serde::{Deserialize, Serialize};
use serde_yaml::Value;

/// The tools a run is given (`--allowedTools`) and refused (`--disallowedTools`), in order,
/// without repeats. A run that began stores them (`RunRecord::permissions`), so what it was
/// given is what its page shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Permissions {
    pub allowed: Vec<String>,
    pub disallowed: Vec<String>,
}

/// The editing tools `edit: deny` refuses.
const EDIT_TOOLS: [&str; 3] = ["Edit", "Write", "NotebookEdit"];

/// What a run of `project` under an instruction with front matter `front` may do. `defaults` is
/// the config's `agent.allowed_tools`; each project command follows as `Bash(<command> *)`; then
/// what `permission` says, `bash` before `edit` before `webfetch`.
pub fn effective(defaults: &[String], project: &Project, front: &Front) -> Permissions {
    let mut p = Permissions {
        allowed: defaults.to_vec(),
        disallowed: Vec::new(),
    };
    p.allowed.extend(
        project
            .agent_commands
            .iter()
            .map(|command| command.trim())
            .filter(|command| !command.is_empty())
            .map(|command| format!("Bash({command} *)")),
    );
    let said = front
        .permission
        .as_deref()
        .and_then(|yaml| serde_yaml::from_str::<Value>(yaml).ok());
    if let Some(Value::Mapping(said)) = said {
        match said.get("bash") {
            Some(Value::Mapping(patterns)) => {
                for (pattern, action) in patterns {
                    let Some(pattern) = pattern.as_str() else {
                        continue;
                    };
                    match action.as_str() {
                        Some("allow") => p.allowed.push(format!("Bash({pattern})")),
                        Some("deny") => p.disallowed.push(format!("Bash({pattern})")),
                        _ => {}
                    }
                }
            }
            Some(action) => match action.as_str() {
                Some("allow") => p.allowed.push("Bash".into()),
                Some("deny") => p.deny("Bash"),
                _ => {}
            },
            None => {}
        }
        if said.get("edit").and_then(Value::as_str) == Some("deny") {
            for tool in EDIT_TOOLS {
                p.deny(tool);
            }
        }
        match said.get("webfetch").and_then(Value::as_str) {
            Some("allow") => p.allowed.push("WebFetch".into()),
            Some("deny") => p.deny("WebFetch"),
            _ => {}
        }
    }
    dedup(&mut p.allowed);
    dedup(&mut p.disallowed);
    p
}

/// [`effective`] from the config's `agent.allowed_tools` for a run of the instruction `name`
/// found under `layers`; an instruction found nowhere says nothing.
pub fn for_instruction(project: &Project, name: &str, layers: &Layers) -> Permissions {
    let front = find(name, layers).map(|i| i.front).unwrap_or_default();
    effective(
        &crate::config::config().agent.allowed_tools,
        project,
        &front,
    )
}

impl Permissions {
    /// Refuses `tool`: it and every pattern of it (`Bash(...)`) leave the allowed list.
    fn deny(&mut self, tool: &str) {
        let pattern = format!("{tool}(");
        self.allowed
            .retain(|entry| entry != tool && !entry.starts_with(&pattern));
        self.disallowed.push(tool.to_string());
    }
}

/// Keeps the first of equal entries, in order.
fn dedup(entries: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    entries.retain(|entry| seen.insert(entry.clone()));
}
