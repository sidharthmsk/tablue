use sqlx::PgConnection;

use crate::{
    color::TagColor,
    ddl::{exec, ident, lock_project, schema_names},
    error::{ApiResult, name_taken_on},
    ids,
    meta::{self, Project},
    naming,
};

const NAME_TAKEN: &str = "A project with that name already exists";

/// Serialises schema creates, renames, and deletes with each other.
/// Conflicts with `ROW EXCLUSIVE` and with itself, not with `FOR UPDATE`.
async fn lock_schema_names(conn: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query("LOCK TABLE tabula.projects IN SHARE ROW EXCLUSIVE MODE")
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn create(conn: &mut PgConnection, name: &str, color: TagColor) -> ApiResult<Project> {
    lock_schema_names(conn).await?;
    let schema = naming::unique(&naming::schema_slug(name), &schema_names(conn).await?);
    exec(conn, format!("CREATE SCHEMA {}", ident(&schema))).await?;
    let order: f64 =
        sqlx::query_scalar("SELECT coalesce(max(\"order\"), 0) + 1 FROM tabula.projects")
            .fetch_one(&mut *conn)
            .await?;
    let id = ids::fresh!("prj", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.projects (id, name, db_schema, color, \"order\")
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(name)
        .bind(&schema)
        .bind(color.as_str())
        .bind(order)
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    })
    .map_err(name_taken_on("projects_name_key", NAME_TAKEN))?;
    Ok(Project {
        id,
        name: name.to_owned(),
        color,
        order,
        icon: None,
    })
}

/// Renames the project and its schema.
pub async fn rename(conn: &mut PgConnection, id: &str, name: &str) -> ApiResult<()> {
    lock_schema_names(conn).await?;
    let project = lock_project(conn, id).await?;
    let mut taken = schema_names(conn).await?;
    taken.remove(&project.db_schema);
    let schema = naming::unique(&naming::schema_slug(name), &taken);
    if schema != project.db_schema {
        exec(
            conn,
            format!(
                "ALTER SCHEMA {} RENAME TO {}",
                ident(&project.db_schema),
                ident(&schema)
            ),
        )
        .await?;
    }
    sqlx::query("UPDATE tabula.projects SET name = $2, db_schema = $3 WHERE id = $1")
        .bind(id)
        .bind(name)
        .bind(&schema)
        .execute(&mut *conn)
        .await
        .map_err(name_taken_on("projects_name_key", NAME_TAKEN))?;
    Ok(())
}

/// Drops the schema with everything in it, and the metadata and favorites that described it.
pub async fn delete(conn: &mut PgConnection, id: &str) -> ApiResult<()> {
    lock_schema_names(conn).await?;
    let project = lock_project(conn, id).await?;
    let targets: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM tabula.tables WHERE project_id = $1
         UNION ALL
         SELECT v.id FROM tabula.views v JOIN tabula.tables t ON t.id = v.table_id
         WHERE t.project_id = $1",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    meta::forget_favorites(&mut *conn, &targets).await?;
    exec(
        conn,
        format!(
            "DROP SCHEMA IF EXISTS {} CASCADE",
            ident(&project.db_schema)
        ),
    )
    .await?;
    sqlx::query("DELETE FROM tabula.projects WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}
