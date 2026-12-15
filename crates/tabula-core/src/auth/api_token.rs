//! Personal access tokens, which AI agents send to the MCP server as
//! `Authorization: Bearer tab_…`. Only the SHA-256 is stored, as for sessions.

use axum::http::{HeaderMap, header};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgConnection, PgExecutor, PgPool};
use ts_rs::TS;

use crate::{
    auth::{
        token::{hash_token, new_token},
        token_access::{self, Rules, TokenGrant},
    },
    ids,
    users::{USER_COLUMNS, User, UserRow},
};

/// Tokens start with this, so they're easy to spot in config files and logs.
pub const PREFIX: &str = "tab_";

tokio::task_local! {
    /// The ID of the access token a call acts through, set while an MCP tool
    /// runs. Records created meanwhile note it in `_created_token`, so a
    /// token can find the rows it made (#143).
    pub static ACTING: String;
}

/// The access token the current call acts through, if any.
pub fn acting() -> Option<String> {
    ACTING.try_with(Clone::clone).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Scope {
    /// Reads only.
    Read,
    /// Reads, and creates and updates records.
    Write,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

impl From<String> for Scope {
    fn from(s: String) -> Self {
        if s == "write" {
            Self::Write
        } else {
            Self::Read
        }
    }
}

#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ApiToken {
    pub id: String,
    pub name: String,
    /// The token's last 4 characters.
    pub hint: String,
    /// The whole workspace's level when not `restricted`.
    #[sqlx(try_from = "String")]
    pub scope: Scope,
    /// Only `grants` give access (#58); otherwise the token reaches the whole workspace at `scope`.
    pub restricted: bool,
    /// Projects and tables with their levels. Kept but unused while not restricted.
    #[sqlx(skip)]
    pub grants: Vec<TokenGrant>,
    /// RFC 3339, UTC.
    pub created_at: String,
    /// RFC 3339, UTC; null until first used.
    pub last_used_at: Option<String>,
}

const TOKEN_COLUMNS: &str = "id, name, hint, scope, restricted,
    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    to_char(last_used_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_used_at";

/// Creates a token and returns it with the secret, which is never shown again.
pub async fn create(
    conn: &mut PgConnection,
    user_id: &str,
    name: &str,
    scope: Scope,
    restricted: bool,
    grants: &[TokenGrant],
) -> sqlx::Result<(ApiToken, String)> {
    let secret = format!("{PREFIX}{}", new_token());
    let hint = &secret[secret.len() - 4..];
    let id: sqlx::Result<String> = ids::fresh!("tok", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.api_tokens (id, user_id, name, token_hash, hint, scope, restricted)
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(user_id)
        .bind(name)
        .bind(hash_token(&secret))
        .bind(hint)
        .bind(scope.as_str())
        .bind(restricted)
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    });
    let id = id?;
    token_access::replace(conn, &id, grants).await?;
    let token = get(conn, user_id, &id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    Ok((token, secret))
}

pub async fn list(conn: &mut PgConnection, user_id: &str) -> sqlx::Result<Vec<ApiToken>> {
    let mut tokens: Vec<ApiToken> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {TOKEN_COLUMNS} FROM tabula.api_tokens WHERE user_id = $1 ORDER BY created_at, id"
    )))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let ids: Vec<String> = tokens.iter().map(|t| t.id.clone()).collect();
    let mut grants = token_access::grants_of(&mut *conn, &ids).await?;
    for t in &mut tokens {
        t.grants = grants.remove(&t.id).unwrap_or_default();
    }
    Ok(tokens)
}

/// One of the user's tokens, with its grants.
pub async fn get(
    conn: &mut PgConnection,
    user_id: &str,
    id: &str,
) -> sqlx::Result<Option<ApiToken>> {
    let token: Option<ApiToken> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {TOKEN_COLUMNS} FROM tabula.api_tokens WHERE id = $1 AND user_id = $2"
    )))
    .bind(id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(mut token) = token else {
        return Ok(None);
    };
    token.grants = token_access::grants_of(&mut *conn, std::slice::from_ref(&token.id))
        .await?
        .remove(&token.id)
        .unwrap_or_default();
    Ok(Some(token))
}

/// Changes a token's name, scope or access. Run `token_access::validate` on new grants first.
pub async fn update(
    conn: &mut PgConnection,
    id: &str,
    name: Option<&str>,
    scope: Option<Scope>,
    restricted: Option<bool>,
    grants: Option<&[TokenGrant]>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE tabula.api_tokens SET name = coalesce($2, name), scope = coalesce($3, scope),
           restricted = coalesce($4, restricted) WHERE id = $1",
    )
    .bind(id)
    .bind(name)
    .bind(scope.map(Scope::as_str))
    .bind(restricted)
    .execute(&mut *conn)
    .await?;
    if let Some(grants) = grants {
        token_access::replace(conn, id, grants).await?;
    }
    Ok(())
}

/// Revokes one of the user's tokens. False when they have no such token.
pub async fn delete(conn: impl PgExecutor<'_>, user_id: &str, id: &str) -> sqlx::Result<bool> {
    let res = sqlx::query("DELETE FROM tabula.api_tokens WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(conn)
        .await?;
    Ok(res.rows_affected() == 1)
}

/// Who a request's bearer token belongs to.
pub struct TokenUser {
    pub token_id: String,
    /// What its owner called it, such as "Claude Code".
    pub name: String,
    pub scope: Scope,
    /// What the token reaches: the whole workspace at `scope`, or its grants.
    pub rules: Rules,
    pub user: User,
}

/// The `Bearer` token from the Authorization header, if any.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|t| !t.is_empty())
}

/// The token's owner, when the token exists and they are still active.
pub async fn lookup(pool: &PgPool, secret: &str) -> sqlx::Result<Option<TokenUser>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        user: UserRow,
        token_id: String,
        token_name: String,
        #[sqlx(try_from = "String")]
        scope: Scope,
        restricted: bool,
        stale: bool,
    }
    let columns = USER_COLUMNS
        .split(", ")
        .map(|c| format!("u.{c}"))
        .collect::<Vec<_>>()
        .join(", ");
    let row: Option<Row> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {columns}, k.id AS token_id, k.name AS token_name, k.scope, k.restricted,
                coalesce(k.last_used_at < now() - interval '1 minute', true) AS stale
         FROM tabula.api_tokens k JOIN tabula.users u ON u.id = k.user_id
         WHERE k.token_hash = $1 AND u.active"
    )))
    .bind(hash_token(secret))
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    if row.stale {
        sqlx::query("UPDATE tabula.api_tokens SET last_used_at = now() WHERE id = $1")
            .bind(&row.token_id)
            .execute(pool)
            .await?;
    }
    let rules = if row.restricted {
        let grants = token_access::grants_of(pool, std::slice::from_ref(&row.token_id))
            .await?
            .remove(&row.token_id)
            .unwrap_or_default();
        Rules::grants(&grants)
    } else {
        Rules::workspace(row.scope)
    };
    Ok(Some(TokenUser {
        token_id: row.token_id,
        name: row.token_name,
        scope: row.scope,
        rules,
        user: row.user.into(),
    }))
}
