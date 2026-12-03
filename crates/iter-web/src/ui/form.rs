//! A POST form: error box, "* Required" note (none when every field is optional), the controls,
//! then submit and the way out.
//! A page's form ends with a Cancel link; a pop-up's has none, its ✕ (and Esc, the backdrop)
//! closes it (design/04 P1).

use super::{all::*, kit::*};

#[component]
pub async fn required_note() -> Result<impl View> {
    Ok(view! {
        <p class="required-note"><span aria-hidden="true">"*"</span> " Required"</p>
    })
}

#[component]
async fn form_actions(cancel: Option<&str>, submit_label: &str) -> Result<impl View> {
    Ok(view! {
        <div class="actions">
            <button type="submit" class="button primary">(submit_label)</button>
            if let Some(cancel) = cancel {
                <a class="u" href=(cancel)>"Cancel"</a>
            }
        </div>
    })
}

/// `cancel` is where a page's Cancel goes (None in a pop-up); `error` the last refusal; `lead`
/// comes before the error box (a hidden default submit button, see `project_new::project_modal`);
/// `all_optional` leaves out the "* Required" note, for a form with no required field.
#[component]
pub async fn form_shell(
    #[into] action: String,
    error: Option<&FormError>,
    #[default] cancel: Option<&str>,
    #[default("Save")] submit_label: &str,
    #[default] lead: Option<Child<'_>>,
    #[default] all_optional: bool,
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <form class="form" method="post" action=(action.as_str())>
            if let Some(lead) = lead {
                (lead)
            }
            error_box(error: error)
            if !all_optional {
                required_note()
            }
            (child)
            form_actions(cancel: cancel, submit_label: submit_label)
        </form>
    })
}
