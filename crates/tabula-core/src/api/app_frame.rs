//! `GET /app-frame/:app/:version`: the sandboxed page an app runs in (apps spec §3).

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use crate::{
    apps::{frame, store},
    auth::session::CurrentUser,
    error::ApiResult,
    ids::new_id,
    spa,
    state::AppState,
};

#[derive(Deserialize)]
pub struct FrameQuery {
    #[serde(default)]
    theme: Option<String>,
}

pub async fn serve(
    State(state): State<AppState>,
    _: CurrentUser,
    Path((app, version)): Path<(String, i32)>,
    Query(query): Query<FrameQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let js = store::js(&state.pool, &app, version).await?;
    Ok(respond(&state, &query, &headers, &js))
}

/// `GET /app-frame/draft/:draft`: a Preview draft, for the person who made it.
pub async fn serve_draft(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(draft): Path<String>,
    Query(query): Query<FrameQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let js = store::draft_js(&state.pool, &draft, &me.id).await?;
    Ok(respond(&state, &query, &headers, &js))
}

fn respond(state: &AppState, query: &FrameQuery, headers: &HeaderMap, js: &str) -> Response {
    let origin = state.public_origin.clone().unwrap_or_else(|| {
        let host = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("localhost");
        format!("http://{host}")
    });
    let nonce = new_id("n", 22);
    let html = frame::page(
        query.theme.as_deref().unwrap_or("light"),
        &nonce,
        &spa::runtime_url,
        js,
    );
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
            (header::CONTENT_SECURITY_POLICY, frame::csp(&origin, &nonce)),
            (header::CACHE_CONTROL, "no-store".to_owned()),
            (header::REFERRER_POLICY, "no-referrer".to_owned()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        html,
    )
        .into_response()
}
