//! Pages for the 400 (id not a number) and 404 (names nothing) refusals; topcoat's own answer is
//! a bare text body. An error page is a page like the others: the frame with its nav, and the
//! footer (design/04 P15). Only GET is rewritten here: the drop script's `fetch` wants the status,
//! and a refused form POST is sent back to its page with an error toast by `layers/flash.rs`.

use crate::{pages::site::document::document, prelude::*};
use topcoat::{
    router::{
        Body, LayerFuture, Next, StatusCode,
        error::{BadRequestError, NotFoundError},
        request::method,
        response::IntoResponse,
    },
    view::ViewExt,
};

#[component]
async fn error_screen(title: &str, message: &str) -> Result<impl View> {
    let parts = [title];
    Ok(view! {
        document(footer: true,
            frame(title: &parts,
                page_header(title: title)
                <p>(message)</p>
                <p><a class="u" href="/">"Back to the home page"</a></p>
            )
        )
    })
}

async fn answer(cx: &Cx, status: StatusCode, title: &str, message: &str) -> Result<Response> {
    let page = view! { cx => error_screen(title: title, message: message) }
        .single()
        .await?;
    let mut response = page.into_response(cx)?;
    *response.status_mut() = status;
    Ok(response)
}

/// Registered as a pathless layer (see `router`), not with a path: a
/// layer with a path never runs for a request that matched no route, and
/// the unmatched `/nope` is exactly the 404 that needs this page.
pub fn error_pages<'a>(cx: &'a Cx, body: Body, next: Next<'a>) -> LayerFuture<'a> {
    Box::pin(async move {
        let result = next.run(cx, body).await;
        let Err(error) = result else { return result };
        if !matches!(method(cx).as_str(), "GET" | "HEAD") {
            return Err(error);
        }
        let error = match error.downcast_cloned::<NotFoundError>() {
            Ok(_) => {
                return answer(
                    cx,
                    StatusCode::NOT_FOUND,
                    "Not found",
                    "Nothing lives at this address.",
                )
                .await;
            }
            Err(error) => error,
        };
        match error.downcast_cloned::<BadRequestError>() {
            Ok(_) => {
                answer(
                    cx,
                    StatusCode::BAD_REQUEST,
                    "Bad request",
                    "This address is not valid.",
                )
                .await
            }
            Err(error) => Err(error),
        }
    })
}
