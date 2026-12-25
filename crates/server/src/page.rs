//! The admin page at `/admin`: three files built into the program. It holds no
//! data of its own and asks for everything with the admin key.

use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::http::Server;

// The same files are the screens of the manager app, in `manager/`.

/// Only the page's own files run or load, and no other page may frame it.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn file(kind: &'static str, content: &'static str) -> Response {
    let headers = [
        (header::CONTENT_TYPE, kind),
        (header::CONTENT_SECURITY_POLICY, POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        // A new version of the server has a new page.
        (header::CACHE_CONTROL, "no-cache"),
    ];
    (headers, content).into_response()
}

pub fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route(
            "/admin",
            get(|| async { file("text/html; charset=utf-8", include_str!("../ui/index.html")) }),
        )
        .route(
            "/admin/admin.js",
            get(|| async {
                file(
                    "text/javascript; charset=utf-8",
                    include_str!("../ui/admin/admin.js"),
                )
            }),
        )
        .route(
            "/admin/admin.css",
            get(|| async {
                file(
                    "text/css; charset=utf-8",
                    include_str!("../ui/admin/admin.css"),
                )
            }),
        )
}
