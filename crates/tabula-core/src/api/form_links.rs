//! Public form links: the workspace turns a form view's link on and off, and
//! anyone with the link can read the form's questions and submit one record.
//! A link reads nothing from the table, so it can't leak records.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, PgExecutor};
use ts_rs::TS;

use crate::{
    api::{json::ApiJson, records::begin_write, views::lock_view},
    auth::session::{ClientIp, CurrentUser},
    ddl,
    error::{ApiError, ApiResult},
    meta::{self, Choice, FieldType, FormConfig, View, ViewType},
    records::{self as writes, CreateRecordsRequest, RecordInput},
    state::AppState,
};

/// Base62 characters in a token: 131 random bits.
const TOKEN_LEN: usize = 22;
const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const CLOSED: &str = "This form isn't accepting responses.";
/// Largest submission body.
pub const SUBMIT_BODY_LIMIT: usize = 64 * 1024;

fn new_token() -> String {
    let mut rng = rand::rng();
    (0..TOKEN_LEN)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect()
}

/// A form view's public link. The page lives at `/f/<token>`.
#[derive(Serialize, TS)]
#[ts(export)]
pub struct FormLink {
    /// Null while the link is off.
    pub token: Option<String>,
}

pub async fn has_link(conn: impl PgExecutor<'_>, view_id: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tabula.form_links WHERE view_id = $1)")
        .bind(view_id)
        .fetch_one(conn)
        .await
}

pub async fn get(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<FormLink>> {
    let mut conn = state.pool.acquire().await?;
    meta::view(&mut *conn, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such view"))?;
    let token = sqlx::query_scalar("SELECT token FROM tabula.form_links WHERE view_id = $1")
        .bind(&id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(Json(FormLink { token }))
}

/// Turns the link on, or replaces its token so the old link stops working.
pub async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Json<FormLink>> {
    let mut tx = ddl::begin(&state.pool).await?;
    let view = lock_view(&mut tx, &id).await?;
    if view.view_type != ViewType::Form {
        return Err(ApiError::invalid_request(
            "Only form views have public links",
        ));
    }
    let fields = meta::fields_of(&mut *tx, &view.table_id).await?;
    if let Some(f) = view
        .config
        .form
        .as_ref()
        .and_then(|form| form.private_field(&fields))
    {
        return Err(ApiError::invalid_request(format!(
            "{} can't be on a public form, because answering it would show your {}. Remove it from the form first.",
            f.name,
            if f.field_type == FieldType::User {
                "team's names"
            } else {
                "records"
            },
        )));
    }
    let token = new_token();
    sqlx::query(
        "INSERT INTO tabula.form_links (view_id, token, created_by) VALUES ($1, $2, $3)
         ON CONFLICT (view_id) DO UPDATE
         SET token = excluded.token, created_by = excluded.created_by, created_at = now()",
    )
    .bind(&id)
    .bind(&token)
    .bind(&me.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(FormLink { token: Some(token) }))
}

pub async fn delete(
    State(state): State<AppState>,
    _: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut tx = ddl::begin(&state.pool).await?;
    lock_view(&mut tx, &id).await?;
    sqlx::query("DELETE FROM tabula.form_links WHERE view_id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What the public page shows: the form's texts and questions, nothing else.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PublicForm {
    pub title: String,
    pub description: Option<String>,
    pub submit_label: String,
    pub thanks: String,
    pub questions: Vec<PublicQuestion>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PublicQuestion {
    pub field: String,
    pub label: String,
    pub help: Option<String>,
    pub required: bool,
    #[serde(rename = "type")]
    pub field_type: FieldType,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub choices: Option<Vec<Choice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub decimals: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub currency: Option<String>,
    /// What the record starts with when the respondent leaves the question alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "string | number | boolean")]
    pub default_value: Option<Value>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct SubmitFormRequest {
    /// Answers by field ID. Only the form's questions may appear.
    #[ts(type = "Record<string, string | number | boolean | null>")]
    pub fields: BTreeMap<String, Value>,
}

/// The form view behind a token, if the link is on.
async fn form_view(conn: &mut PgConnection, token: &str) -> ApiResult<(View, FormConfig)> {
    let closed = || ApiError::not_found(CLOSED);
    if token.len() != TOKEN_LEN || !token.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(closed());
    }
    let view_id: String =
        sqlx::query_scalar("SELECT view_id FROM tabula.form_links WHERE token = $1")
            .bind(token)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(closed)?;
    let view = meta::view(&mut *conn, &view_id).await?.ok_or_else(closed)?;
    if view.view_type != ViewType::Form {
        return Err(closed());
    }
    let form = view.config.form.clone().unwrap_or_default();
    Ok((view, form))
}

pub async fn show(State(state): State<AppState>, Path(token): Path<String>) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let (view, form) = form_view(&mut conn, &token).await?;
    let fields = meta::fields_of(&mut *conn, &view.table_id).await?;
    let questions = form
        .fields
        .iter()
        .filter_map(|q| {
            let f = fields.iter().find(|f| f.id == q.field)?;
            if f.broken || meta::private_on_forms(f) {
                return None;
            }
            Some(PublicQuestion {
                field: f.id.clone(),
                label: q.label.clone().unwrap_or_else(|| f.name.clone()),
                help: q.help.clone(),
                required: q.required,
                field_type: f.field_type,
                choices: f.options.choices.clone(),
                decimals: f.options.decimals,
                currency: f.options.currency.clone(),
                default_value: f.options.default_value.clone(),
            })
        })
        .collect();
    let body = PublicForm {
        title: form.title.unwrap_or(view.name),
        description: form.description,
        submit_label: form.submit_label.unwrap_or_else(|| "Submit".to_owned()),
        thanks: form
            .thanks
            .unwrap_or_else(|| "Thanks, your response was recorded.".to_owned()),
        questions,
    };
    let mut res = Json(body).into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(res)
}

/// No answer: missing, null, blank, an unchecked box or an empty list.
fn unanswered(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        _ => false,
    }
}

/// Creates one record from the answers, at the end of the table, made by no one.
pub async fn submit(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Path(token): Path<String>,
    ApiJson(req): ApiJson<SubmitFormRequest>,
) -> ApiResult<StatusCode> {
    if !state.form_ip_limiter.try_acquire(&ip) {
        return Err(ApiError::rate_limited());
    }
    let table_id = {
        let mut conn = state.pool.acquire().await?;
        form_view(&mut conn, &token).await?.0.table_id
    };
    // Read the form again under the table's lock, so it can't change mid-submit.
    let (mut tx, schema) = begin_write(&state, &table_id, None).await?;
    let (view, form) = form_view(&mut tx, &token).await?;
    if view.table_id != table_id {
        return Err(ApiError::not_found(CLOSED));
    }
    let asked = |id: &str| {
        form.fields.iter().any(|q| q.field == id)
            && schema
                .fields
                .iter()
                .any(|f| f.id == id && !f.broken && !meta::private_on_forms(f))
    };
    if let Some(id) = req.fields.keys().find(|id| !asked(id)) {
        return Err(
            ApiError::invalid_request("That isn't a question on this form")
                .at(format!("fields.{id}")),
        );
    }
    for q in form.fields.iter().filter(|q| q.required && asked(&q.field)) {
        if unanswered(req.fields.get(&q.field)) {
            return Err(ApiError::invalid_value(
                &format!("fields.{}", q.field),
                "Required",
            ));
        }
    }
    let create = CreateRecordsRequest {
        records: vec![RecordInput { fields: req.fields }],
        before: None,
        after: None,
    };
    writes::create(&mut tx, &schema, &create, None)
        .await
        .map_err(|mut e| {
            // Paths name the answer, as `fields.fld_x`, not the record created from it.
            let rest = e
                .path
                .as_deref()
                .and_then(|p| p.strip_prefix("records[0]."));
            if let Some(rest) = rest.map(str::to_owned) {
                e.path = Some(rest);
            }
            e
        })?;
    tx.commit().await?;
    state.events.totals.forget_table(&table_id);
    Ok(StatusCode::NO_CONTENT)
}
