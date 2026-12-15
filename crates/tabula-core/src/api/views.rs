use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgConnection};
use ts_rs::TS;

use crate::{
    api::{form_links, json::ApiJson},
    auth::session::CurrentUser,
    ddl::{self, Lock},
    error::{ApiError, ApiResult, name_taken_on},
    events::{self, ChangeEvent},
    icon::{IconPatch, ItemIcon},
    ids,
    meta::{self, VIEW_COLUMNS, View, ViewConfig, ViewType},
    naming,
    state::AppState,
};

const NAME_TAKEN: &str = "A view with that name already exists";

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateViewRequest {
    pub name: String,
    #[serde(rename = "type")]
    pub view_type: ViewType,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateViewRequest {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    /// Replaces the whole config.
    #[serde(default)]
    #[ts(optional)]
    pub config: Option<ViewConfig>,
    /// A glyph; `null` removes it, and leaving it out keeps it.
    #[serde(default)]
    #[ts(as = "Option<ItemIcon>", optional = nullable)]
    pub icon: IconPatch,
}

pub async fn create(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(table_id): Path<String>,
    ApiJson(req): ApiJson<CreateViewRequest>,
) -> ApiResult<Json<View>> {
    let name = naming::display_name(&req.name)?;
    let mut tx = ddl::begin(&state.pool).await?;
    ddl::lock_table(&mut tx, &table_id, Lock::Update).await?;
    let order: f64 = sqlx::query_scalar(
        "SELECT coalesce(max(\"order\"), 0) + 1 FROM tabula.views WHERE table_id = $1",
    )
    .bind(&table_id)
    .fetch_one(&mut *tx)
    .await?;
    let config = ViewConfig::for_new(req.view_type, &meta::fields_of(&mut *tx, &table_id).await?);
    let conn: &mut PgConnection = &mut tx;
    let id = ids::fresh!("viw", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.views (id, table_id, name, type, \"order\", config)
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(&table_id)
        .bind(&name)
        .bind(req.view_type.as_str())
        .bind(order)
        .bind(sqlx::types::Json(&config))
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    })
    .map_err(name_taken_on("views_name_key", NAME_TAKEN))?;
    let view = meta::view(&mut *tx, &id).await?.expect("just inserted");
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: table_id.clone(),
        },
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(Json(view))
}

/// Locks the view's table, then reads the view under that lock.
pub(super) async fn lock_view(conn: &mut PgConnection, id: &str) -> ApiResult<View> {
    let table_id: String = sqlx::query_scalar("SELECT table_id FROM tabula.views WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::not_found("No such view"))?;
    ddl::lock_table(conn, &table_id, Lock::Update).await?;
    meta::view(&mut *conn, id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such view"))
}

pub async fn update(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<UpdateViewRequest>,
) -> ApiResult<Json<View>> {
    let icon_patch = req.icon.validated_glyph()?;
    let mut tx = ddl::begin(&state.pool).await?;
    let view = lock_view(&mut tx, &id).await?;
    let icon_changed = icon_patch.is_some();
    let icon = icon_patch.unwrap_or(view.icon);
    let name = match &req.name {
        Some(name) => naming::display_name(name)?,
        None => view.name,
    };
    let config = match req.config {
        Some(config) => {
            let fields = meta::fields_of(&mut *tx, &view.table_id).await?;
            config.validate(&fields)?;
            if let Some(f) = config
                .form
                .as_ref()
                .and_then(|form| form.private_field(&fields))
                && form_links::has_link(&mut *tx, &id).await?
            {
                return Err(ApiError::invalid_value(
                    "config.form.fields",
                    format!(
                        "{} can't be on a form with a public link. Turn the link off first.",
                        f.name
                    ),
                ));
            }
            config
        }
        None => view.config,
    };
    let view: View = sqlx::query_as(AssertSqlSafe(format!(
        "UPDATE tabula.views SET name = $2, config = $3, icon = $4 WHERE id = $1 RETURNING {VIEW_COLUMNS}"
    )))
    .bind(&id)
    .bind(&name)
    .bind(sqlx::types::Json(&config))
    .bind(icon.as_ref().map(sqlx::types::Json))
    .fetch_one(&mut *tx)
    .await
    .map_err(name_taken_on("views_name_key", NAME_TAKEN))?;
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: view.table_id.clone(),
        },
    )
    .await?;
    // The sidebar and ⌘K read view names and icons from the workspace.
    if req.name.is_some() || icon_changed {
        events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    }
    tx.commit().await?;
    Ok(Json(view))
}

pub async fn delete(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut tx = ddl::begin(&state.pool).await?;
    let view = lock_view(&mut tx, &id).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM tabula.views WHERE table_id = $1")
        .bind(&view.table_id)
        .fetch_one(&mut *tx)
        .await?;
    if count <= 1 {
        return Err(ApiError::invalid_request("A table needs at least one view"));
    }
    sqlx::query("DELETE FROM tabula.views WHERE id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    meta::forget_favorites(&mut *tx, std::slice::from_ref(&id)).await?;
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: view.table_id.clone(),
        },
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
