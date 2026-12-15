//! What a personal access token may reach over MCP (#58).
//!
//! A token is either for the whole workspace at its [`Scope`], as tokens
//! always were, or restricted to its grants. A grant names a project or a
//! table and an [`TokenLevel`]. A table's grant overrides its project's, but
//! a deny (`none`) on either always wins. Tables nobody granted are denied.
//! Deleting also needs `MCP_ALLOW_DELETE=1` on the server, whatever the level.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};
use ts_rs::TS;

use crate::{
    auth::api_token::Scope,
    error::{ApiError, ApiResult},
};

/// At most this many grants per token.
pub const MAX_GRANTS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum TokenLevel {
    /// Denied: the token can't see it at all.
    None,
    Read,
    /// Read, create and update rows.
    Write,
    /// Write, and delete rows (when the server allows deleting over MCP).
    Delete,
}

impl TokenLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Read => "read",
            Self::Write => "write",
            Self::Delete => "delete",
        }
    }
}

impl From<String> for TokenLevel {
    /// Unknown values deny.
    fn from(s: String) -> Self {
        match s.as_str() {
            "read" => Self::Read,
            "write" => Self::Write,
            "delete" => Self::Delete,
            _ => Self::None,
        }
    }
}

/// A whole-workspace token's level: write tokens could always delete when the server allowed it.
pub fn scope_level(scope: Scope) -> TokenLevel {
    match scope {
        Scope::Read => TokenLevel::Read,
        Scope::Write => TokenLevel::Delete,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TokenGrant {
    /// Exactly one of `projectId` and `tableId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub table_id: Option<String>,
    pub level: TokenLevel,
}

/// A table's level from its project's grant and its own, either of which may be missing.
pub fn resolve(project: Option<TokenLevel>, table: Option<TokenLevel>) -> TokenLevel {
    if project == Some(TokenLevel::None) || table == Some(TokenLevel::None) {
        return TokenLevel::None;
    }
    table.or(project).unwrap_or(TokenLevel::None)
}

/// A token's access, ready to ask about any table.
#[derive(Clone, Debug)]
pub struct Rules {
    /// `None` for a restricted token: only grants count.
    workspace: Option<TokenLevel>,
    projects: HashMap<String, TokenLevel>,
    tables: HashMap<String, TokenLevel>,
}

impl Rules {
    pub fn workspace(scope: Scope) -> Self {
        Self {
            workspace: Some(scope_level(scope)),
            projects: HashMap::new(),
            tables: HashMap::new(),
        }
    }

    pub fn grants(grants: &[TokenGrant]) -> Self {
        let mut rules = Self {
            workspace: None,
            projects: HashMap::new(),
            tables: HashMap::new(),
        };
        for g in grants {
            if let Some(p) = &g.project_id {
                rules.projects.insert(p.clone(), g.level);
            } else if let Some(t) = &g.table_id {
                rules.tables.insert(t.clone(), g.level);
            }
        }
        rules
    }

    pub fn restricted(&self) -> bool {
        self.workspace.is_none()
    }

    /// The level on a table in `project_id`, before the server's delete switch.
    pub fn level(&self, project_id: &str, table_id: &str) -> TokenLevel {
        match self.workspace {
            Some(level) => level,
            None => resolve(
                self.projects.get(project_id).copied(),
                self.tables.get(table_id).copied(),
            ),
        }
    }

    /// Whether the token may write anywhere: write scope for a whole-workspace
    /// token, or a write (or delete) grant on some project or table.
    pub fn writes_anywhere(&self) -> bool {
        match self.workspace {
            Some(level) => level >= TokenLevel::Write,
            None => self
                .projects
                .values()
                .chain(self.tables.values())
                .any(|l| *l >= TokenLevel::Write),
        }
    }

    /// The level on a project itself, for listing a project with no tables.
    pub fn project_level(&self, project_id: &str) -> TokenLevel {
        match self.workspace {
            Some(level) => level,
            None => self
                .projects
                .get(project_id)
                .copied()
                .unwrap_or(TokenLevel::None),
        }
    }
}

/// Every table with its project, in workspace order.
pub async fn all_tables(conn: impl PgExecutor<'_>) -> sqlx::Result<Vec<(String, String)>> {
    sqlx::query_as(
        "SELECT t.id, t.project_id FROM tabula.tables t JOIN tabula.projects p ON p.id = t.project_id
         ORDER BY p.\"order\", p.id, t.\"order\", t.id",
    )
    .fetch_all(conn)
    .await
}

/// The grants of these tokens, by token ID.
pub async fn grants_of(
    conn: impl PgExecutor<'_>,
    token_ids: &[String],
) -> sqlx::Result<HashMap<String, Vec<TokenGrant>>> {
    let rows: Vec<(String, Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT g.token_id, g.project_id, g.table_id, g.level FROM tabula.api_token_grants g
         LEFT JOIN tabula.projects p ON p.id = coalesce(g.project_id,
           (SELECT project_id FROM tabula.tables WHERE id = g.table_id))
         LEFT JOIN tabula.tables t ON t.id = g.table_id
         WHERE g.token_id = ANY($1)
         ORDER BY p.\"order\", p.id, g.table_id IS NOT NULL, t.\"order\", t.id",
    )
    .bind(token_ids)
    .fetch_all(conn)
    .await?;
    let mut out: HashMap<String, Vec<TokenGrant>> = HashMap::new();
    for (token, project_id, table_id, level) in rows {
        out.entry(token).or_default().push(TokenGrant {
            project_id,
            table_id,
            level: level.into(),
        });
    }
    Ok(out)
}

/// Checks a list of grants: each names one project or table that exists, at most once.
pub async fn validate(conn: &mut PgConnection, grants: &[TokenGrant]) -> ApiResult<()> {
    if grants.len() > MAX_GRANTS {
        return Err(ApiError::invalid_value(
            "grants",
            format!("A token takes at most {MAX_GRANTS} grants"),
        ));
    }
    let projects: HashSet<String> = sqlx::query_scalar("SELECT id FROM tabula.projects")
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .collect();
    let tables: HashSet<String> = sqlx::query_scalar("SELECT id FROM tabula.tables")
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .collect();
    let mut seen = HashSet::new();
    for (i, g) in grants.iter().enumerate() {
        let path = format!("grants[{i}]");
        let target = match (&g.project_id, &g.table_id) {
            (Some(p), None) if projects.contains(p) => p,
            (None, Some(t)) if tables.contains(t) => t,
            (Some(_), None) | (None, Some(_)) => {
                return Err(ApiError::invalid_value(&path, "No such project or table"));
            }
            _ => {
                return Err(ApiError::invalid_value(
                    &path,
                    "Name a project or a table, not both",
                ));
            }
        };
        if !seen.insert(target.clone()) {
            return Err(ApiError::invalid_value(
                &path,
                "Each project or table takes one grant",
            ));
        }
    }
    Ok(())
}

/// Replaces a token's grants. Run [`validate`] first.
pub async fn replace(
    conn: &mut PgConnection,
    token_id: &str,
    grants: &[TokenGrant],
) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM tabula.api_token_grants WHERE token_id = $1")
        .bind(token_id)
        .execute(&mut *conn)
        .await?;
    for g in grants {
        sqlx::query(
            "INSERT INTO tabula.api_token_grants (token_id, project_id, table_id, level)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(token_id)
        .bind(&g.project_id)
        .bind(&g.table_id)
        .bind(g.level.as_str())
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum CallOutcome {
    Ok,
    /// The token's access refused it.
    Denied,
    /// Allowed, but the tool failed, such as on bad input.
    Error,
}

impl CallOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Denied => "denied",
            Self::Error => "error",
        }
    }
}

impl From<String> for CallOutcome {
    fn from(s: String) -> Self {
        match s.as_str() {
            "ok" => Self::Ok,
            "denied" => Self::Denied,
            _ => Self::Error,
        }
    }
}

/// Calls kept per token.
const KEEP_CALLS: i64 = 100;

/// Notes a tool call for the token's activity list, keeping the newest [`KEEP_CALLS`].
pub async fn record_call(
    conn: &mut PgConnection,
    token_id: &str,
    tool: &str,
    table_id: Option<&str>,
    outcome: CallOutcome,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO tabula.api_token_calls (token_id, tool, table_id, outcome) VALUES ($1, $2, $3, $4)",
    )
    .bind(token_id)
    .bind(tool)
    .bind(table_id)
    .bind(outcome.as_str())
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "DELETE FROM tabula.api_token_calls WHERE token_id = $1 AND id <= (
           SELECT id FROM tabula.api_token_calls WHERE token_id = $1 ORDER BY id DESC OFFSET $2 LIMIT 1)",
    )
    .bind(token_id)
    .bind(KEEP_CALLS)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TokenCall {
    pub tool: String,
    /// What the agent named; the table may since have gone.
    pub table_id: Option<String>,
    /// Null when there's no such table (any more), or the call named none.
    pub table_name: Option<String>,
    #[sqlx(try_from = "String")]
    pub outcome: CallOutcome,
    /// RFC 3339, UTC.
    pub at: String,
}

pub async fn recent_calls(
    conn: impl PgExecutor<'_>,
    token_id: &str,
) -> sqlx::Result<Vec<TokenCall>> {
    sqlx::query_as(
        "SELECT c.tool, c.table_id, t.name AS table_name, c.outcome,
                to_char(c.at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at
         FROM tabula.api_token_calls c LEFT JOIN tabula.tables t ON t.id = c.table_id
         WHERE c.token_id = $1 ORDER BY c.id DESC LIMIT 50",
    )
    .bind(token_id)
    .fetch_all(conn)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenLevel as L;

    #[test]
    fn a_table_grant_overrides_its_project() {
        assert_eq!(resolve(Some(L::Read), Some(L::Write)), L::Write);
        assert_eq!(resolve(Some(L::Delete), Some(L::Read)), L::Read);
        assert_eq!(resolve(Some(L::Write), None), L::Write);
        assert_eq!(resolve(None, Some(L::Read)), L::Read);
    }

    #[test]
    fn deny_always_wins() {
        assert_eq!(resolve(Some(L::Delete), Some(L::None)), L::None);
        assert_eq!(resolve(Some(L::None), Some(L::Delete)), L::None);
        assert_eq!(resolve(Some(L::None), None), L::None);
    }

    #[test]
    fn nothing_granted_is_denied() {
        assert_eq!(resolve(None, None), L::None);
    }

    #[test]
    fn workspace_tokens_keep_their_old_reach() {
        let read = Rules::workspace(Scope::Read);
        let write = Rules::workspace(Scope::Write);
        assert!(!read.restricted());
        assert_eq!(read.level("prj_a", "tbl_a"), L::Read);
        assert_eq!(write.level("prj_a", "tbl_a"), L::Delete);
        assert_eq!(write.project_level("prj_a"), L::Delete);
    }

    #[test]
    fn restricted_rules_read_their_grants() {
        let g = |p: Option<&str>, t: Option<&str>, level| TokenGrant {
            project_id: p.map(str::to_owned),
            table_id: t.map(str::to_owned),
            level,
        };
        let rules = Rules::grants(&[
            g(Some("prj_sales"), None, L::Write),
            g(None, Some("tbl_secret"), L::None),
            g(None, Some("tbl_deals"), L::Delete),
            g(Some("prj_hr"), None, L::None),
            g(None, Some("tbl_roles"), L::Read),
        ]);
        assert!(rules.restricted());
        assert_eq!(rules.level("prj_sales", "tbl_clients"), L::Write);
        assert_eq!(rules.level("prj_sales", "tbl_secret"), L::None);
        assert_eq!(rules.level("prj_sales", "tbl_deals"), L::Delete);
        assert_eq!(
            rules.level("prj_hr", "tbl_roles"),
            L::None,
            "a project deny wins over a table allow"
        );
        assert_eq!(rules.level("prj_other", "tbl_x"), L::None);
        assert_eq!(rules.project_level("prj_sales"), L::Write);
        assert_eq!(rules.project_level("prj_other"), L::None);
    }

    #[test]
    fn writes_anywhere_needs_a_write_grant_or_scope() {
        let g = |p: Option<&str>, t: Option<&str>, level| TokenGrant {
            project_id: p.map(str::to_owned),
            table_id: t.map(str::to_owned),
            level,
        };
        assert!(Rules::workspace(Scope::Write).writes_anywhere());
        assert!(!Rules::workspace(Scope::Read).writes_anywhere());
        assert!(!Rules::grants(&[]).writes_anywhere());
        assert!(!Rules::grants(&[g(Some("prj_a"), None, L::Read)]).writes_anywhere());
        assert!(Rules::grants(&[g(None, Some("tbl_a"), L::Write)]).writes_anywhere());
        assert!(Rules::grants(&[g(Some("prj_a"), None, L::Delete)]).writes_anywhere());
    }

    #[test]
    fn levels_order_by_reach() {
        assert!(L::None < L::Read && L::Read < L::Write && L::Write < L::Delete);
        assert_eq!(TokenLevel::from("bogus".to_owned()), L::None);
        assert_eq!(TokenLevel::from("delete".to_owned()), L::Delete);
    }
}
