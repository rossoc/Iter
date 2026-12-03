//! The files the document of every page links that no component owns: the favicon and the script
//! the board pages load. The document itself (`<html>`, head) is written by `ui/frame.rs`,
//! which knows the page's title (task 440); the footer is added by `parts/site_frame.rs`.

use crate::{
    assets::{Asset, serve},
    prelude::*,
};

static BOARD_JS: Asset = Asset::js(include_str!("board.js"));
static FAVICON: Asset = Asset::icon(include_bytes!("favicon.ico"));

pub(super) fn register(builder: RouterBuilder) -> RouterBuilder {
    serve(
        builder,
        &[(asset::BOARD_JS, &BOARD_JS), (asset::FAVICON_ICO, &FAVICON)],
    )
}
