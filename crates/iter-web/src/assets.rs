//! Static files are compiled in and served with an ETag and `no-cache`: the browser revalidates and gets a bodiless 304.
//! The path each is served at is one of the [`asset`] constants, which both the `serve` tables
//! and the pages' `<link>`/`<script>` use (task 176).

use std::{
    borrow::Cow,
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::OnceLock,
};
use topcoat::{
    Result,
    context::Cx,
    router::{
        Body, HeaderValue, Method, Methods, Path, Route, RouteFuture, RouteId, RouterBuilder,
        StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH},
        request::headers,
        response::{IntoResponse, Response},
    },
};

/// The path of every served file.
pub mod asset {
    pub const STYLE_CSS: &str = "/style.css";
    pub const NOTICE_JS: &str = "/notice.js";
    pub const MODAL_JS: &str = "/modal.js";
    pub const FILTER_BAR_JS: &str = "/filter_bar.js";
    pub const SEARCH_JS: &str = "/search.js";
    pub const COMBOBOX_JS: &str = "/combobox.js";
    pub const PATH_PICK_JS: &str = "/path_pick.js";
    pub const TOAST_JS: &str = "/toast.js";
    pub const LIVE_JS: &str = "/live.js";
    pub const STICKY_JS: &str = "/sticky.js";
    pub const VOICE_JS: &str = "/voice.js";
    pub const CHAT_JS: &str = "/chat.js";
    pub const VOICE_EARLY_JS: &str = "/voice_early.js";
    pub const ORG_JS: &str = "/org.js";
    pub const PLATFORM_JS: &str = "/platform.js";
    pub const BOARD_JS: &str = "/board.js";
    pub const FAVICON_ICO: &str = "/favicon.ico";
}

/// Registers one `GET` route per `(path, asset)`.
pub fn serve(builder: RouterBuilder, table: &[(&'static str, &'static Asset)]) -> RouterBuilder {
    table.iter().fold(builder, |builder, (path, asset)| {
        builder.route(Static::new(path, asset))
    })
}

/// A `GET` route that answers with a compiled-in file.
struct Static {
    id: RouteId,
    path: Cow<'static, Path>,
    asset: &'static Asset,
}

impl Static {
    fn new(path: &'static str, asset: &'static Asset) -> Static {
        Static {
            id: RouteId::new(),
            path: topcoat::router::IntoPath::into_path(path),
            asset,
        }
    }
}

impl Route for Static {
    fn id(&self) -> RouteId {
        self.id
    }

    fn methods(&self) -> Methods<'_> {
        Methods::Only(&[Method::GET])
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn handle<'cx>(&'cx self, cx: &'cx Cx, _body: Body) -> RouteFuture<'cx> {
        Box::pin(async move { self.asset.respond(cx) })
    }
}

/// A JSON body, with `Cache-Control: no-store` when `no_store`.
pub fn json(cx: &Cx, body: String, no_store: bool) -> Result<Response> {
    let content = [(CONTENT_TYPE, HeaderValue::from_static("application/json"))];
    if !no_store {
        (content, body).into_response(cx)
    } else {
        (
            content,
            [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
            body,
        )
            .into_response(cx)
    }
}

pub struct Asset {
    bytes: &'static [u8],
    content_type: &'static str,
    tag: OnceLock<String>,
}

impl Asset {
    pub const fn css(text: &'static str) -> Self {
        Self::new(text.as_bytes(), "text/css; charset=utf-8")
    }

    pub const fn js(text: &'static str) -> Self {
        Self::new(text.as_bytes(), "text/javascript; charset=utf-8")
    }

    pub const fn icon(bytes: &'static [u8]) -> Self {
        Self::new(bytes, "image/x-icon")
    }

    const fn new(bytes: &'static [u8], content_type: &'static str) -> Self {
        Self {
            bytes,
            content_type,
            tag: OnceLock::new(),
        }
    }

    fn tag(&self) -> &str {
        self.tag.get_or_init(|| {
            let mut hasher = DefaultHasher::new();
            self.bytes.hash(&mut hasher);
            format!("\"{:016x}\"", hasher.finish())
        })
    }

    pub fn respond(&self, cx: &Cx) -> Result<Response> {
        let tag = self.tag();
        let cached = matches(headers(cx).get(IF_NONE_MATCH), tag);
        let head = [
            (CACHE_CONTROL, HeaderValue::from_static("no-cache")),
            (
                ETAG,
                HeaderValue::from_str(tag).expect("a quoted hex string"),
            ),
        ];
        if cached {
            return (StatusCode::NOT_MODIFIED, head, Body::empty()).into_response(cx);
        }
        (
            head,
            [(CONTENT_TYPE, HeaderValue::from_static(self.content_type))],
            self.bytes,
        )
            .into_response(cx)
    }
}

fn matches(value: Option<&HeaderValue>, tag: &str) -> bool {
    let Some(value) = value.and_then(|v| v.to_str().ok()) else {
        return false;
    };
    value
        .split(',')
        .map(|t| t.trim().trim_start_matches("W/"))
        .any(|t| t == "*" || t == tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_in_the_list_matches() {
        let value = |s: &'static str| Some(HeaderValue::from_static(s));
        assert!(matches(value("\"a\"").as_ref(), "\"a\""));
        assert!(matches(value("\"b\", W/\"a\"").as_ref(), "\"a\""));
        assert!(matches(value("*").as_ref(), "\"a\""));
        assert!(!matches(value("\"b\"").as_ref(), "\"a\""));
        assert!(!matches(None, "\"a\""));
    }

    /// Task 181 R6, through the router: a fresh GET is a 200 with the tag, the type and
    /// `no-cache`; the tag back (alone, weak, in the middle of a list, or `*`) is a bodiless 304
    /// with the same tag; another tag is a 200 again.
    #[test]
    fn a_revalidation_is_a_bodiless_304() {
        use crate::testutil::{HOST, send};
        let fresh = send(Method::GET, "/style.css", &[("host", HOST)], "");
        assert_eq!(fresh.status, StatusCode::OK);
        let tag = fresh.header("etag").expect("an ETag").to_string();
        assert!(tag.starts_with('"') && tag.ends_with('"'), "{tag}");
        assert_eq!(fresh.header("cache-control"), Some("no-cache"));
        assert!(
            fresh
                .header("content-type")
                .is_some_and(|t| t.starts_with("text/css")),
            "{:?}",
            fresh.header("content-type")
        );
        assert!(!fresh.body.is_empty());

        let again = |value: &str| {
            send(
                Method::GET,
                "/style.css",
                &[("host", HOST), ("if-none-match", value)],
                "",
            )
        };
        for value in [
            tag.clone(),
            format!("W/{tag}"),
            format!("\"x\", {tag}, \"y\""),
            "*".into(),
        ] {
            let cached = again(&value);
            assert_eq!(
                cached.status,
                StatusCode::NOT_MODIFIED,
                "If-None-Match: {value}"
            );
            assert!(cached.body.is_empty(), "If-None-Match: {value}: no body");
            assert_eq!(cached.header("etag"), Some(tag.as_str()), "{value}");
        }
        let changed = again("\"0000000000000000\"");
        assert_eq!(changed.status, StatusCode::OK);
        assert_eq!(changed.body, fresh.body);
    }
}
