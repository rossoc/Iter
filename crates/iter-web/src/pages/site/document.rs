//! The document every page shares (`<html>`, stylesheet, footer but on the chat) and the script the board pages load.

use crate::{
    assets::{Asset, serve},
    pages::site::footer::site_footer_for,
    prelude::*,
};
use topcoat::{
    context::Cx,
    router::{Slot, layout, request::uri},
};

static BOARD_JS: Asset = Asset::js(include_str!("board.js"));
static FAVICON: Asset = Asset::icon(include_bytes!("favicon.ico"));

pub(super) fn register(builder: RouterBuilder) -> RouterBuilder {
    serve(
        builder.layout(root),
        &[("/board.js", &BOARD_JS), ("/favicon.ico", &FAVICON)],
    )
}

/// The pages whose footer is left out: the chat (`/` and `/chat/{day}`, task 358) is a full chat,
/// its composer the page's end (task 351, R19).
fn no_footer(path: &str) -> bool {
    path == "/" || path.starts_with("/chat/")
}

#[layout("/")]
async fn root(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    let footer = !no_footer(uri(cx).path());
    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <link rel="icon" href="/favicon.ico" sizes="16x16 32x32 48x48">
                <link rel="stylesheet" href="/style.css">
            </head>
            <body>(slot) if footer { site_footer_for() }</body>
        </html>
    })
}
