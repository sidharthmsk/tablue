use axum::{Json, extract::State, http::StatusCode};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::{
        password,
        session::{self, ClientIp, CurrentUser},
    },
    error::{ApiError, ApiResult},
    state::AppState,
    users::{self, User},
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    jar: CookieJar,
    ApiJson(req): ApiJson<LoginRequest>,
) -> ApiResult<(CookieJar, Json<User>)> {
    state.require_passwords()?;
    let email = req.email.trim().to_lowercase();
    // Every attempt counts, successful or not, and the check is atomic.
    if !state.login_ip_limiter.try_acquire(&ip) || !state.login_email_limiter.try_acquire(&email) {
        return Err(ApiError::rate_limited());
    }

    let (user, hash) = match users::find_login(&state.pool, &email).await? {
        Some((user, hash)) => (Some(user), hash),
        None => (None, None),
    };
    let password_ok = password::verify_blocking(req.password, hash).await;
    let Some(user) = user.filter(|u| password_ok && u.active) else {
        return Err(ApiError::unauthenticated("Email or password is incorrect"));
    };

    sqlx::query("DELETE FROM tabula.sessions WHERE last_seen_at < now() - interval '30 days'")
        .execute(&state.pool)
        .await?;
    let token = session::create(&state.pool, &user.id).await?;
    Ok((
        jar.add(session::cookie(token, state.secure_cookies())),
        Json(user),
    ))
}

pub async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> ApiResult<(CookieJar, StatusCode)> {
    if let Some(cookie) = jar.get(session::COOKIE) {
        session::delete(&state.pool, cookie.value()).await?;
    }
    Ok((
        jar.remove(session::removal_cookie()),
        StatusCode::NO_CONTENT,
    ))
}

pub async fn me(CurrentUser(user): CurrentUser) -> Json<User> {
    Json(user)
}
