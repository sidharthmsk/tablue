//! Changing the schema with a personal access token as well as a session:
//! the MCP schema tools, and the few REST routes that take a token
//! (`POST /api/projects`, `POST /api/projects/{id}/tables`,
//! `POST /api/tables/{id}/fields` and `PATCH /api/fields/{id}`).
//!
//! The same rules hold over MCP and REST:
//! - A whole-workspace token needs write scope. Read tokens are refused.
//! - A restricted token (#58) needs write on a project to add a table to it,
//!   and write on a table to add or rename its fields. A project or table it
//!   can't see answers as if it didn't exist.
//! - A restricted token may create a project only if it can write somewhere.
//!   The new project is granted to that token at write, so it can fill it in;
//!   no other token or grant changes.
//! - A link field may only point at a table the token can read.
//!
//! A session is the signed-in user, who can change any schema, as before.

use axum::{extract::FromRequestParts, http::request::Parts};
use sqlx::PgConnection;

use crate::{
    auth::{
        api_token::{self, TokenUser},
        session,
        token_access::{MAX_GRANTS, TokenLevel},
    },
    error::{ApiError, ApiResult},
    state::AppState,
    users::User,
};

const READ_ONLY: &str = "This access token is read-only.";

/// Who is changing the schema.
#[derive(Clone, Copy)]
pub enum Actor<'a> {
    Session(&'a User),
    Token(&'a TokenUser),
}

impl Actor<'_> {
    pub fn user(&self) -> &User {
        match self {
            Self::Session(user) => user,
            Self::Token(token) => &token.user,
        }
    }

    /// Whether this caller may create a project at all.
    pub fn may_create_project(&self) -> ApiResult<()> {
        match self {
            Self::Session(_) => Ok(()),
            Self::Token(t) if t.rules.writes_anywhere() => Ok(()),
            Self::Token(t) if t.rules.restricted() => Err(ApiError::forbidden(
                "This access token can't create projects: it can't write to any project or table.",
            )),
            Self::Token(_) => Err(ApiError::forbidden(READ_ONLY)),
        }
    }

    /// Gives a restricted token write on the project it just created.
    /// Whole-workspace tokens and sessions already reach it.
    pub async fn grant_new_project(
        &self,
        conn: &mut PgConnection,
        project_id: &str,
    ) -> ApiResult<()> {
        let Self::Token(t) = self else { return Ok(()) };
        if !t.rules.restricted() {
            return Ok(());
        }
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM tabula.api_token_grants WHERE token_id = $1")
                .bind(&t.token_id)
                .fetch_one(&mut *conn)
                .await?;
        if count >= MAX_GRANTS as i64 {
            return Err(ApiError::invalid_request(format!(
                "This access token already has {MAX_GRANTS} grants, so it can't be given a new project"
            )));
        }
        sqlx::query(
            "INSERT INTO tabula.api_token_grants (token_id, project_id, level) VALUES ($1, $2, 'write')",
        )
        .bind(&t.token_id)
        .bind(project_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Checks the caller may add tables to the project.
    pub fn check_project(&self, project_id: &str) -> ApiResult<()> {
        let Self::Token(t) = self else { return Ok(()) };
        match t.rules.project_level(project_id) {
            TokenLevel::None => Err(ApiError::not_found("No such project")),
            TokenLevel::Read if t.rules.restricted() => Err(ApiError::forbidden(
                "This access token can only read this project.",
            )),
            TokenLevel::Read => Err(ApiError::forbidden(READ_ONLY)),
            TokenLevel::Write | TokenLevel::Delete => Ok(()),
        }
    }

    /// The token's level on a table, or None for a session. Missing tables are `TokenLevel::None`.
    async fn table_level(
        &self,
        conn: &mut PgConnection,
        table_id: &str,
    ) -> ApiResult<Option<TokenLevel>> {
        let Self::Token(t) = self else {
            return Ok(None);
        };
        let project: Option<String> =
            sqlx::query_scalar("SELECT project_id FROM tabula.tables WHERE id = $1")
                .bind(table_id)
                .fetch_optional(&mut *conn)
                .await?;
        Ok(Some(
            project.map_or(TokenLevel::None, |p| t.rules.level(&p, table_id)),
        ))
    }

    /// Checks the caller may add or rename the table's fields.
    pub async fn check_table(&self, conn: &mut PgConnection, table_id: &str) -> ApiResult<()> {
        let restricted = matches!(self, Self::Token(t) if t.rules.restricted());
        match self.table_level(conn, table_id).await? {
            None | Some(TokenLevel::Write | TokenLevel::Delete) => Ok(()),
            Some(TokenLevel::None) => Err(ApiError::not_found("No such table")),
            Some(TokenLevel::Read) if restricted => Err(ApiError::forbidden(
                "This access token can only read this table.",
            )),
            Some(TokenLevel::Read) => Err(ApiError::forbidden(READ_ONLY)),
        }
    }

    /// Checks a link field's target is a table the caller can read. A hidden
    /// table gets the same answer as a missing one.
    pub async fn check_link_target(
        &self,
        conn: &mut PgConnection,
        table_id: &str,
    ) -> ApiResult<()> {
        match self.table_level(conn, table_id).await? {
            Some(TokenLevel::None) => Err(ApiError::invalid_value(
                "options.linkTableId",
                "That table no longer exists",
            )),
            _ => Ok(()),
        }
    }
}

/// A REST caller that may be a session or a personal access token
/// (`Authorization: Bearer tab_…`). Only the schema routes above use it.
///
/// A bearer token wins over a cookie. A bad token is 401; a whole-workspace
/// read token is 403 here, before the handler runs. Restricted tokens are
/// checked per project or table by the handler.
pub enum SchemaCaller {
    Session(User),
    Token(TokenUser),
}

impl SchemaCaller {
    pub fn actor(&self) -> Actor<'_> {
        match self {
            Self::Session(user) => Actor::Session(user),
            Self::Token(token) => Actor::Token(token),
        }
    }
}

impl FromRequestParts<AppState> for SchemaCaller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        if crate::auth::app_session::header(parts).is_some() {
            return Err(ApiError::app_forbidden(
                "Apps can only read and write records",
            ));
        }
        if parts
            .headers
            .contains_key(axum::http::header::AUTHORIZATION)
        {
            let Some(secret) = api_token::bearer(&parts.headers) else {
                return Err(ApiError::unauthenticated(
                    "Send a Tablue access token as Authorization: Bearer <token>",
                ));
            };
            let Some(token) = api_token::lookup(&state.pool, secret).await? else {
                return Err(ApiError::unauthenticated(
                    "This access token is revoked or invalid.",
                ));
            };
            // Shares the MCP budget, so a token can't double its rate by using both.
            if !state.mcp_limiter.try_acquire(&token.token_id) {
                return Err(ApiError::rate_limited());
            }
            if !token.rules.restricted() && !token.rules.writes_anywhere() {
                return Err(ApiError::forbidden(READ_ONLY));
            }
            return Ok(Self::Token(token));
        }
        session::session_user(parts, state).await.map(Self::Session)
    }
}
