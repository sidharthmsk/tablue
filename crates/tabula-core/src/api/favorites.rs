use axum::{
    extract::{Path, State},
    http::StatusCode,
};

use crate::{
    auth::session::CurrentUser,
    error::{ApiError, ApiResult},
    state::AppState,
};

/// Stars a table, view or app for the signed-in user.
pub async fn put(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(target): Path<String>,
) -> ApiResult<StatusCode> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tabula.tables WHERE id = $1)
             OR EXISTS (SELECT 1 FROM tabula.views WHERE id = $1)
             OR EXISTS (SELECT 1 FROM tabula.apps WHERE id = $1)",
    )
    .bind(&target)
    .fetch_one(&state.pool)
    .await?;
    if !exists {
        return Err(ApiError::not_found("Nothing to favorite with that ID"));
    }
    sqlx::query(
        "INSERT INTO tabula.favorites (user_id, target_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(&me.id)
    .bind(&target)
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(target): Path<String>,
) -> ApiResult<StatusCode> {
    sqlx::query("DELETE FROM tabula.favorites WHERE user_id = $1 AND target_id = $2")
        .bind(&me.id)
        .bind(&target)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
