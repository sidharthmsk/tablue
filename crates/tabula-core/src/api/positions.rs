//! Drag to reorder projects, tables and apps within their project, and
//! fields and views within their table.

use axum::{
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use sqlx::PgConnection;
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::session::CurrentUser,
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    records::order::{Anchor, spread},
    state::AppState,
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveRequest {
    /// At most one of `before` and `after`: the sibling to move next to. With neither, it goes to the end.
    #[serde(default)]
    #[ts(optional)]
    pub before: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub after: Option<String>,
}

pub async fn move_project(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<MoveRequest>,
) -> ApiResult<StatusCode> {
    let anchor = Anchor::parse(req.before.as_deref(), req.after.as_deref())?;
    let mut tx = state.pool.begin().await?;
    let siblings: Vec<(String, f64)> = sqlx::query_as(
        "SELECT id, \"order\" FROM tabula.projects ORDER BY \"order\", id FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;
    place(
        &mut tx,
        "tabula.projects",
        siblings,
        &id,
        &anchor,
        "No such project",
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn move_table(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<MoveRequest>,
) -> ApiResult<StatusCode> {
    let anchor = Anchor::parse(req.before.as_deref(), req.after.as_deref())?;
    let mut tx = state.pool.begin().await?;
    let siblings: Vec<(String, f64)> = sqlx::query_as(
        "SELECT id, \"order\" FROM tabula.tables
         WHERE project_id = (SELECT project_id FROM tabula.tables WHERE id = $1)
         ORDER BY \"order\", id FOR UPDATE",
    )
    .bind(&id)
    .fetch_all(&mut *tx)
    .await?;
    place(
        &mut tx,
        "tabula.tables",
        siblings,
        &id,
        &anchor,
        "No such table",
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn move_app(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<MoveRequest>,
) -> ApiResult<StatusCode> {
    let anchor = Anchor::parse(req.before.as_deref(), req.after.as_deref())?;
    let mut tx = state.pool.begin().await?;
    // The Home app has no project to order it within.
    let project: Option<Option<String>> =
        sqlx::query_scalar("SELECT project_id FROM tabula.apps WHERE id = $1")
            .bind(&id)
            .fetch_optional(&mut *tx)
            .await?;
    if project == Some(None) {
        return Err(ApiError::invalid_request("The Home app can't be moved."));
    }
    let siblings: Vec<(String, f64)> = sqlx::query_as(
        "SELECT id, \"order\" FROM tabula.apps
         WHERE project_id = (SELECT project_id FROM tabula.apps WHERE id = $1)
         ORDER BY \"order\", id FOR UPDATE",
    )
    .bind(&id)
    .fetch_all(&mut *tx)
    .await?;
    place(
        &mut tx,
        "tabula.apps",
        siblings,
        &id,
        &anchor,
        "No such app",
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn move_field(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<MoveRequest>,
) -> ApiResult<StatusCode> {
    move_in_table(&state, "tabula.fields", &id, &req, "No such field").await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn move_view(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<MoveRequest>,
) -> ApiResult<StatusCode> {
    move_in_table(&state, "tabula.views", &id, &req, "No such view").await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Moves a field or view among the others of its table, and returns the table's ID.
async fn move_in_table(
    state: &AppState,
    relation: &'static str,
    id: &str,
    req: &MoveRequest,
    missing: &str,
) -> ApiResult<String> {
    let anchor = Anchor::parse(req.before.as_deref(), req.after.as_deref())?;
    let mut tx = state.pool.begin().await?;
    let table: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT table_id FROM {relation} WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found(missing))?;
    let siblings: Vec<(String, f64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, \"order\" FROM {relation} WHERE table_id = $1 ORDER BY \"order\", id FOR UPDATE"
    )))
    .bind(&table)
    .fetch_all(&mut *tx)
    .await?;
    place(&mut tx, relation, siblings, id, &anchor, missing).await?;
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: table.clone(),
        },
    )
    .await?;
    if relation == "tabula.views" {
        // Home and the sidebar list views too.
        events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    }
    tx.commit().await?;
    Ok(table)
}

/// Gives `id` an order between its new neighbors among `siblings` (in
/// order), renumbering them all 1..n when the gap is too small.
async fn place(
    conn: &mut PgConnection,
    relation: &'static str,
    siblings: Vec<(String, f64)>,
    id: &str,
    anchor: &Anchor,
    missing: &str,
) -> ApiResult<()> {
    if !siblings.iter().any(|(s, _)| s == id) {
        return Err(ApiError::not_found(missing));
    }
    let mut rest: Vec<(String, f64)> = siblings.into_iter().filter(|(s, _)| s != id).collect();
    let at = match anchor {
        Anchor::End => rest.len(),
        Anchor::Before(a) | Anchor::After(a) => {
            let i = rest.iter().position(|(s, _)| s == a).ok_or_else(|| {
                ApiError::invalid_value(anchor.path(), "Move next to an item in the same list")
            })?;
            if matches!(anchor, Anchor::After(_)) {
                i + 1
            } else {
                i
            }
        }
    };
    let lo = at.checked_sub(1).map(|i| rest[i].1);
    let hi = rest.get(at).map(|r| r.1);
    let update = format!("UPDATE {relation} SET \"order\" = $2 WHERE id = $1");
    if let Some(order) = spread(lo, hi, 1) {
        sqlx::query(sqlx::AssertSqlSafe(update))
            .bind(id)
            .bind(order[0])
            .execute(&mut *conn)
            .await?;
        return Ok(());
    }
    rest.insert(at, (id.to_owned(), 0.0));
    for (i, (s, _)) in rest.iter().enumerate() {
        sqlx::query(sqlx::AssertSqlSafe(update.clone()))
            .bind(s)
            .bind(i as f64 + 1.0)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}
