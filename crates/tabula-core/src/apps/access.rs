//! Checks an app's grants against its project, and normalizes them: field
//! IDs in the table's order, with the primary field always included.

use std::collections::BTreeSet;

use sqlx::PgConnection;

use crate::{
    error::{ApiError, ApiResult},
    meta,
};

use super::{Access, TableGrant};

pub struct Resolved {
    pub access: Access,
    /// The granted tables' primary fields, granted whether or not they were picked.
    pub primaries: BTreeSet<String>,
}

/// `Some(project)` limits grants to that project; `None` is the workspace's
/// Home app, which may use a table from any project.
pub async fn resolve(
    conn: &mut PgConnection,
    project_id: Option<&str>,
    access: Access,
) -> ApiResult<Resolved> {
    let mut out = Access::new();
    let mut primaries = BTreeSet::new();
    for (table_id, grant) in access {
        let path = format!("access.{table_id}");
        let exists: bool =
            match project_id {
                Some(project_id) => sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM tabula.tables WHERE id = $1 AND project_id = $2)",
                )
                .bind(&table_id)
                .bind(project_id)
                .fetch_one(&mut *conn)
                .await?,
                None => {
                    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tabula.tables WHERE id = $1)")
                        .bind(&table_id)
                        .fetch_one(&mut *conn)
                        .await?
                }
            };
        if !exists {
            return Err(ApiError::invalid_value(
                &path,
                if project_id.is_some() {
                    "That table isn't in this app's project"
                } else {
                    "No such table"
                },
            ));
        }
        let fields = meta::fields_of(&mut *conn, &table_id).await?;
        for (i, id) in grant.fields.iter().enumerate() {
            if !fields.iter().any(|f| &f.id == id && !f.broken) {
                return Err(ApiError::invalid_value(
                    &format!("{path}.fields[{i}]"),
                    format!("{id} isn't a field of that table"),
                ));
            }
        }
        let primary = fields.iter().find(|f| f.primary).map(|f| f.id.clone());
        if let Some(p) = &primary {
            primaries.insert(p.clone());
        }
        // Primary first, then the table's field order.
        let mut picked: Vec<&meta::Field> = fields
            .iter()
            .filter(|f| primary.as_ref() == Some(&f.id) || grant.fields.contains(&f.id))
            .collect();
        picked.sort_by_key(|f| !f.primary);
        out.insert(
            table_id,
            TableGrant {
                level: grant.level,
                fields: picked.into_iter().map(|f| f.id.clone()).collect(),
            },
        );
    }
    Ok(Resolved {
        access: out,
        primaries,
    })
}
