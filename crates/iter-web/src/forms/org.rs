//! The organization edit form: its fields and how they land on an `Organization`.

use super::{DESCRIPTION, NAME, PROJECTS, Pairs, SettingsForm, text};
use crate::{forms::edit::EditForm, prelude::*};
use iter_core::{
    db::Db,
    error::Result,
    models::{Configured, Named, Organization},
};

/// The projects come as repeated [`PROJECTS`] fields, which a struct can't hold, so the raw pairs are read ([`Self::parse`]).
pub struct OrgForm {
    pub name: String,
    pub description: String,
    pub settings: SettingsForm,
    pub notes_path: String,
    pub platform_url: String,
    pub platform_project: String,
    pub platform_activity: String,
    pub projects: Vec<i64>,
}

impl OrgForm {
    pub const NOTES_PATH: &'static str = "notes_path";

    pub const PLATFORM_URL: &'static str = "platform_url";
    pub const PLATFORM_PROJECT: &'static str = "platform_project";
    pub const PLATFORM_ACTIVITY: &'static str = "platform_activity";

    pub fn parse(pairs: &[(String, String)]) -> OrgForm {
        let pairs = Pairs(pairs);
        OrgForm {
            name: pairs.first(NAME),
            description: pairs.first(DESCRIPTION),
            settings: SettingsForm::parse(&pairs),
            notes_path: pairs.first(Self::NOTES_PATH),
            platform_url: pairs.first(Self::PLATFORM_URL),
            platform_project: pairs.first(Self::PLATFORM_PROJECT),
            platform_activity: pairs.first(Self::PLATFORM_ACTIVITY),
            projects: pairs.ids(PROJECTS),
        }
    }
}

impl EditForm for OrgForm {
    type Row = Organization;

    fn saved(id: i64) -> String {
        org_url(id)
    }

    fn apply(&self, mut org: Organization) -> (Organization, Result<()>) {
        org.name = self.name.trim().to_string();
        org.description = text(&self.description);
        org.notes_path = self.notes_path.trim().to_string();
        org.platform_url = self.platform_url.trim().to_string();
        org.platform_project = self.platform_project.trim().to_string();
        org.platform_activity = self.platform_activity.trim().to_string();
        org.set_settings(self.settings.settings());
        let valid = org.validate();
        (org, valid)
    }

    fn save(&self, db: &Db, id: i64, org: &Organization) -> Result<()> {
        let old = db.get::<Organization>(id)?;
        db.save_group(id, org, &self.projects)?;
        // the API key is kept under the name: it moves with a rename
        if let Some(old) = old {
            iter_core::secret::rename_key(crate::cx::keys(), &old.name, &org.name)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iter_core::models::Settings;

    /// Decoded the way topcoat decodes a real submission: an unticked box is absent.
    #[test]
    fn an_org_submission_decodes_its_settings_and_ticks() {
        let body = "name=acme&description=&github=on&branch_template=fix%2F%7Btask%7D\
                    &default_branch=dev&github_project=Roadmap&project=7&project=3&project=7&project=x";
        let topcoat::router::content::Form(pairs) =
            topcoat::router::content::Form::<Vec<(String, String)>>::from_bytes(body.as_bytes())
                .expect("decodes");
        let form = OrgForm::parse(&pairs);
        let (org, valid) = form.apply(Organization::default());
        assert!(valid.is_ok());
        assert_eq!(
            org.settings(),
            Settings {
                github: true,
                tmux: false,
                auto_branch: false,
                branch_template: "fix/{task}".into(),
                default_branch: "dev".into(),
                github_project: "Roadmap".into(),
            }
        );
        assert_eq!(form.projects, [3, 7]);
    }
}
