use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use sqlx::AssertSqlSafe;
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::{
        schema_access::{Actor, SchemaCaller},
        session::CurrentUser,
    },
    color::TagColor,
    ddl,
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    icon::{IconPatch, ItemIcon},
    meta::{PROJECT_COLUMNS, Project},
    naming,
    state::AppState,
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateProjectRequest {
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub color: Option<TagColor>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateProjectRequest {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub color: Option<TagColor>,
    /// A glyph; `null` removes it, and leaving it out keeps it.
    #[serde(default)]
    #[ts(as = "Option<ItemIcon>", optional = nullable)]
    pub icon: IconPatch,
}

/// Takes a session or a write access token; see `auth::schema_access`.
pub async fn create(
    State(state): State<AppState>,
    caller: SchemaCaller,
    ApiJson(req): ApiJson<CreateProjectRequest>,
) -> ApiResult<Json<Project>> {
    Ok(Json(create_as(&state, caller.actor(), req).await?))
}

/// Creates a project. A restricted token that creates one gets write on it.
pub async fn create_as(
    state: &AppState,
    actor: Actor<'_>,
    req: CreateProjectRequest,
) -> ApiResult<Project> {
    actor.may_create_project()?;
    let name = naming::display_name(&req.name)?;
    let color = req.color.unwrap_or_else(TagColor::random_for_avatar);
    let mut tx = ddl::begin(&state.pool).await?;
    let project = ddl::project::create(&mut tx, &name, color).await?;
    actor.grant_new_project(&mut tx, &project.id).await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(project)
}

pub async fn update(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<UpdateProjectRequest>,
) -> ApiResult<Json<Project>> {
    let icon = req.icon.validated_glyph()?;
    let mut tx = ddl::begin(&state.pool).await?;
    if let Some(name) = &req.name {
        ddl::project::rename(&mut tx, &id, &naming::display_name(name)?).await?;
    }
    if let Some(color) = req.color {
        sqlx::query("UPDATE tabula.projects SET color = $2 WHERE id = $1")
            .bind(&id)
            .bind(color.as_str())
            .execute(&mut *tx)
            .await?;
    }
    if let Some(icon) = &icon {
        sqlx::query("UPDATE tabula.projects SET icon = $2 WHERE id = $1")
            .bind(&id)
            .bind(icon.as_ref().map(sqlx::types::Json))
            .execute(&mut *tx)
            .await?;
    }
    let project: Project = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {PROJECT_COLUMNS} FROM tabula.projects WHERE id = $1"
    )))
    .bind(&id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("No such project"))?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(Json(project))
}

pub async fn delete(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut tx = ddl::begin(&state.pool).await?;
    ddl::project::delete(&mut tx, &id).await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
