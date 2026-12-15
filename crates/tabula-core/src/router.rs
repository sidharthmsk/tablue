use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post},
};

use crate::{api, json_only, mcp, request_id, spa, state::AppState};

pub fn router(state: AppState) -> Router {
    state.events.start(state.pool.clone());
    state.search.start(state.pool.clone(), state.events.clone());
    state
        .files
        .start_extractor(state.pool.clone(), state.events.clone());
    Router::new()
        .nest("/api", api::routes())
        .route(
            "/mcp",
            post(mcp::handle)
                .fallback(mcp::method_not_allowed)
                .layer(DefaultBodyLimit::max(api::RECORDS_BODY_LIMIT)),
        )
        .route("/app-frame/{app}/{version}", get(api::app_frame::serve))
        .route("/app-frame/draft/{draft}", get(api::app_frame::serve_draft))
        .fallback(spa::serve)
        .layer(middleware::from_fn(json_only::middleware))
        .layer(middleware::from_fn(request_id::middleware))
        .with_state(state)
}
