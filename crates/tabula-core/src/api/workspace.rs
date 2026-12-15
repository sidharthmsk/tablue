use axum::{Json, extract::State};
use serde::Serialize;
use sqlx::AssertSqlSafe;
use ts_rs::TS;

use crate::{
    apps::store::{self as apps, AppSummary},
    auth::session::CurrentUser,
    error::ApiResult,
    icon::ItemIcon,
    meta::{PROJECT_COLUMNS, Project, Table, ViewType},
    search::settings::SearchBackend,
    state::AppState,
    users::{self, User},
};

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Workspace {
    pub projects: Vec<Project>,
    pub tables: Vec<Table>,
    pub views: Vec<ViewSummary>,
    pub apps: Vec<AppSummary>,
    pub users: Vec<User>,
    pub favorites: Vec<String>,
    /// Where record search runs; off searches table and view names only.
    pub search: SearchBackend,
}

/// A view's name, type and icon, so ⌘K can list every view without loading tables.
#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ViewSummary {
    pub id: String,
    pub table_id: String,
    pub name: String,
    #[sqlx(rename = "type")]
    #[sqlx(try_from = "String")]
    #[serde(rename = "type")]
    pub view_type: ViewType,
    /// A 3×3 glyph; null shows the view type's glyph.
    #[sqlx(json(nullable))]
    pub icon: Option<ItemIcon>,
}

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> ApiResult<Json<Workspace>> {
    let (projects, tables, views, apps, users, favorites) = tokio::try_join!(
        sqlx::query_as::<_, Project>(AssertSqlSafe(format!(
            "SELECT {PROJECT_COLUMNS} FROM tabula.projects ORDER BY \"order\", id"
        )))
        .fetch_all(&state.pool),
        sqlx::query_as::<_, Table>(
            "SELECT id, project_id, name, \"order\", icon FROM tabula.tables ORDER BY \"order\", id"
        )
        .fetch_all(&state.pool),
        sqlx::query_as::<_, ViewSummary>(
            "SELECT id, table_id, name, type, icon FROM tabula.views ORDER BY table_id, \"order\", id"
        )
        .fetch_all(&state.pool),
        apps::summaries(&state.pool),
        users::list(&state.pool),
        sqlx::query_scalar::<_, String>(
            "SELECT target_id FROM tabula.favorites WHERE user_id = $1 ORDER BY created_at, target_id"
        )
        .bind(&me.id)
        .fetch_all(&state.pool),
    )?;
    Ok(Json(Workspace {
        projects,
        tables,
        views,
        apps,
        users,
        favorites,
        search: state.search.backend(),
    }))
}
