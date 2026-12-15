use std::{convert::Infallible, net::SocketAddr};

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::request::Parts,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use sqlx::{AssertSqlSafe, PgExecutor, PgPool};

use crate::{
    auth::token::{hash_token, new_token},
    error::ApiError,
    state::AppState,
    users::{Role, USER_COLUMNS, User, UserRow},
};

pub const COOKIE: &str = "tabula_session";

pub async fn create(conn: impl PgExecutor<'_>, user_id: &str) -> sqlx::Result<String> {
    let token = new_token();
    sqlx::query("INSERT INTO tabula.sessions (token_hash, user_id) VALUES ($1, $2)")
        .bind(hash_token(&token))
        .bind(user_id)
        .execute(conn)
        .await?;
    Ok(token)
}

pub async fn delete(conn: impl PgExecutor<'_>, token: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM tabula.sessions WHERE token_hash = $1")
        .bind(hash_token(token))
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn delete_all_for_user(conn: impl PgExecutor<'_>, user_id: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM tabula.sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// The browser keeps the cookie for as long as it allows; the server ends
/// the session after 30 idle days.
pub fn cookie(token: String, secure: bool) -> Cookie<'static> {
    Cookie::build((COOKIE, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .permanent()
        .build()
}

pub fn removal_cookie() -> Cookie<'static> {
    Cookie::build((COOKIE, "")).path("/").build()
}

async fn lookup(pool: &PgPool, token: &str) -> sqlx::Result<Option<User>> {
    #[derive(sqlx::FromRow)]
    struct SessionRow {
        #[sqlx(flatten)]
        user: UserRow,
        stale: bool,
    }
    let hash = hash_token(token);
    let columns = USER_COLUMNS
        .split(", ")
        .map(|c| format!("u.{c}"))
        .collect::<Vec<_>>()
        .join(", ");
    let row: Option<SessionRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {columns}, s.last_seen_at < now() - interval '1 hour' AS stale
         FROM tabula.sessions s JOIN tabula.users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.last_seen_at > now() - interval '30 days' AND u.active"
    )))
    .bind(&hash)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    if row.stale {
        sqlx::query("UPDATE tabula.sessions SET last_seen_at = now() WHERE token_hash = $1")
            .bind(&hash)
            .execute(pool)
            .await?;
    }
    Ok(Some(row.user.into()))
}

/// The user behind the request's session cookie.
pub async fn session_user(parts: &Parts, state: &AppState) -> Result<User, ApiError> {
    let jar = CookieJar::from_headers(&parts.headers);
    let token = jar
        .get(COOKIE)
        .map(|c| c.value().to_owned())
        .ok_or_else(|| ApiError::unauthenticated("Log in to continue"))?;
    lookup(&state.pool, &token)
        .await?
        .ok_or_else(|| ApiError::unauthenticated("Your session has ended. Log in again."))
}

/// The signed-in user. Rejects with 401 when there is no valid session, and
/// with 403 for requests from apps, which may only use the record endpoints.
pub struct CurrentUser(pub User);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        if crate::auth::app_session::header(parts).is_some() {
            return Err(ApiError::app_forbidden(
                "Apps can only read and write records",
            ));
        }
        session_user(parts, state).await.map(CurrentUser)
    }
}

/// The signed-in user, who must be an admin. Rejects with 403 otherwise.
pub struct AdminUser(pub User);

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let CurrentUser(user) = CurrentUser::from_request_parts(parts, state).await?;
        if user.role != Role::Admin {
            return Err(ApiError::forbidden("Only admins can manage people"));
        }
        Ok(AdminUser(user))
    }
}

/// The client's address as a string. Behind a trusted proxy that's the
/// right-most `X-Forwarded-For` entry; otherwise the peer address, or
/// "unknown" when the server wasn't started with connect info.
pub struct ClientIp(pub String);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Infallible> {
        let forwarded = state
            .trust_proxy
            .then(|| {
                parts
                    .headers
                    .get("x-forwarded-for")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.rsplit(',').next())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .flatten();
        Ok(ClientIp(forwarded.unwrap_or_else(|| {
            parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map_or_else(|| "unknown".to_owned(), |ci| ci.0.ip().to_string())
        })))
    }
}
