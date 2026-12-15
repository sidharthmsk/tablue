use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::{
        api_token::{self, ApiToken, Scope},
        session::CurrentUser,
        token_access::{self, TokenCall, TokenGrant},
    },
    error::{ApiError, ApiResult},
    state::AppState,
};

const MAX_TOKENS: usize = 50;

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateApiTokenRequest {
    pub name: String,
    /// Write when omitted.
    #[serde(default)]
    #[ts(optional)]
    pub scope: Option<Scope>,
    /// Only `grants` give access (#58). False when omitted: the whole workspace at `scope`.
    #[serde(default)]
    #[ts(optional)]
    pub restricted: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub grants: Option<Vec<TokenGrant>>,
}

/// Every key is optional; `grants` replaces the whole list.
#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateApiTokenRequest {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub scope: Option<Scope>,
    #[serde(default)]
    #[ts(optional)]
    pub restricted: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub grants: Option<Vec<TokenGrant>>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreatedApiToken {
    pub token: ApiToken,
    /// Shown once; only its hash is kept.
    pub secret: String,
}

/// What the access page needs to know about the server.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct McpSettings {
    /// `MCP_ALLOW_DELETE=1`: without it no token can delete rows, whatever its level.
    pub delete_enabled: bool,
}

fn check_name(name: &str) -> ApiResult<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::invalid_value(
            "name",
            "Name it in 1 to 100 characters",
        ));
    }
    Ok(name)
}

/// The caller's own tokens. Nobody, admins included, sees anyone else's.
pub async fn list(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> ApiResult<Json<Vec<ApiToken>>> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(api_token::list(&mut conn, &me.id).await?))
}

pub async fn settings(
    State(state): State<AppState>,
    _: CurrentUser,
) -> ApiResult<Json<McpSettings>> {
    Ok(Json(McpSettings {
        delete_enabled: state.mcp_allow_delete,
    }))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    ApiJson(req): ApiJson<CreateApiTokenRequest>,
) -> ApiResult<Json<CreatedApiToken>> {
    let name = check_name(&req.name)?;
    let mut tx = state.pool.begin().await?;
    if api_token::list(&mut tx, &me.id).await?.len() >= MAX_TOKENS {
        return Err(ApiError::invalid_request(
            "You have 50 tokens. Revoke one to make another.",
        ));
    }
    let grants = req.grants.unwrap_or_default();
    token_access::validate(&mut tx, &grants).await?;
    let scope = req.scope.unwrap_or(Scope::Write);
    let (token, secret) = api_token::create(
        &mut tx,
        &me.id,
        name,
        scope,
        req.restricted.unwrap_or(false),
        &grants,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(CreatedApiToken { token, secret }))
}

/// Renames a token or changes its access. The next MCP call uses the new access.
pub async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<UpdateApiTokenRequest>,
) -> ApiResult<Json<ApiToken>> {
    let name = req.name.as_deref().map(check_name).transpose()?;
    let mut tx = state.pool.begin().await?;
    if api_token::get(&mut tx, &me.id, &id).await?.is_none() {
        return Err(ApiError::not_found("No such token"));
    }
    if let Some(grants) = &req.grants {
        token_access::validate(&mut tx, grants).await?;
    }
    api_token::update(
        &mut tx,
        &id,
        name,
        req.scope,
        req.restricted,
        req.grants.as_deref(),
    )
    .await?;
    let token = api_token::get(&mut tx, &me.id, &id)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok(Json(token))
}

/// The token's recent MCP calls, newest first.
pub async fn activity(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<TokenCall>>> {
    let mut conn = state.pool.acquire().await?;
    if api_token::get(&mut conn, &me.id, &id).await?.is_none() {
        return Err(ApiError::not_found("No such token"));
    }
    Ok(Json(token_access::recent_calls(&mut *conn, &id).await?))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if !api_token::delete(&state.pool, &me.id, &id).await? {
        return Err(ApiError::not_found("No such token"));
    }
    Ok(StatusCode::NO_CONTENT)
}
