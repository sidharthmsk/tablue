//! Creates the built-in Paperless-style library from ordinary Tablue tables,
//! fields, and views. Repeated calls repair missing pieces without replacing
//! anything the user has edited.

use axum::{Json, extract::State};
use serde::Serialize;
use sqlx::PgConnection;
use ts_rs::TS;

use crate::{
    api::fields::{CreateFieldRequest, add_fields},
    auth::{schema_access::Actor, session::CurrentUser},
    color::TagColor,
    ddl,
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    ids,
    meta::{Choice, Field, FieldOptions, FieldType, SortDir, SortItem, ViewConfig, ViewType},
    state::AppState,
};

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DocumentLibrary {
    pub project_id: String,
    pub table_id: String,
    pub view_ids: Vec<String>,
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<DocumentLibrary>> {
    let mut tx = ddl::begin(&state.pool).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('tabula.document_library'))")
        .execute(&mut *tx)
        .await?;
    let actor = Actor::Session(&user);
    let mut changed = false;

    let project_id = match sqlx::query_scalar::<_, String>(
        "SELECT id FROM tabula.projects WHERE lower(name) = lower('Documents')
         ORDER BY created_at, id LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await?
    {
        Some(id) => id,
        None => {
            let project = ddl::project::create(&mut tx, "Documents", TagColor::Blue).await?;
            changed = true;
            project.id
        }
    };

    let (documents, created) = ensure_table(&mut tx, &project_id, "Documents", &user.id).await?;
    changed |= created;
    let (correspondents, created) =
        ensure_table(&mut tx, &project_id, "Correspondents", &user.id).await?;
    changed |= created;
    let (tags, created) = ensure_table(&mut tx, &project_id, "Tags", &user.id).await?;
    changed |= created;

    let renamed = sqlx::query(
        "UPDATE tabula.fields SET name = 'Title'
         WHERE table_id = $1 AND is_primary AND name = 'Name'",
    )
    .bind(&documents)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    changed |= renamed > 0;

    let existing = crate::meta::fields_of(&mut *tx, &documents).await?;
    let has = |name: &str| existing.iter().any(|f| f.name == name);
    let mut additions = Vec::new();
    if !has("File") {
        additions.push(field(
            "File",
            FieldType::Attachment,
            FieldOptions::default(),
        ));
    }
    if !has("Status") {
        additions.push(field(
            "Status",
            FieldType::SingleSelect,
            choices(&[
                ("New", TagColor::Blue),
                ("Needs review", TagColor::Orange),
                ("Filed", TagColor::Green),
            ]),
        ));
    }
    if !has("Document type") {
        additions.push(field(
            "Document type",
            FieldType::SingleSelect,
            choices(&[
                ("Invoice", TagColor::Blue),
                ("Receipt", TagColor::Green),
                ("Contract", TagColor::Purple),
                ("Letter", TagColor::Orange),
                ("Statement", TagColor::Yellow),
                ("Other", TagColor::Gray),
            ]),
        ));
    }
    if !has("Correspondent") {
        additions.push(field(
            "Correspondent",
            FieldType::Link,
            FieldOptions {
                link_table_id: Some(correspondents.clone()),
                single: Some(true),
                ..Default::default()
            },
        ));
    }
    if !has("Document date") {
        additions.push(field(
            "Document date",
            FieldType::Date,
            FieldOptions::default(),
        ));
    }
    if !has("Tags") {
        additions.push(field(
            "Tags",
            FieldType::Link,
            FieldOptions {
                link_table_id: Some(tags.clone()),
                single: Some(false),
                ..Default::default()
            },
        ));
    }
    if !has("Notes") {
        additions.push(field("Notes", FieldType::LongText, FieldOptions::default()));
    }
    if !additions.is_empty() {
        add_fields(&mut tx, actor, &documents, additions, false).await?;
        changed = true;
    }

    let fields = crate::meta::fields_of(&mut *tx, &documents).await?;
    let by_name = |name: &str| fields.iter().find(|f| f.name == name);
    let mut view_ids = Vec::new();
    for (name, view_type, config) in [
        (
            "Inbox",
            ViewType::Grid,
            ViewConfig {
                filter: by_name("Status").map(|status| {
                    serde_json::json!({
                        status.id.clone(): "New"
                    })
                }),
                hidden: by_name("Tags")
                    .into_iter()
                    .chain(by_name("Notes"))
                    .map(|field| field.id.clone())
                    .collect(),
                ..Default::default()
            },
        ),
        ("All documents", ViewType::Grid, ViewConfig::default()),
        (
            "Recent",
            ViewType::Grid,
            ViewConfig {
                sort: by_name("Document date")
                    .map(|f| SortItem {
                        field: f.id.clone(),
                        dir: SortDir::Desc,
                    })
                    .into_iter()
                    .collect(),
                ..Default::default()
            },
        ),
        (
            "By type",
            ViewType::Kanban,
            ViewConfig {
                stack: by_name("Document type").map(|f| f.id.clone()),
                card_fields: card_fields(
                    &fields,
                    &["File", "Correspondent", "Document date", "Status"],
                ),
                unassigned: true,
                ..Default::default()
            },
        ),
        (
            "Gallery",
            ViewType::Gallery,
            ViewConfig {
                cover: by_name("File").map(|f| f.id.clone()),
                card_fields: card_fields(
                    &fields,
                    &["Document type", "Correspondent", "Document date"],
                ),
                sort: by_name("Document date")
                    .map(|f| SortItem {
                        field: f.id.clone(),
                        dir: SortDir::Desc,
                    })
                    .into_iter()
                    .collect(),
                ..Default::default()
            },
        ),
        (
            "Needs review",
            ViewType::List,
            ViewConfig {
                filter: by_name("Status").map(|status| {
                    serde_json::json!({
                        "or": [
                            { status.id.clone(): "New" },
                            { status.id.clone(): "Needs review" },
                        ]
                    })
                }),
                stack: by_name("Status").map(|f| f.id.clone()),
                card_fields: card_fields(&fields, &["File", "Correspondent", "Document date"]),
                unassigned: true,
                ..Default::default()
            },
        ),
    ] {
        let (id, created) =
            ensure_view(&mut tx, &documents, name, view_type, config, &fields).await?;
        changed |= created;
        view_ids.push(id);
    }

    for (order, name) in [
        "Inbox",
        "All documents",
        "Recent",
        "By type",
        "Gallery",
        "Needs review",
    ]
    .into_iter()
    .enumerate()
    {
        let moved = sqlx::query(
            "UPDATE tabula.views SET \"order\" = $3
             WHERE table_id = $1 AND lower(name) = lower($2)",
        )
        .bind(&documents)
        .bind(name)
        .bind(order as f64 + 1.0)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        changed |= moved > 0;
    }

    if changed {
        for table in [&documents, &correspondents, &tags] {
            events::notify(
                &mut *tx,
                &ChangeEvent::Schema {
                    table: table.clone(),
                },
            )
            .await?;
        }
        events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    }
    tx.commit().await?;
    Ok(Json(DocumentLibrary {
        project_id,
        table_id: documents,
        view_ids,
    }))
}

async fn ensure_table(
    conn: &mut PgConnection,
    project_id: &str,
    name: &str,
    user_id: &str,
) -> ApiResult<(String, bool)> {
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT id FROM tabula.tables WHERE project_id = $1 AND lower(name) = lower($2)
         ORDER BY created_at, id LIMIT 1",
    )
    .bind(project_id)
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = existing {
        return Ok((id, false));
    }
    let id = ddl::table::create(conn, project_id, name, user_id, false).await?;
    Ok((id, true))
}

fn field(name: &str, field_type: FieldType, options: FieldOptions) -> CreateFieldRequest {
    CreateFieldRequest {
        name: name.to_owned(),
        field_type,
        options: Some(options),
    }
}

fn choices(items: &[(&str, TagColor)]) -> FieldOptions {
    FieldOptions {
        choices: Some(
            items
                .iter()
                .map(|(name, color)| Choice {
                    id: Some(ids::new_id("cho", 6)),
                    name: (*name).to_owned(),
                    color: *color,
                })
                .collect(),
        ),
        ..Default::default()
    }
}

fn card_fields(fields: &[Field], names: &[&str]) -> Vec<String> {
    names
        .iter()
        .filter_map(|name| {
            fields
                .iter()
                .find(|f| f.name == *name)
                .map(|f| f.id.clone())
        })
        .collect()
}

async fn ensure_view(
    conn: &mut PgConnection,
    table_id: &str,
    name: &str,
    view_type: ViewType,
    config: ViewConfig,
    fields: &[Field],
) -> ApiResult<(String, bool)> {
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT id FROM tabula.views WHERE table_id = $1 AND lower(name) = lower($2)
         ORDER BY \"order\", id LIMIT 1",
    )
    .bind(table_id)
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = existing {
        return Ok((id, false));
    }
    if name == "All documents" {
        let grid: Option<String> = sqlx::query_scalar(
            "SELECT id FROM tabula.views WHERE table_id = $1 AND type = 'grid'
             ORDER BY \"order\", id LIMIT 1",
        )
        .bind(table_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(id) = grid {
            sqlx::query("UPDATE tabula.views SET name = $2 WHERE id = $1")
                .bind(&id)
                .bind(name)
                .execute(&mut *conn)
                .await?;
            return Ok((id, true));
        }
    }
    config.validate(fields)?;
    let order: f64 = sqlx::query_scalar(
        "SELECT coalesce(max(\"order\"), 0) + 1 FROM tabula.views WHERE table_id = $1",
    )
    .bind(table_id)
    .fetch_one(&mut *conn)
    .await?;
    let id: sqlx::Result<String> = ids::fresh!("viw", |id| {
        let result = sqlx::query(
            "INSERT INTO tabula.views (id, table_id, name, type, \"order\", config)
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(table_id)
        .bind(name)
        .bind(view_type.as_str())
        .bind(order)
        .bind(sqlx::types::Json(&config))
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(result.rows_affected() == 1)
    });
    let id = id.map_err(|_| ApiError::invalid_request("A view with that name already exists"))?;
    Ok((id, true))
}
