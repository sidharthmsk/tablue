//! SQL for apps, their grants and their versions.

use serde::Serialize;
use sqlx::{PgConnection, PgExecutor, PgPool};
use ts_rs::TS;

use crate::{
    error::{ApiError, ApiResult, is_unique_violation},
    icon::ItemIcon,
    ids,
};

use super::{Access, CheckReport, GrantLevel, Lang, TableGrant};

/// What the workspace lists for each app; no source.
#[derive(Clone, Debug, Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppSummary {
    pub id: String,
    /// None for the workspace's Home app.
    pub project_id: Option<String>,
    pub name: String,
    pub description: String,
    pub current_version: i32,
    pub order: f64,
    /// Shown next to the name; null shows the default app icon.
    #[sqlx(json(nullable))]
    pub icon: Option<ItemIcon>,
}

const SUMMARY_COLUMNS: &str = "id, project_id, name, description, current_version, \"order\", icon";

pub async fn summaries(pool: &PgPool) -> sqlx::Result<Vec<AppSummary>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SUMMARY_COLUMNS} FROM tabula.apps ORDER BY project_id, \"order\", id"
    )))
    .fetch_all(pool)
    .await
}

pub async fn load(conn: &mut PgConnection, id: &str) -> ApiResult<AppSummary> {
    fetch(conn, id, "").await
}

/// Locks the app's row until the transaction ends, so saves don't race.
pub async fn lock(conn: &mut PgConnection, id: &str) -> ApiResult<AppSummary> {
    fetch(conn, id, "FOR UPDATE").await
}

async fn fetch(conn: &mut PgConnection, id: &str, clause: &str) -> ApiResult<AppSummary> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SUMMARY_COLUMNS} FROM tabula.apps WHERE id = $1 {clause}"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::not_found("No such app"))
}

pub async fn set_icon(
    conn: impl PgExecutor<'_>,
    id: &str,
    icon: Option<&ItemIcon>,
) -> ApiResult<()> {
    sqlx::query("UPDATE tabula.apps SET icon = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(icon.map(sqlx::types::Json))
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn create(
    conn: &mut PgConnection,
    project_id: Option<&str>,
    name: &str,
    description: &str,
    created_by: &str,
) -> ApiResult<String> {
    let order: f64 = match project_id {
        Some(project_id) => {
            sqlx::query_scalar(
                "SELECT COALESCE(max(\"order\"), 0) + 1 FROM tabula.apps WHERE project_id = $1",
            )
            .bind(project_id)
            .fetch_one(&mut *conn)
            .await?
        }
        // There is one Home app, so its order is fixed.
        None => 1.0,
    };
    let id: sqlx::Result<String> = ids::fresh!("app", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.apps (id, project_id, name, description, current_version, \"order\", created_by)
             VALUES ($1, $2, $3, $4, 1, $5, $6) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(project_id)
        .bind(name)
        .bind(description)
        .bind(order)
        .bind(created_by)
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    });
    Ok(id.map_err(|err| {
        if is_unique_violation(&err, "apps_one_home") {
            ApiError::home_app_exists()
        } else {
            err.into()
        }
    })?)
}

pub async fn grants(conn: impl PgExecutor<'_>, app_id: &str) -> sqlx::Result<Access> {
    let rows: Vec<(String, String, Vec<String>)> =
        sqlx::query_as("SELECT table_id, level, fields FROM tabula.app_grants WHERE app_id = $1")
            .bind(app_id)
            .fetch_all(conn)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(table, level, fields)| {
            (
                table,
                TableGrant {
                    level: GrantLevel::from(level),
                    fields,
                },
            )
        })
        .collect())
}

pub async fn set_grants(
    conn: &mut PgConnection,
    app_id: &str,
    access: &Access,
) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM tabula.app_grants WHERE app_id = $1")
        .bind(app_id)
        .execute(&mut *conn)
        .await?;
    for (table, grant) in access {
        sqlx::query(
            "INSERT INTO tabula.app_grants (app_id, table_id, level, fields) VALUES ($1, $2, $3, $4)",
        )
        .bind(app_id)
        .bind(table)
        .bind(grant.level.as_str())
        .bind(&grant.fields)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub struct NewVersion<'a> {
    pub app_id: &'a str,
    pub version: i32,
    pub source: &'a str,
    pub lang: Lang,
    pub js: &'a str,
    pub report: &'a CheckReport,
    pub created_by: &'a str,
    pub restored_from: Option<i32>,
    /// The MCP token that saved it; None for the UI.
    pub token_name: Option<&'a str>,
}

/// Writes a version and makes it the app's current one.
pub async fn insert_version(conn: &mut PgConnection, v: &NewVersion<'_>) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO tabula.app_versions
           (app_id, version, source, lang, js, report, created_by, restored_from, via, token_name)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(v.app_id)
    .bind(v.version)
    .bind(v.source)
    .bind(v.lang.as_str())
    .bind(v.js)
    .bind(sqlx::types::Json(v.report))
    .bind(v.created_by)
    .bind(v.restored_from)
    .bind(if v.token_name.is_some() { "mcp" } else { "ui" })
    .bind(v.token_name)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE tabula.apps SET current_version = $2, updated_at = now() WHERE id = $1")
        .bind(v.app_id)
        .bind(v.version)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// One version's source, language and stored report.
pub async fn source(
    conn: impl PgExecutor<'_>,
    app_id: &str,
    version: i32,
) -> ApiResult<(String, Lang, CheckReport)> {
    let row: Option<(String, String, sqlx::types::Json<CheckReport>)> = sqlx::query_as(
        "SELECT source, lang, report FROM tabula.app_versions WHERE app_id = $1 AND version = $2",
    )
    .bind(app_id)
    .bind(version)
    .fetch_optional(conn)
    .await?;
    let (source, lang, report) = row.ok_or_else(|| ApiError::not_found("No such version"))?;
    Ok((source, Lang::from(lang), report.0))
}

/// One version's compiled module, as the frame runs it.
pub async fn js(conn: impl PgExecutor<'_>, app_id: &str, version: i32) -> ApiResult<String> {
    sqlx::query_scalar("SELECT js FROM tabula.app_versions WHERE app_id = $1 AND version = $2")
        .bind(app_id)
        .bind(version)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| ApiError::not_found("No such version"))
}

/// Saves checked, compiled code for Preview, and deletes drafts over a day old.
pub async fn create_draft(
    conn: &mut PgConnection,
    project_id: Option<&str>,
    access: &Access,
    source: &str,
    lang: Lang,
    js: &str,
    created_by: &str,
) -> ApiResult<String> {
    sqlx::query("DELETE FROM tabula.app_drafts WHERE created_at < now() - interval '1 day'")
        .execute(&mut *conn)
        .await?;
    let id: sqlx::Result<String> = ids::fresh!("drf", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.app_drafts (id, project_id, access, source, lang, js, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(project_id)
        .bind(sqlx::types::Json(access))
        .bind(source)
        .bind(lang.as_str())
        .bind(js)
        .bind(created_by)
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    });
    Ok(id?)
}

/// A draft's grants, each made read-only: Preview never writes.
pub async fn draft_grants(conn: impl PgExecutor<'_>, draft_id: &str) -> ApiResult<Access> {
    let access: sqlx::types::Json<Access> =
        sqlx::query_scalar("SELECT access FROM tabula.app_drafts WHERE id = $1")
            .bind(draft_id)
            .fetch_optional(conn)
            .await?
            .ok_or_else(|| ApiError::not_found("No such draft"))?;
    Ok(access
        .0
        .into_iter()
        .map(|(table, grant)| {
            (
                table,
                TableGrant {
                    level: GrantLevel::Read,
                    fields: grant.fields,
                },
            )
        })
        .collect())
}

/// A draft's compiled module, for its creator only.
pub async fn draft_js(
    conn: impl PgExecutor<'_>,
    draft_id: &str,
    user_id: &str,
) -> ApiResult<String> {
    sqlx::query_scalar("SELECT js FROM tabula.app_drafts WHERE id = $1 AND created_by = $2")
        .bind(draft_id)
        .bind(user_id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| ApiError::not_found("No such draft"))
}
