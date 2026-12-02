//! [`Project`]: a base directory of work with its tasks.

use crate::error::{IterError, Result};
use crate::models::{
    Configured, Named, Organization, Settings, default_branch_template, default_true, main_branch,
    require_no_comma,
};
use iter_macros::{MarkdownBody, Table};
use serde::{Deserialize, Serialize};

/// A project: a base directory of work, optionally a git repo, with tasks.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Table, MarkdownBody)]
#[table(
    name = "projects",
    order_by = "name",
    kind = "project",
    check = "check"
)]
pub struct Project {
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub id: Option<i64>,

    /// Set from `--organization`, not shown in the editor. A project without one uses its own
    /// stored settings.
    #[serde(skip)]
    pub organization_id: Option<i64>,

    /// Set from `--board`, not shown in the editor; at most one board.
    #[serde(skip)]
    pub board_id: Option<i64>,

    pub name: String,

    #[serde(skip)]
    pub description: String,

    pub base_path: String,

    /// Whether `base_path` is a git/GitHub repo: gates worktrees/branches and `gh` issues.
    #[serde(default)]
    pub github: bool,

    /// Whether tmux integration is on. When `false`, `session new` still tracks a config row (and
    /// worktree/branch if `github`) but spawns no tmux session.
    #[serde(default = "default_true")]
    pub tmux: bool,

    /// Whether `session new` creates a branch/worktree; needs `github`.
    #[serde(default = "default_true")]
    pub auto_branch: bool,

    /// Branch name template; `{task}` is replaced with the slugified task name.
    #[serde(default = "default_branch_template")]
    pub branch_template: String,

    /// The branch `task done --save` merges into; `main` unless the trunk is named otherwise.
    /// Needs `github`.
    #[serde(default = "main_branch")]
    pub default_branch: String,

    /// Title of the GitHub Project `iter task push` files new issues under; empty means none.
    /// Passed to `gh` unchecked: it fails the call on an unknown board rather than filing the issue
    /// elsewhere. Needs a token with the Projects permission (`gh auth refresh -s project`).
    #[serde(default)]
    pub github_project: String,

    /// Daily-notes folder (`~` expanded when read); empty means a folder named for the project
    /// inside its organization's `notes_path`.
    #[serde(default)]
    pub notes_path: String,
}

impl Project {
    /// A blank template for `iter project new`, carrying the config file's project defaults.
    pub fn template(defaults: &Settings) -> Self {
        let mut project = Project::default();
        project.set_settings(defaults.clone());
        project
    }

    /// The template of a new project, everywhere one is made (CLI, web): a member of
    /// `organization` with its defaults, else the config file's project defaults.
    pub fn template_in(
        config: &crate::config::Config,
        organization: Option<&Organization>,
    ) -> Self {
        let mut project = Project::template(&config.project);
        if let Some(organization) = organization {
            project.inherit_from(organization);
        }
        project
    }

    /// Beyond a name: no comma ([`require_no_comma`]) and a `base_path`. Callers that write a
    /// project absolutise the path first ([`crate::scaffold::absolutise_base_path`]).
    fn check(&mut self) -> Result<()> {
        require_no_comma(Self::KIND, &self.name)?;
        if self.name.contains('/') {
            return Err(IterError::SlashInName {
                kind: Self::KIND,
                name: self.name.clone(),
            });
        }
        if self.base_path.trim().is_empty() {
            return Err(IterError::EmptyBasePath);
        }
        Ok(())
    }

    /// Seeds a blank template with `organization`'s defaults (narrower than the config file's) and
    /// makes it a member. Cloning an existing project keeps its settings and sets only membership.
    pub fn inherit_from(&mut self, organization: &Organization) {
        self.organization_id = organization.id;
        self.set_settings(organization.settings());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    /// Task 174 R3: a new project's template inherits its organization's defaults and membership;
    /// without one it is the config file's project defaults.
    #[test]
    fn a_project_template_starts_from_its_organization_else_the_config() {
        let mut config = Config::default();
        config.project.branch_template = "cfg/{task}".into();
        let bare = Project::template_in(&config, None);
        assert_eq!(
            bare.settings(),
            Project::template(&config.project).settings()
        );
        assert_eq!(bare.organization_id, None);

        let mut org = Organization::template(&Settings::default());
        org.id = Some(8);
        org.branch_template = "org/{task}".into();
        org.github = true;
        let member = Project::template_in(&config, Some(&org));
        assert_eq!(member.organization_id, Some(8));
        assert_eq!(member.settings(), org.settings());
    }
}
