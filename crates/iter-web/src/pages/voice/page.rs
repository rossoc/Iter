//! `GET /voice[?before=<cursor>]`: task 351's full chat page. The chat is the home page since
//! task 358 (`/`, a day at a time at `/chat/{day}`, built on 351's page), so this sends there,
//! paged or not: the day pages replace the Older/Newer pages.

use crate::prelude::*;

#[route(GET "/voice")]
pub(super) async fn voice_page() -> Result<Response> {
    Err(see_other("/").into())
}
