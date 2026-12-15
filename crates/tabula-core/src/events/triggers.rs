//! The statement triggers that report record changes (migration 0004).

use sqlx::{PgConnection, PgPool};

use crate::ddl::exec;

/// The four triggers for `relation` (a quoted `schema.table`). Junction
/// tables report changes as updates to the owning table `table_id`.
pub fn sql(relation: &str, table_id: &str, junction: bool) -> String {
    let (function, update_rows) = if junction {
        (
            "tabula.notify_links",
            "OLD TABLE AS old_rows NEW TABLE AS new_rows",
        )
    } else {
        ("tabula.notify_records", "NEW TABLE AS new_rows")
    };
    let arg = format!("'{}'", table_id.replace('\'', "''"));
    format!(
        "CREATE OR REPLACE TRIGGER tabula_notify_insert AFTER INSERT ON {relation}
           REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION {function}({arg});
         CREATE OR REPLACE TRIGGER tabula_notify_update AFTER UPDATE ON {relation}
           REFERENCING {update_rows} FOR EACH STATEMENT EXECUTE FUNCTION {function}({arg});
         CREATE OR REPLACE TRIGGER tabula_notify_delete AFTER DELETE ON {relation}
           REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT EXECUTE FUNCTION {function}({arg});
         CREATE OR REPLACE TRIGGER tabula_notify_truncate AFTER TRUNCATE ON {relation}
           FOR EACH STATEMENT EXECUTE FUNCTION {function}({arg});"
    )
}

pub async fn install(
    conn: &mut PgConnection,
    relation: &str,
    table_id: &str,
    junction: bool,
) -> sqlx::Result<()> {
    exec(conn, sql(relation, table_id, junction)).await
}

/// Installs the triggers on every table and junction table that doesn't
/// have them yet (ones created before migration 0004). Relations that
/// already have `tabula_notify_insert` are skipped, so a restart doesn't
/// lock every table; DDL installs them on new ones. Relations psql dropped
/// are skipped too; the consistency check marks their fields broken.
pub async fn install_all(pool: &PgPool) -> sqlx::Result<()> {
    let targets: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT id, relation, junction FROM (
           SELECT t.id, format('%I.%I', p.db_schema, t.db_name) AS relation, false AS junction
           FROM tabula.tables t JOIN tabula.projects p ON p.id = t.project_id
           UNION ALL
           SELECT t.id, format('%I.%I', p.db_schema, f.db_name), true
           FROM tabula.fields f
           JOIN tabula.tables t ON t.id = f.table_id
           JOIN tabula.projects p ON p.id = t.project_id
           WHERE f.type = 'link' AND f.options->>'single' IS DISTINCT FROM 'true'
         ) r
         WHERE to_regclass(relation) IS NOT NULL
           AND NOT EXISTS (
             SELECT 1 FROM pg_trigger
             WHERE tgrelid = to_regclass(relation) AND tgname = 'tabula_notify_insert'
           )",
    )
    .fetch_all(pool)
    .await?;
    let mut conn = pool.acquire().await?;
    for (table_id, relation, junction) in targets {
        install(&mut conn, &relation, &table_id, junction).await?;
    }
    Ok(())
}
