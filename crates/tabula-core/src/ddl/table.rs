use axum::http::StatusCode;
use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    ddl::{Lock, TableMeta, exec, field, ident, lock_project, lock_table, relation_names},
    error::{ApiError, ApiResult, name_taken_on},
    ids,
    meta::{self, FIELD_COLUMNS, Field, FieldType},
    naming,
};

const NAME_TAKEN: &str = "A table with that name already exists in this project";

/// Creates the Postgres table, its primary "Name" field, a "Grid" view and,
/// with `starter_rows`, three empty records. Returns the new table's ID.
pub async fn create(
    conn: &mut PgConnection,
    project_id: &str,
    name: &str,
    created_by: &str,
    starter_rows: bool,
) -> ApiResult<String> {
    let project = lock_project(conn, project_id).await?;
    let db_name = naming::unique(
        &naming::slug(name, "table"),
        &relation_names(conn, &project.db_schema).await?,
    );
    let q = format!("{}.{}", ident(&project.db_schema), ident(&db_name));
    exec(
        conn,
        format!(
            "CREATE TABLE {q} (
               _id         text PRIMARY KEY,
               _order      double precision NOT NULL,
               _created_at timestamptz NOT NULL DEFAULT now(),
               _created_by text REFERENCES tabula.users(id),
               _created_token text,
               _updated_at timestamptz NOT NULL DEFAULT now(),
               name        text
             )"
        ),
    )
    .await?;
    exec(conn, format!("CREATE INDEX ON {q} (_order)")).await?;
    exec(conn, format!("CREATE INDEX ON {q} (name)")).await?;
    exec(
        conn,
        format!(
            "CREATE TRIGGER set_updated_at BEFORE UPDATE ON {q}
             FOR EACH ROW EXECUTE FUNCTION tabula.set_updated_at()"
        ),
    )
    .await?;
    if starter_rows {
        for order in 1..=3 {
            sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO {q} (_id, _order, _created_by) VALUES ($1, $2, $3)"
            )))
            .bind(ids::new_id("rec", 12))
            .bind(f64::from(order))
            .bind(created_by)
            .execute(&mut *conn)
            .await?;
        }
    }

    let order: f64 = sqlx::query_scalar(
        "SELECT coalesce(max(\"order\"), 0) + 1 FROM tabula.tables WHERE project_id = $1",
    )
    .bind(project_id)
    .fetch_one(&mut *conn)
    .await?;
    let table_id = ids::fresh!("tbl", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.tables (id, project_id, name, db_name, \"order\")
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(project_id)
        .bind(name)
        .bind(&db_name)
        .bind(order)
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    })
    .map_err(name_taken_on("tables_name_key", NAME_TAKEN))?;
    let field_id: sqlx::Result<String> = ids::fresh!("fld", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.fields (id, table_id, name, db_name, type, is_primary, \"order\")
             VALUES ($1, $2, 'Name', 'name', $3, true, 1) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(&table_id)
        .bind(FieldType::Text.as_str())
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    });
    field_id?;
    let view_id: sqlx::Result<String> = ids::fresh!("viw", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.views (id, table_id, name, type, \"order\")
             VALUES ($1, $2, 'Grid', 'grid', 1) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(&table_id)
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    });
    view_id?;
    crate::events::triggers::install(conn, &q, &table_id, false).await?;
    Ok(table_id)
}

pub async fn rename(conn: &mut PgConnection, id: &str, name: &str) -> ApiResult<()> {
    let table = lock_table(conn, id, Lock::Update).await?;
    let mut taken = relation_names(conn, &table.schema).await?;
    taken.remove(&table.db_name);
    let db_name = naming::unique(&naming::slug(name, "table"), &taken);
    if db_name != table.db_name {
        exec(
            conn,
            format!(
                "ALTER TABLE {} RENAME TO {}",
                table.qualified(),
                ident(&db_name)
            ),
        )
        .await?;
    }
    sqlx::query("UPDATE tabula.tables SET name = $2, db_name = $3 WHERE id = $1")
        .bind(id)
        .bind(name)
        .bind(&db_name)
        .execute(&mut *conn)
        .await
        .map_err(name_taken_on("tables_name_key", NAME_TAKEN))?;
    Ok(())
}

/// Moves the table to the end of `project_id`'s tables, with its junction
/// tables, into that project's schema. A table linked to another table stays:
/// a link never crosses projects. So does a table an app of this project
/// reads: project apps grant tables of their own project. The workspace's
/// Home app sees every project, so its grants don't block a move.
pub async fn move_to_project(conn: &mut PgConnection, id: &str, project_id: &str) -> ApiResult<()> {
    // The project first, as creating a table does, so a project delete and a
    // move can't take each other's locks in reverse.
    let target = lock_project(conn, project_id).await?;
    let table = lock_table(conn, id, Lock::Update).await?;
    if table.project_id == project_id {
        return Ok(());
    }
    let linked = linked_tables(conn, &table).await?;
    if !linked.is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "table_linked",
            format!(
                "{} is linked to {}. Remove the {} before moving it.",
                table.name,
                join_names(&linked),
                if linked.len() == 1 { "link" } else { "links" },
            ),
        ));
    }
    let apps: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT a.name::text FROM tabula.app_grants g
         JOIN tabula.apps a ON a.id = g.app_id
         WHERE g.table_id = $1 AND a.project_id = $2
         ORDER BY 1",
    )
    .bind(id)
    .bind(&table.project_id)
    .fetch_all(&mut *conn)
    .await?;
    if !apps.is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "table_in_app",
            format!(
                "{} is used by the {} {}. Remove that access before moving it.",
                table.name,
                if apps.len() == 1 { "app" } else { "apps" },
                join_names(&apps),
            ),
        ));
    }
    let junctions: Vec<String> = meta::fields_of(&mut *conn, id)
        .await?
        .into_iter()
        .filter(field::is_junction)
        .map(|f| f.db_name)
        .collect();
    let relations: Vec<&str> = std::iter::once(table.db_name.as_str())
        .chain(junctions.iter().map(String::as_str))
        .collect();
    // The relations move under their names, so the target schema can't hold one of them.
    let taken = relation_names(conn, &target.db_schema).await?;
    if relations.iter().any(|name| taken.contains(*name)) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "name_taken",
            "That project already has a table with this name. Rename this one and try again.",
        ));
    }
    for name in relations {
        exec(
            conn,
            format!(
                "ALTER TABLE {}.{} SET SCHEMA {}",
                ident(&table.schema),
                ident(name),
                ident(&target.db_schema)
            ),
        )
        .await?;
    }
    let order: f64 = sqlx::query_scalar(
        "SELECT coalesce(max(\"order\"), 0) + 1 FROM tabula.tables WHERE project_id = $1",
    )
    .bind(project_id)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query("UPDATE tabula.tables SET project_id = $2, \"order\" = $3 WHERE id = $1")
        .bind(id)
        .bind(project_id)
        .bind(order)
        .execute(&mut *conn)
        .await
        .map_err(name_taken_on("tables_name_key", NAME_TAKEN))?;
    Ok(())
}

/// The names of the tables this one links to, or that link to it, itself aside.
async fn linked_tables(conn: &mut PgConnection, table: &TableMeta) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT DISTINCT o.name::text
         FROM tabula.fields f
         JOIN tabula.tables o
           ON o.id = CASE WHEN f.table_id = $1 THEN f.options->>'linkTableId' ELSE f.table_id END
         WHERE f.type = 'link' AND NOT f.broken
           AND (f.table_id = $1 OR f.options->>'linkTableId' = $1)
           AND o.id <> $1
         ORDER BY 1",
    )
    .bind(&table.id)
    .fetch_all(conn)
    .await
}

/// "Clients", "Clients and Invoices", "Clients, Invoices and Tasks".
fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Drops the table, link fields elsewhere that point at it, its own junction
/// tables, its metadata, and favorites of it and its views.
pub async fn delete(conn: &mut PgConnection, id: &str) -> ApiResult<()> {
    let table = lock_table(conn, id, Lock::Update).await?;
    let incoming: Vec<Field> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {FIELD_COLUMNS} FROM tabula.fields
         WHERE type = 'link' AND options->>'linkTableId' = $1 AND table_id <> $1"
    )))
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    for f in &incoming {
        let owner = lock_table(conn, &f.table_id, Lock::Update).await?;
        field::delete(conn, &owner, f).await?;
        crate::events::notify(
            &mut *conn,
            &crate::events::ChangeEvent::Schema {
                table: f.table_id.clone(),
            },
        )
        .await?;
    }
    for f in meta::fields_of(&mut *conn, id).await? {
        if field::is_junction(&f) {
            exec(
                conn,
                format!("DROP TABLE IF EXISTS {}", table.relation(&f.db_name)),
            )
            .await?;
        }
    }

    let mut targets: Vec<String> =
        sqlx::query_scalar("SELECT id FROM tabula.views WHERE table_id = $1")
            .bind(id)
            .fetch_all(&mut *conn)
            .await?;
    targets.push(id.to_owned());
    meta::forget_favorites(&mut *conn, &targets).await?;
    exec(
        conn,
        format!("DROP TABLE IF EXISTS {} CASCADE", table.qualified()),
    )
    .await?;
    sqlx::query("DELETE FROM tabula.tables WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}
