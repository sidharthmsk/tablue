use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::{
        schema_access::{Actor, SchemaCaller},
        session::CurrentUser,
    },
    ddl::{self, Lock, TableMeta, convert, field},
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    meta::{self, Field, FieldOptions, FieldType},
    naming,
    state::AppState,
};

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateFieldRequest {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: FieldType,
    #[serde(default)]
    #[ts(optional)]
    pub options: Option<FieldOptions>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateFieldRequest {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, rename = "type")]
    #[ts(optional)]
    pub field_type: Option<FieldType>,
    /// The full set of options for the field's (new) type.
    #[serde(default)]
    #[ts(optional)]
    pub options: Option<FieldOptions>,
    /// A single select's default belongs to this choice; it follows the
    /// choice's new name, and goes away with it. Left out, the default is
    /// taken as the name it was sent with.
    #[serde(default)]
    #[ts(optional)]
    pub default_choice_id: Option<String>,
    /// `true` makes this the primary field.
    #[serde(default)]
    #[ts(optional)]
    pub primary: Option<bool>,
}

/// Takes a session or a write access token; see `auth::schema_access`.
pub async fn create(
    State(state): State<AppState>,
    caller: SchemaCaller,
    Path(table_id): Path<String>,
    ApiJson(req): ApiJson<CreateFieldRequest>,
) -> ApiResult<Json<Field>> {
    let mut tx = ddl::begin(&state.pool).await?;
    let field = add_fields(&mut tx, caller.actor(), &table_id, vec![req], false)
        .await?
        .pop()
        .expect("one field in, one out");
    tx.commit().await?;
    state.events.totals.forget_table(&table_id);
    Ok(Json(field))
}

/// Adds fields to a table, in order, inside the caller's transaction, after
/// checking the actor may. With `indexed`, error paths start `fields[i].`
/// so a caller sending several can tell which one failed.
pub async fn add_fields(
    conn: &mut PgConnection,
    actor: Actor<'_>,
    table_id: &str,
    reqs: Vec<CreateFieldRequest>,
    indexed: bool,
) -> ApiResult<Vec<Field>> {
    actor.check_table(conn, table_id).await?;
    let at = |i: usize, err: ApiError| {
        if !indexed {
            return err;
        }
        let path = match &err.path {
            Some(p) => format!("fields[{i}].{p}"),
            None => format!("fields[{i}]"),
        };
        err.at(path)
    };
    let mut prepared = Vec::with_capacity(reqs.len());
    for (i, req) in reqs.into_iter().enumerate() {
        let name = naming::display_name(&req.name).map_err(|e| at(i, e))?;
        let options = field::normalize_options(req.field_type, req.options.unwrap_or_default())
            .map_err(|e| at(i, e))?;
        field::check_time_zone(conn, &options)
            .await
            .map_err(|e| at(i, e))?;
        if let Some(target) = &options.link_table_id {
            actor
                .check_link_target(conn, target)
                .await
                .map_err(|e| at(i, e))?;
        }
        prepared.push((name, req.field_type, options));
    }
    let table = ddl::lock_table(conn, table_id, Lock::Update).await?;
    let mut fields = Vec::with_capacity(prepared.len());
    for (i, (name, field_type, options)) in prepared.into_iter().enumerate() {
        fields.push(
            field::add(conn, &table, &name, field_type, options)
                .await
                .map_err(|e| at(i, e))?,
        );
    }
    events::notify(
        &mut *conn,
        &ChangeEvent::Schema {
            table: table.id.clone(),
        },
    )
    .await?;
    Ok(fields)
}

/// Renames a field and nothing else: what a REST access token may change.
pub async fn rename_as(
    state: &AppState,
    actor: Actor<'_>,
    id: &str,
    name: &str,
) -> ApiResult<Field> {
    let name = naming::display_name(name)?;
    let mut tx = ddl::begin(&state.pool).await?;
    check_field_table(&mut tx, actor, id).await?;
    let (table, mut f) = load(&mut tx, id).await?;
    if f.broken {
        return Err(ApiError::invalid_request(BROKEN));
    }
    field::rename(&mut tx, &table, &mut f, &name).await?;
    let field = meta::field(&mut *tx, id)
        .await?
        .ok_or_else(ApiError::field_not_found)?;
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: table.id.clone(),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(field)
}

const BROKEN: &str = "This field's column is missing from Postgres, so it can only be deleted";

/// Checks the actor may change the field's table. A field in a hidden table
/// is as missing as the table.
async fn check_field_table(conn: &mut PgConnection, actor: Actor<'_>, id: &str) -> ApiResult<()> {
    let table_id: String = sqlx::query_scalar("SELECT table_id FROM tabula.fields WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(ApiError::field_not_found)?;
    actor.check_table(conn, &table_id).await.map_err(|e| {
        if e.code == "not_found" {
            ApiError::field_not_found()
        } else {
            e
        }
    })
}

/// Locks the field's table, then reads the field under that lock.
async fn load(conn: &mut PgConnection, id: &str) -> ApiResult<(TableMeta, Field)> {
    let table_id: String = sqlx::query_scalar("SELECT table_id FROM tabula.fields WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(ApiError::field_not_found)?;
    let table = ddl::lock_table(conn, &table_id, Lock::Update).await?;
    let field = meta::field(&mut *conn, id)
        .await?
        .ok_or_else(ApiError::field_not_found)?;
    Ok((table, field))
}

#[derive(Deserialize)]
pub struct DryRun {
    #[serde(default, rename = "dryRun")]
    dry_run: Option<String>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FieldChangePreview {
    /// Non-empty values the change would leave empty.
    pub cleared: u32,
}

/// Renames, changes type or options, or makes the field primary. With
/// `?dryRun=1`, only reports how many values the change would clear.
///
/// A REST access token may only rename. MCP's update_field goes through
/// `update_as`, reporting what it cleared.
pub async fn update(
    State(state): State<AppState>,
    caller: SchemaCaller,
    Path(id): Path<String>,
    Query(query): Query<DryRun>,
    ApiJson(req): ApiJson<UpdateFieldRequest>,
) -> ApiResult<Response> {
    if let SchemaCaller::Token(_) = &caller {
        if req.field_type.is_some() || req.options.is_some() || req.primary.is_some() {
            return Err(ApiError::forbidden(
                "Access tokens can only rename fields. Change a field's type, options or primary field in Tablue.",
            ));
        }
        let Some(name) = &req.name else {
            return Err(ApiError::invalid_value("name", "Enter a name"));
        };
        let field = rename_as(&state, caller.actor(), &id, name).await?;
        return Ok(Json(field).into_response());
    }
    let dry_run = query.dry_run.as_deref() == Some("1");
    let change = update_as(&state, caller.actor(), &id, req, dry_run).await?;
    Ok(match change.field {
        Some(field) => Json(field).into_response(),
        None => Json(FieldChangePreview {
            cleared: change.cleared,
        })
        .into_response(),
    })
}

/// What a field update did, or with a dry run would do.
pub struct FieldChange {
    /// The field as saved; none for a dry run.
    pub field: Option<Field>,
    /// Non-empty values the change leaves empty: a deleted option's, or ones
    /// that don't convert to the new type.
    pub cleared: u32,
}

/// Renames, changes type or options, or makes the field primary, after
/// checking the actor may change the table. With `dry_run`, changes nothing.
pub async fn update_as(
    state: &AppState,
    actor: Actor<'_>,
    id: &str,
    req: UpdateFieldRequest,
    dry_run: bool,
) -> ApiResult<FieldChange> {
    let mut tx = ddl::begin(&state.pool).await?;
    check_field_table(&mut tx, actor, id).await?;
    let (table, mut f) = load(&mut tx, id).await?;
    if f.broken {
        return Err(ApiError::invalid_request(BROKEN));
    }
    let (from_type, was_single) = (f.field_type, f.options.is_single_link());
    let to = req.field_type.unwrap_or(f.field_type);
    let options = match req.options {
        Some(options) => field::normalize_options(
            to,
            field::follow_default(options, req.default_choice_id.as_deref()),
        )?,
        None if to == f.field_type => f.options.clone(),
        None => field::normalize_options(to, FieldOptions::default())?,
    };
    field::check_time_zone(&mut tx, &options).await?;
    convert::check(&f, to, &options)?;
    let cleared = convert::preview(&mut tx, &table, &f, to, &options).await?;
    if dry_run {
        return Ok(FieldChange {
            field: None,
            cleared,
        });
    }

    if let Some(name) = &req.name {
        field::rename(&mut tx, &table, &mut f, &naming::display_name(name)?).await?;
    }
    convert::apply(&mut tx, &table, &mut f, to, options).await?;
    match req.primary {
        Some(true) if !f.primary => field::set_primary(&mut tx, &table, &f).await?,
        Some(false) if f.primary => {
            return Err(ApiError::invalid_value(
                "primary",
                "Make another field primary instead",
            ));
        }
        _ => {}
    }
    let field = meta::field(&mut *tx, id)
        .await?
        .ok_or_else(ApiError::field_not_found)?;
    if field.field_type != from_type || field.options.is_single_link() != was_single {
        let public = meta::public_forms(&mut *tx, &table.id).await?;
        meta::update_view_configs(&mut tx, &table.id, |v, c| {
            c.retype_field(&field, public.contains(&v.id))
        })
        .await?;
    }
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: table.id.clone(),
        },
    )
    .await?;
    tx.commit().await?;
    state.events.totals.forget_table(&table.id);
    Ok(FieldChange {
        field: Some(field),
        cleared,
    })
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    delete_as(&state, Actor::Session(&user), &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes a field other than the primary one, after checking the actor may
/// change its table. Returns the field as it was.
pub async fn delete_as(state: &AppState, actor: Actor<'_>, id: &str) -> ApiResult<Field> {
    let mut tx = ddl::begin(&state.pool).await?;
    check_field_table(&mut tx, actor, id).await?;
    let (table, f) = load(&mut tx, id).await?;
    if f.primary {
        return Err(ApiError::invalid_request(
            "The primary field can't be deleted. Make another field primary first.",
        ));
    }
    field::delete(&mut tx, &table, &f).await?;
    events::notify(
        &mut *tx,
        &ChangeEvent::Schema {
            table: table.id.clone(),
        },
    )
    .await?;
    tx.commit().await?;
    state.events.totals.forget_table(&table.id);
    Ok(f)
}
