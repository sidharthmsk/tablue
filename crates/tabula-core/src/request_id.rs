use std::time::Instant;

use axum::{extract::Request, http::HeaderValue, middleware::Next, response::Response};
use tracing::Instrument;

use crate::ids::new_id;

tokio::task_local! {
    static REQUEST_ID: String;
}

/// The current request's ID, readable anywhere inside the request's future.
pub fn current() -> Option<String> {
    REQUEST_ID.try_with(Clone::clone).ok()
}

/// Invite and reset links carry their secret in the path, so logs record a
/// placeholder instead of the token.
fn redact_path(path: &str) -> String {
    for prefix in ["/api/invites/", "/invite/"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            let tail = rest.find('/').map_or("", |i| &rest[i..]);
            return format!("{prefix}:token{tail}");
        }
    }
    path.to_owned()
}

pub async fn middleware(req: Request, next: Next) -> Response {
    let id = new_id("req", 12);
    let span = tracing::info_span!(
        "request",
        request_id = %id,
        method = %req.method(),
        path = %redact_path(req.uri().path()),
    );
    let started = Instant::now();
    let mut res = REQUEST_ID
        .scope(id.clone(), next.run(req))
        .instrument(span.clone())
        .await;
    span.in_scope(|| {
        tracing::info!(
            status = res.status().as_u16(),
            ms = started.elapsed().as_millis() as u64,
            "response"
        )
    });
    res.headers_mut().insert(
        "x-request-id",
        HeaderValue::from_str(&id).expect("ids are ASCII"),
    );
    res
}
