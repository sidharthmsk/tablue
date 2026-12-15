use axum::{
    Json,
    extract::{Path, State},
};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgExecutor};
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::{
        password,
        session::{self, AdminUser},
        token::{hash_token, new_token},
    },
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    state::AppState,
    users::{self, NewUser, Role, User},
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateInviteRequest {
    pub email: String,
    pub role: Role,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InviteLink {
    /// Path only (`/invite/<token>`); the browser adds its own origin.
    pub link: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum InviteKind {
    Invite,
    Reset,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InviteInfo {
    pub kind: InviteKind,
    pub email: String,
    pub name: Option<String>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AcceptInviteRequest {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    pub password: String,
}

#[derive(sqlx::FromRow)]
struct OpenInvite {
    kind: String,
    email: String,
    role: Option<String>,
    user_id: Option<String>,
    name: Option<String>,
}

impl OpenInvite {
    fn kind(&self) -> InviteKind {
        if self.kind == "reset" {
            InviteKind::Reset
        } else {
            InviteKind::Invite
        }
    }
}

fn gone() -> ApiError {
    ApiError::not_found("This link has expired or was already used. Ask an admin for a new one.")
}

async fn find_open(
    conn: impl PgExecutor<'_>,
    token: &str,
    for_update: bool,
) -> sqlx::Result<Option<OpenInvite>> {
    let lock = if for_update { " FOR UPDATE OF i" } else { "" };
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT i.kind, i.email, i.role, i.user_id, u.name
         FROM tabula.invites i LEFT JOIN tabula.users u ON u.id = i.user_id
         WHERE i.token_hash = $1 AND i.used_at IS NULL AND i.expires_at > now(){lock}"
    )))
    .bind(hash_token(token))
    .fetch_optional(conn)
    .await
}

/// Stores a new single-use link and returns its path.
pub(super) async fn issue_link(
    conn: impl PgExecutor<'_>,
    kind: InviteKind,
    email: &str,
    role: Option<Role>,
    user_id: Option<&str>,
    created_by: &str,
) -> sqlx::Result<InviteLink> {
    let token = new_token();
    sqlx::query(
        "INSERT INTO tabula.invites (token_hash, kind, email, role, user_id, created_by, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, now() + interval '7 days')",
    )
    .bind(hash_token(&token))
    .bind(if kind == InviteKind::Reset { "reset" } else { "invite" })
    .bind(email)
    .bind(role.map(Role::as_str))
    .bind(user_id)
    .bind(created_by)
    .execute(conn)
    .await?;
    Ok(InviteLink {
        link: format!("/invite/{token}"),
    })
}

pub async fn create(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    ApiJson(req): ApiJson<CreateInviteRequest>,
) -> ApiResult<Json<InviteLink>> {
    state.require_passwords()?;
    let email = users::validate_email(&req.email)?;
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tabula.users WHERE lower(email) = lower($1))",
    )
    .bind(&email)
    .fetch_one(&state.pool)
    .await?;
    if taken {
        return Err(ApiError::name_taken("That email already has an account").at("email"));
    }
    let link = issue_link(
        &state.pool,
        InviteKind::Invite,
        &email,
        Some(req.role),
        None,
        &admin.id,
    )
    .await?;
    Ok(Json(link))
}

pub async fn show(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> ApiResult<Json<InviteInfo>> {
    let invite = find_open(&state.pool, &token, false)
        .await?
        .ok_or_else(gone)?;
    Ok(Json(InviteInfo {
        kind: invite.kind(),
        email: invite.email,
        name: invite.name,
    }))
}

/// Accepts an invite (creates the account) or a reset link (sets a new
/// password and ends the user's other sessions). Either way the caller ends
/// up signed in.
pub async fn accept(
    State(state): State<AppState>,
    Path(token): Path<String>,
    jar: CookieJar,
    ApiJson(req): ApiJson<AcceptInviteRequest>,
) -> ApiResult<(CookieJar, Json<User>)> {
    state.require_passwords()?;
    users::validate_password(&req.password)?;
    // Hash before taking a connection or a row lock.
    let password_hash = password::hash_blocking(req.password).await;

    let mut tx = state.pool.begin().await?;
    let invite = find_open(&mut *tx, &token, true).await?.ok_or_else(gone)?;
    let user = match invite.kind() {
        InviteKind::Invite => {
            let name = users::validate_name(req.name.as_deref().unwrap_or(""))?;
            let role = invite.role.map_or(Role::Member, Role::from);
            let user = users::insert(
                &mut tx,
                NewUser {
                    name: &name,
                    email: &invite.email,
                    role,
                    password_hash: Some(&password_hash),
                },
            )
            .await?;
            events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
            user
        }
        InviteKind::Reset => {
            let user_id = invite.user_id.as_deref().ok_or_else(gone)?;
            let target = users::find_by_id(&mut *tx, user_id)
                .await?
                .filter(|u| u.active)
                .ok_or_else(gone)?;
            sqlx::query("UPDATE tabula.users SET password_hash = $1 WHERE id = $2")
                .bind(&password_hash)
                .bind(user_id)
                .execute(&mut *tx)
                .await?;
            session::delete_all_for_user(&mut *tx, user_id).await?;
            target
        }
    };
    sqlx::query("UPDATE tabula.invites SET used_at = now() WHERE token_hash = $1")
        .bind(hash_token(&token))
        .execute(&mut *tx)
        .await?;
    let session_token = session::create(&mut *tx, &user.id).await?;
    tx.commit().await?;

    Ok((
        jar.add(session::cookie(session_token, state.secure_cookies())),
        Json(user),
    ))
}
