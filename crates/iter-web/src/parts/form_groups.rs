//! Field groups more than one form lays out the same way: Name and Description (every edit and
//! create page and both pop-ups) and a project's Base path (its edit page and the New project
//! pop-up).

use crate::{
    forms::{
        ProjectForm,
        edit::{DESCRIPTION, NAME},
    },
    prelude::*,
};

const BASE_PATH_HINT: &str = "The project's directory on disk, such as ~/src/app. ~ is expanded and a relative path is made absolute.";

/// The Name and Description fields; `autofocus` is for a pop-up, whose first control is the name.
#[component]
pub async fn name_and_description(
    name: &str,
    description: &str,
    #[default] error: Option<&FormError>,
    #[default] autofocus: bool,
) -> Result<impl View> {
    Ok(view! {
        field(name: NAME, label: "Name", value: name, required: true, identifier: true, error: error, autofocus: autofocus)
        textarea(name: DESCRIPTION, label: "Description", value: description)
    })
}

/// A project's Base path: a [`path_field`] with its folder button and the one hint.
#[component]
pub async fn base_path_field(
    value: &str,
    #[default] error: Option<&FormError>,
) -> Result<impl View> {
    Ok(view! {
        path_field(name: ProjectForm::BASE_PATH, label: "Base path", value: value, required: true, error: error, hint: BASE_PATH_HINT)
    })
}
