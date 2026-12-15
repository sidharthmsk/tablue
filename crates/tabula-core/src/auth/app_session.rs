//! App sessions (apps spec §2–3). The workspace page mints one when an app
//! opens and sends it as `X-Tabula-App` next to the user's session cookie;
//! the token never enters the app's frame.

use axum::{extract::FromRequestParts, http::request::Parts};
use sqlx::{PgExecutor, PgPool};

use crate::{
    apps::{GrantLevel, scope::AppScope, store},
    auth::{
        session::{CurrentUser, session_user},
        token::{hash_token, new_token},
    },
    error::{ApiError, ApiResult},
    query::Schema,
    state::AppState,
    users::User,
};

pub const HEADER: &str = "x-tabula-app";

pub fn header(parts: &Parts) -> Option<&str> {
    parts.headers.get(HEADER).and_then(|v| v.to_str().ok())
}

/// What a session runs: a saved app, or a Preview draft.
pub enum Target<'a> {
    App(&'a str),
    Draft(&'a str),
}

pub async fn create(
    conn: impl PgExecutor<'_>,
    user_id: &str,
    target: Target<'_>,
) -> sqlx::Result<String> {
    let token = new_token();
    let (app, draft) = match target {
        Target::App(id) => (Some(id), None),
        Target::Draft(id) => (None, Some(id)),
    };
    sqlx::query(
        "INSERT INTO tabula.app_sessions (token_hash, user_id, app_id, draft_id, expires_at)
         VALUES ($1, $2, $3, $4, now() + interval '12 hours')",
    )
    .bind(hash_token(&token))
    .bind(user_id)
    .bind(app)
    .bind(draft)
    .execute(conn)
    .await?;
    Ok(token)
}

/// The app or draft behind `token`, if it is unexpired and `user_id`'s.
/// Pushes the expiry back, at most once an hour. Drafts only read.
async fn lookup(pool: &PgPool, token: &str, user_id: &str) -> ApiResult<AppScope> {
    let hash = hash_token(token);
    let row: Option<(Option<String>, Option<String>, bool)> = sqlx::query_as(
        "SELECT app_id, draft_id, expires_at < now() + interval '11 hours' AS stale
         FROM tabula.app_sessions
         WHERE token_hash = $1 AND user_id = $2 AND expires_at > now()",
    )
    .bind(&hash)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    let (app_id, draft_id, stale) = row.ok_or_else(ApiError::app_session_expired)?;
    if stale {
        sqlx::query(
            "UPDATE tabula.app_sessions SET expires_at = now() + interval '12 hours' WHERE token_hash = $1",
        )
        .bind(&hash)
        .execute(pool)
        .await?;
    }
    let grants = match (app_id, draft_id) {
        (Some(app), _) => store::grants(pool, &app).await?,
        (None, Some(draft)) => store::draft_grants(pool, &draft).await?,
        (None, None) => return Err(ApiError::app_session_expired()),
    };
    Ok(AppScope { grants })
}

/// Who is calling a record endpoint: a user, and when the request comes
/// from an app, that app's grants.
pub struct RecordCaller {
    pub user: User,
    pub app: Option<AppScope>,
}

impl RecordCaller {
    /// The table as this caller may see it.
    pub fn narrow(&self, schema: Schema, need: GrantLevel) -> ApiResult<Schema> {
        match &self.app {
            Some(scope) => scope.narrow(schema, need),
            None => Ok(schema),
        }
    }
}

impl From<CurrentUser> for RecordCaller {
    fn from(CurrentUser(user): CurrentUser) -> Self {
        Self { user, app: None }
    }
}

impl FromRequestParts<AppState> for RecordCaller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let user = session_user(parts, state).await?;
        let app = match header(parts) {
            Some(token) => Some(lookup(&state.pool, token, &user.id).await?),
            None => None,
        };
        Ok(Self { user, app })
    }
}
