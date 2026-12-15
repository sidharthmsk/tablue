use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use sqlx::AssertSqlSafe;
use ts_rs::TS;

use crate::{
    api::{
        invites::{InviteKind, InviteLink, issue_link},
        json::ApiJson,
    },
    auth::session::{self, AdminUser},
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    state::AppState,
    users::{self, Role, USER_COLUMNS, User, UserRow},
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateUserRequest {
    #[serde(default)]
    #[ts(optional)]
    pub active: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub role: Option<Role>,
}

/// Changes someone's role or deactivates them. Deactivated users keep their
/// row, so their name still shows in User fields, but their sessions end.
pub async fn update(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(user_id): Path<String>,
    ApiJson(req): ApiJson<UpdateUserRequest>,
) -> ApiResult<Json<User>> {
    if user_id == admin.id && (req.active == Some(false) || req.role == Some(Role::Member)) {
        return Err(ApiError::invalid_request(
            "You can't deactivate or demote yourself",
        ));
    }
    let removes_admin = req.active == Some(false) || req.role == Some(Role::Member);
    let mut tx = state.pool.begin().await?;
    if removes_admin {
        // Serialise concurrent demotions so each one sees the other's result.
        sqlx::query(
            "SELECT id FROM tabula.users WHERE role = 'admin' AND active ORDER BY id FOR UPDATE",
        )
        .fetch_all(&mut *tx)
        .await?;
    }
    let row: UserRow = sqlx::query_as(AssertSqlSafe(format!(
        "UPDATE tabula.users SET active = coalesce($2, active), role = coalesce($3, role)
         WHERE id = $1 RETURNING {USER_COLUMNS}"
    )))
    .bind(&user_id)
    .bind(req.active)
    .bind(req.role.map(Role::as_str))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("No such user"))?;
    if removes_admin {
        let any_admin: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tabula.users WHERE role = 'admin' AND active)",
        )
        .fetch_one(&mut *tx)
        .await?;
        if !any_admin {
            return Err(ApiError::invalid_request(
                "Tablue needs at least one active admin",
            ));
        }
    }
    if removes_admin {
        // Links they issued would otherwise outlive their admin rights.
        sqlx::query("DELETE FROM tabula.invites WHERE created_by = $1 AND used_at IS NULL")
            .bind(&user_id)
            .execute(&mut *tx)
            .await?;
    }
    if req.active == Some(false) {
        session::delete_all_for_user(&mut *tx, &user_id).await?;
        sqlx::query("DELETE FROM tabula.invites WHERE user_id = $1 AND used_at IS NULL")
            .bind(&user_id)
            .execute(&mut *tx)
            .await?;
    }
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(Json(row.into()))
}

pub async fn reset_link(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(user_id): Path<String>,
) -> ApiResult<Json<InviteLink>> {
    state.require_passwords()?;
    let user = users::find_by_id(&state.pool, &user_id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such user"))?;
    if !user.active {
        return Err(ApiError::invalid_request(
            "Reactivate this person before resetting their password",
        ));
    }
    let link = issue_link(
        &state.pool,
        InviteKind::Reset,
        &user.email,
        None,
        Some(&user.id),
        &admin.id,
    )
    .await?;
    Ok(Json(link))
}
