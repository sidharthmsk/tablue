use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use ts_rs::TS;

use crate::{
    api::fields::{self, CreateFieldRequest},
    api::json::ApiJson,
    auth::{
        schema_access::{Actor, SchemaCaller},
        session::CurrentUser,
    },
    ddl,
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    icon::{IconPatch, ItemIcon},
    meta::{self, Table, TableSchema},
    naming,
    state::AppState,
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateTableRequest {
    pub name: String,
    /// Start with three empty records, as the app does. True when omitted.
    #[serde(default)]
    #[ts(optional)]
    pub starter_rows: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub icon: Option<ItemIcon>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveTableRequest {
    pub project_id: String,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateTableRequest {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    /// `null` removes the icon; leave it out to keep it.
    #[serde(default)]
    #[ts(as = "Option<ItemIcon>", optional = nullable)]
    pub icon: IconPatch,
}

/// Takes a session or a write access token; see `auth::schema_access`.
pub async fn create(
    State(state): State<AppState>,
    caller: SchemaCaller,
    Path(project_id): Path<String>,
    ApiJson(req): ApiJson<CreateTableRequest>,
) -> ApiResult<Json<TableSchema>> {
    let starter_rows = req.starter_rows.unwrap_or(true);
    let icon = req
        .icon
        .map(|i| i.validated("icon")?.only_glyph("icon"))
        .transpose()?;
    let mut schema = create_as(
        &state,
        caller.actor(),
        &project_id,
        &req.name,
        starter_rows,
        Vec::new(),
    )
    .await?;
    // Set after the create, which MCP's create_table shares and doesn't take an icon.
    if let Some(icon) = icon {
        let mut tx = state.pool.begin().await?;
        set_icon(&mut *tx, &schema.table.id, Some(&icon)).await?;
        events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
        tx.commit().await?;
        schema.table.icon = Some(icon);
    }
    Ok(Json(schema))
}

/// Creates a table and then `fields` in it, all or nothing.
pub async fn create_as(
    state: &AppState,
    actor: Actor<'_>,
    project_id: &str,
    name: &str,
    starter_rows: bool,
    fields: Vec<CreateFieldRequest>,
) -> ApiResult<TableSchema> {
    actor.check_project(project_id)?;
    let name = naming::display_name(name)?;
    let mut tx = ddl::begin(&state.pool).await?;
    let id = ddl::table::create(&mut tx, project_id, &name, &actor.user().id, starter_rows).await?;
    if !fields.is_empty() {
        fields::add_fields(&mut tx, actor, &id, fields, true).await?;
    }
    let schema = meta::table_schema(&mut tx, &id).await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(schema)
}

pub async fn get(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<TableSchema>> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(meta::table_schema(&mut conn, &id).await?))
}

pub async fn update(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<UpdateTableRequest>,
) -> ApiResult<Json<Table>> {
    let icon = req.icon.validated_glyph()?;
    let mut tx = ddl::begin(&state.pool).await?;
    if let Some(name) = &req.name {
        ddl::table::rename(&mut tx, &id, &naming::display_name(name)?).await?;
    }
    if let Some(icon) = &icon {
        set_icon(&mut *tx, &id, icon.as_ref()).await?;
    }
    let table = meta::table(&mut *tx, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such table"))?;
    events::notify(&mut *tx, &ChangeEvent::Schema { table: id.clone() }).await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(Json(table))
}

/// Moves the table to another project, at the end of its tables. A table
/// linked to another table doesn't move: links never cross projects.
pub async fn move_to_project(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<MoveTableRequest>,
) -> ApiResult<Json<Table>> {
    let mut tx = ddl::begin(&state.pool).await?;
    ddl::table::move_to_project(&mut tx, &id, &req.project_id).await?;
    let table = meta::table(&mut *tx, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such table"))?;
    events::notify(&mut *tx, &ChangeEvent::Schema { table: id.clone() }).await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(Json(table))
}

pub(crate) async fn set_icon(
    conn: impl sqlx::PgExecutor<'_>,
    id: &str,
    icon: Option<&ItemIcon>,
) -> ApiResult<()> {
    let done = sqlx::query("UPDATE tabula.tables SET icon = $2 WHERE id = $1")
        .bind(id)
        .bind(icon.map(sqlx::types::Json))
        .execute(conn)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::not_found("No such table"));
    }
    Ok(())
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    delete_as(&state, Actor::Session(&user), &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes a table, with the link fields in other tables that point at it,
/// after checking the actor may change it.
pub async fn delete_as(state: &AppState, actor: Actor<'_>, id: &str) -> ApiResult<()> {
    let mut tx = ddl::begin(&state.pool).await?;
    actor.check_table(&mut tx, id).await?;
    ddl::table::delete(&mut tx, id).await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(())
}

/// Renames a table, after checking the actor may change it.
pub async fn rename_as(
    state: &AppState,
    actor: Actor<'_>,
    id: &str,
    name: &str,
) -> ApiResult<Table> {
    let name = naming::display_name(name)?;
    let mut tx = ddl::begin(&state.pool).await?;
    actor.check_table(&mut tx, id).await?;
    ddl::table::rename(&mut tx, id, &name).await?;
    let table = meta::table(&mut *tx, id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such table"))?;
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: id.to_owned(),
        },
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(table)
}
