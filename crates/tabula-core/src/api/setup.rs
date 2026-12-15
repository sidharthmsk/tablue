use axum::{Json, extract::State};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::{password, session},
    error::{ApiError, ApiResult},
    state::AppState,
    users::{self, NewUser, Role, User},
};

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetupStatus {
    pub needed: bool,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetupRequest {
    pub name: String,
    pub email: String,
    pub password: String,
}

pub async fn status(State(state): State<AppState>) -> ApiResult<Json<SetupStatus>> {
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tabula.users)")
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(SetupStatus { needed: !exists }))
}

/// Creates the first admin. Works only while there are no users; the table
/// lock makes two simultaneous setups wait for each other.
pub async fn create(
    State(state): State<AppState>,
    jar: CookieJar,
    ApiJson(req): ApiJson<SetupRequest>,
) -> ApiResult<(CookieJar, Json<User>)> {
    state.require_passwords()?;
    let name = users::validate_name(&req.name)?;
    let email = users::validate_email(&req.email)?;
    users::validate_password(&req.password)?;
    // Cheap check first so a set-up server doesn't spend argon2 time on this
    // public endpoint. The locked re-check below is the authoritative one.
    let already_set_up = || ApiError::forbidden("Tablue is already set up. Log in instead.");
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tabula.users)")
        .fetch_one(&state.pool)
        .await?;
    if exists {
        return Err(already_set_up());
    }
    let password_hash = password::hash_blocking(req.password).await;

    let mut tx = state.pool.begin().await?;
    sqlx::query("LOCK TABLE tabula.users IN EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tabula.users)")
        .fetch_one(&mut *tx)
        .await?;
    if exists {
        return Err(already_set_up());
    }
    let user = users::insert(
        &mut tx,
        NewUser {
            name: &name,
            email: &email,
            role: Role::Admin,
            password_hash: Some(&password_hash),
        },
    )
    .await?;
    let token = session::create(&mut *tx, &user.id).await?;
    tx.commit().await?;

    Ok((
        jar.add(session::cookie(token, state.secure_cookies())),
        Json(user),
    ))
}
