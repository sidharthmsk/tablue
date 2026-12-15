//! Create from template (#138): the gallery and the install.

use axum::{
    Json,
    extract::{Path, State},
};

use crate::{
    api::apps::AppDetail,
    auth::session::CurrentUser,
    error::ApiResult,
    state::AppState,
    templates::{self, TemplateSummary},
};

pub async fn list(_: CurrentUser) -> Json<Vec<TemplateSummary>> {
    Json(templates::summaries())
}

pub async fn install(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((project_id, key)): Path<(String, String)>,
) -> ApiResult<Json<AppDetail>> {
    Ok(Json(
        templates::install::run(&state.pool, &me, &project_id, &key).await?,
    ))
}
