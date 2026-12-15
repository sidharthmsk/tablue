use axum::{
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;

use crate::error::ApiError;

#[derive(RustEmbed)]
#[folder = "../../dist/"]
#[allow_missing = true]
struct Assets;

/// Keeps invite and reset tokens in page URLs out of Referer headers.
const REFERRER_POLICY: &str = "same-origin";

/// `/app-runtime/<file>`, with its content hash so it can be cached for good.
pub fn runtime_url(file: &str) -> String {
    let version = Assets::get(&format!("app-runtime/{file}")).map_or_else(
        || "dev".to_owned(),
        |f| {
            f.metadata.sha256_hash()[..8]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        },
    );
    format!("/app-runtime/{file}?v={version}")
}

/// Serves built frontend files, and `index.html` for every other non-API
/// path so client-side routes work on reload.
pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path == "api"
        || path.starts_with("api/")
        || (path.starts_with("app-runtime/") && Assets::get(path).is_none())
    {
        return ApiError::not_found("No such endpoint").into_response();
    }
    if !path.is_empty() {
        if let Some(file) = Assets::get(path) {
            let mime = file.metadata.mimetype().to_owned();
            let runtime = path.starts_with("app-runtime/");
            // Runtime files are linked with their hash in `?v=`; chunks and fonts have it in their names.
            let versioned = runtime
                && (uri
                    .query()
                    .is_some_and(|q| q.split('&').any(|p| p.starts_with("v=")))
                    || path.starts_with("app-runtime/chunks/")
                    || path.starts_with("app-runtime/assets/"));
            let cache = if path.starts_with("assets/") || versioned {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            let mut res = (
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CACHE_CONTROL, cache.to_owned()),
                    (header::REFERRER_POLICY, REFERRER_POLICY.to_owned()),
                ],
                file.data,
            )
                .into_response();
            // App frames have an opaque origin, and module scripts and fonts are CORS requests.
            if runtime {
                res.headers_mut().insert(
                    header::ACCESS_CONTROL_ALLOW_ORIGIN,
                    header::HeaderValue::from_static("*"),
                );
            }
            return res;
        }
    }
    match Assets::get("index.html") {
        Some(index) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
                (header::REFERRER_POLICY, REFERRER_POLICY),
            ],
            index.data,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "The frontend isn't built. Run `npm run build`, or use `npm run dev` during development.",
        )
            .into_response(),
    }
}
