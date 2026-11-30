//! `GET /voice`: the voice panel's page without script was the history and a Send form; the
//! chat at `/` is both now (task 358), so this sends there. The voice button's own link (its
//! no-script fallback) still points here.

use crate::prelude::*;

#[route(GET "/voice")]
pub(super) async fn voice_page() -> Result<Response> {
    Err(see_other("/").into())
}
