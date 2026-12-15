//! Metadata against what's actually in Postgres. Schema changes must go
//! through Tabula, but psql can still drop a column; its field is then
//! marked broken, and the only thing left to do with it is delete it.

use sqlx::PgPool;

pub async fn check(pool: &PgPool) -> sqlx::Result<()> {
    let broken: Vec<(String, String)> = sqlx::query_as(
        "WITH checked AS (
           UPDATE tabula.fields f
           SET broken = NOT CASE
             WHEN f.type = 'link' AND f.options->>'single' IS DISTINCT FROM 'true' THEN EXISTS (
               SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
               WHERE n.nspname = p.db_schema AND c.relname = f.db_name AND c.relkind = 'r')
             ELSE EXISTS (
               SELECT 1 FROM pg_attribute a
               JOIN pg_class c ON c.oid = a.attrelid
               JOIN pg_namespace n ON n.oid = c.relnamespace
               WHERE n.nspname = p.db_schema AND c.relname = t.db_name AND a.attname = f.db_name
                 AND a.attnum > 0 AND NOT a.attisdropped)
           END
           FROM tabula.tables t JOIN tabula.projects p ON p.id = t.project_id
           WHERE t.id = f.table_id
           RETURNING f.id, f.table_id, f.broken)
         SELECT id, table_id FROM checked WHERE broken",
    )
    .fetch_all(pool)
    .await?;
    for (field, table) in broken {
        tracing::warn!(%field, %table, "field's column is missing from Postgres; it can only be deleted");
    }
    Ok(())
}
