//! The toasts: short notes in the top right corner, blue for a success and red for an
//! error, gone after the configured seconds (`notifications` in `iter.yaml`). The region and
//! `toast.js` are in every frame; `toast.js` fills the region from the flash cookie
//! (`layers/flash.rs`), from a success the page hands over (`say`, e.g. a board move) and with
//! `window.iterToast(kind, text)`. Turned off (`data-enabled="false"`), a success is only said
//! to a screen reader (a visually hidden node of the live region) and an error still shows: a
//! failed action that says nothing is a bug (task 333, also #359's answer).

use super::{all::*, kit::*};
use iter_core::config::config;

/// The region, live (`polite`) so a success is read out; an error toast that `toast.js`
/// adds is `role="alert"`. A form's own refusal is rendered here already, without the
/// role: the form's error box is the one announced and focused, this is its visual echo.
/// `say` is a success the page hands over (`data-say`): `toast.js` raises it after load, as a
/// live region reads a change and not what was there on load.
#[component]
pub async fn toasts(
    #[default] error: Option<&FormError>,
    #[default] say: &str,
) -> Result<impl View> {
    let settings = &config().notifications;
    let enabled = if settings.enabled { "true" } else { "false" };
    let seconds = settings.seconds.to_string();
    Ok(view! {
        <div class="toasts" id="toasts" aria-live="polite" data-seconds=(seconds.as_str()) data-enabled=(enabled)
            if !say.is_empty() { data-say=(say) }>
            if let Some(error) = error {
                <div class="toast error" data-echo=""><p class="toast-text">(error.message.as_str())</p></div>
            }
        </div>
        <script src=(asset::TOAST_JS) defer=""></script>
    })
}
