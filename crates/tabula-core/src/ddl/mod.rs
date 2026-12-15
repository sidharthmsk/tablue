//! Schema changes. Each one runs its DDL and metadata writes in one
//! transaction from [`begin`], where a lock wait over 3 s fails with `table_busy`.

pub mod convert;
pub mod field;
pub mod project;
pub mod table;

use std::collections::HashSet;

use sqlx::{AssertSqlSafe, PgConnection, PgPool, Postgres, Transaction};

use crate::error::{ApiError, ApiResult};

pub async fn begin(pool: &PgPool) -> sqlx::Result<Transaction<'static, Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// A quoted identifier.
pub fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Runs one statement assembled from metadata names. Values never go in here.
pub async fn exec(conn: &mut PgConnection, sql: String) -> sqlx::Result<()> {
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(conn).await?;
    Ok(())
}

/// Where a table lives in Postgres.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct TableMeta {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub db_name: String,
    pub schema: String,
}

impl TableMeta {
    /// `"schema"."table"`
    pub fn qualified(&self) -> String {
        self.relation(&self.db_name)
    }

    /// Another relation in the same schema, such as a junction table.
    pub fn relation(&self, name: &str) -> String {
        format!("{}.{}", ident(&self.schema), ident(name))
    }
}

pub enum Lock {
    /// For changes to the table itself.
    Update,
    /// Keeps the table from being deleted until the transaction ends.
    Share,
}

/// Loads a table's metadata and locks its row.
pub async fn lock_table(conn: &mut PgConnection, id: &str, lock: Lock) -> ApiResult<TableMeta> {
    let clause = match lock {
        Lock::Update => "FOR UPDATE OF t",
        Lock::Share => "FOR SHARE OF t",
    };
    load_table(conn, id, clause).await
}

/// Loads a table's metadata without locking it, for reads.
pub async fn table_meta(conn: &mut PgConnection, id: &str) -> ApiResult<TableMeta> {
    load_table(conn, id, "").await
}

async fn load_table(conn: &mut PgConnection, id: &str, clause: &str) -> ApiResult<TableMeta> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT t.id, t.project_id, t.name, t.db_name, p.db_schema AS schema
         FROM tabula.tables t JOIN tabula.projects p ON p.id = t.project_id
         WHERE t.id = $1 {clause}"
    )))
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| ApiError::not_found("No such table"))
}

#[derive(sqlx::FromRow)]
pub struct ProjectMeta {
    pub id: String,
    pub db_schema: String,
}

pub async fn lock_project(conn: &mut PgConnection, id: &str) -> ApiResult<ProjectMeta> {
    sqlx::query_as("SELECT id, db_schema FROM tabula.projects WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| ApiError::not_found("No such project"))
}

/// Every schema in the database, so a project never takes one psql made.
pub async fn schema_names(conn: &mut PgConnection) -> sqlx::Result<HashSet<String>> {
    let names: Vec<String> = sqlx::query_scalar("SELECT nspname::text FROM pg_namespace")
        .fetch_all(conn)
        .await?;
    Ok(names.into_iter().collect())
}

/// Tables, indexes and everything else named in `schema`.
pub async fn relation_names(
    conn: &mut PgConnection,
    schema: &str,
) -> sqlx::Result<HashSet<String>> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = $1",
    )
    .bind(schema)
    .fetch_all(conn)
    .await?;
    Ok(names.into_iter().collect())
}

/// Columns in the table (including ones psql added) plus every field's db_name.
pub async fn column_names(
    conn: &mut PgConnection,
    table: &TableMeta,
) -> sqlx::Result<HashSet<String>> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT a.attname::text FROM pg_attribute a
         JOIN pg_class c ON c.oid = a.attrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = $1 AND c.relname = $2 AND a.attnum > 0 AND NOT a.attisdropped
         UNION SELECT db_name FROM tabula.fields WHERE table_id = $3",
    )
    .bind(&table.schema)
    .bind(&table.db_name)
    .bind(&table.id)
    .fetch_all(conn)
    .await?;
    Ok(names.into_iter().collect())
}
