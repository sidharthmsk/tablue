use std::{collections::BTreeMap, convert::Infallible};

use axum::{
    Json,
    extract::{FromRequestParts, Path, State},
    http::{StatusCode, request::Parts},
};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use crate::{
    api::json::ApiJson,
    apps::GrantLevel,
    auth::app_session::RecordCaller,
    ddl::{self, Lock},
    error::{ApiError, ApiResult},
    query::{
        Schema,
        aggregate::{AggregateRequest, AggregateResponse},
        groups::{GroupsRequest, GroupsResponse},
        records::{self, QueryRequest, QueryResponse},
    },
    records::{
        self as writes, CreateRecordsRequest, DeleteRecordsRequest, ImportRecordsRequest,
        ImportRecordsResponse, MoveRecordRequest, RecordDetail, RecordsResponse,
        UpdateRecordsRequest,
    },
    search::{docs, settings::SearchBackend},
    state::AppState,
};

async fn schema(state: &AppState, table_id: &str) -> ApiResult<Schema> {
    let mut conn = state.pool.acquire().await?;
    Schema::load(&mut conn, table_id).await
}

pub async fn query(
    State(state): State<AppState>,
    caller: RecordCaller,
    Path(id): Path<String>,
    ApiJson(mut req): ApiJson<QueryRequest>,
) -> ApiResult<Json<QueryResponse>> {
    let schema = caller.narrow(schema(&state, &id).await?, GrantLevel::Read)?;
    let (warning, snippets) = if caller.app.is_some() {
        (None, BTreeMap::new())
    } else {
        apply_indexed_search(&state, &schema, &mut req.filter, &mut req.search).await?
    };
    let mut response = records::run(
        &state.pool,
        &schema,
        &req,
        &caller.user.id,
        &state.events.totals,
    )
    .await?;
    response.warning = warning;
    response.search_snippets = if snippets.is_empty() {
        None
    } else {
        Some(snippets)
    };
    Ok(Json(response))
}

pub async fn groups(
    State(state): State<AppState>,
    caller: RecordCaller,
    Path(id): Path<String>,
    ApiJson(mut req): ApiJson<GroupsRequest>,
) -> ApiResult<Json<GroupsResponse>> {
    let schema = caller.narrow(schema(&state, &id).await?, GrantLevel::Read)?;
    if caller.app.is_none() {
        let _ = apply_indexed_search(&state, &schema, &mut req.filter, &mut req.search).await?;
    }
    Ok(Json(
        crate::query::groups::run(&state.pool, &schema, &req, &caller.user.id).await?,
    ))
}

pub async fn aggregate(
    State(state): State<AppState>,
    caller: RecordCaller,
    Path(id): Path<String>,
    ApiJson(mut req): ApiJson<AggregateRequest>,
) -> ApiResult<Json<AggregateResponse>> {
    let schema = caller.narrow(schema(&state, &id).await?, GrantLevel::Read)?;
    if caller.app.is_none() {
        let _ = apply_indexed_search(&state, &schema, &mut req.filter, &mut req.search).await?;
    }
    Ok(Json(
        crate::query::aggregate::run(&state.pool, &schema, &req, &caller.user.id).await?,
    ))
}

/// Most IDs a view search asks Postgres to apply. The cap keeps the query and
/// its `IN` list bounded when a term matches a large document library.
const MAX_SEARCH_IDS: usize = 1_000;

fn with_id_filter(filter: Option<Value>, ids: Vec<String>) -> Option<Value> {
    let ids = json!({ "id": { "in": ids } });
    Some(match filter {
        Some(filter) => json!({ "and": [filter, ids] }),
        None => ids,
    })
}

/// When Meilisearch is the workspace backend, a view's search box uses its
/// ranking and hidden file text. The existing SQL scope still applies the
/// saved filter, sort, count and paging.
async fn apply_indexed_search(
    state: &AppState,
    schema: &Schema,
    filter: &mut Option<Value>,
    search: &mut Option<String>,
) -> ApiResult<(Option<String>, BTreeMap<String, String>)> {
    let empty = || (None, BTreeMap::new());
    let Some(q) = search.as_deref().map(str::trim).filter(|q| !q.is_empty()) else {
        return Ok(empty());
    };
    if state.search.backend() != SearchBackend::Meilisearch {
        return Ok(empty());
    }
    let meili = state
        .search
        .meili()
        .ok_or_else(|| ApiError::invalid_request("Meilisearch isn't set up"))?;
    let ids = match meili
        .search_table(q, &schema.table.id, MAX_SEARCH_IDS)
        .await
    {
        Ok(ids) => ids,
        Err(err) => {
            tracing::warn!(error = %err, "Meilisearch view search failed");
            let message = if err.0.contains("Can't reach Meilisearch") {
                "File-text search unavailable — matching titles and file names only.".to_owned()
            } else {
                err.0
            };
            return Ok((Some(message), BTreeMap::new()));
        }
    };
    let snippets = match docs::file_texts(&state.pool, schema, &ids).await {
        Ok(texts) => {
            let needle = q.to_lowercase();
            texts
                .into_iter()
                .filter(|(_, text)| text.to_lowercase().contains(&needle))
                .map(|(id, text)| (id, docs::snippet(&text, q)))
                .collect()
        }
        Err(err) => {
            tracing::warn!(error = %err, "couldn't read file text for search snippets");
            BTreeMap::new()
        }
    };
    *filter = with_id_filter(filter.take(), ids);
    *search = None;
    Ok((None, snippets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn indexed_ids_combine_with_the_existing_filter() {
        assert_eq!(
            with_id_filter(Some(json!({ "fld_status": "New" })), vec!["rec_1".into()]),
            Some(json!({ "and": [
                { "fld_status": "New" },
                { "id": { "in": ["rec_1"] } },
            ] }))
        );
    }

    #[test]
    fn no_index_matches_means_no_records() {
        assert_eq!(
            with_id_filter(None, vec![]),
            Some(json!({ "id": { "in": [] } }))
        );
    }
}

/// The tab that sent the request, from `X-Tabula-Client`, when that is 8 to
/// 64 base62 characters. Triggers copy it into change events, so the tab
/// can skip its own.
pub struct ClientTag(pub Option<String>);

impl<S: Send + Sync> FromRequestParts<S> for ClientTag {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let tag = parts
            .headers
            .get("x-tabula-client")
            .and_then(|v| v.to_str().ok())
            .filter(|v| (8..=64).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric()))
            .map(str::to_owned);
        Ok(ClientTag(tag))
    }
}

/// Starts a write: the table is share-locked so its fields can't change
/// underneath, and the client tag is set for the triggers.
pub async fn begin_write(
    state: &AppState,
    table_id: &str,
    client: Option<&str>,
) -> ApiResult<(Transaction<'static, Postgres>, Schema)> {
    let mut tx = ddl::begin(&state.pool).await?;
    ddl::lock_table(&mut tx, table_id, Lock::Share).await?;
    let schema = Schema::load(&mut tx, table_id).await?;
    if let Some(client) = client {
        sqlx::query("SELECT set_config('tabula.client', $1, true)")
            .bind(client)
            .execute(&mut *tx)
            .await?;
    }
    Ok((tx, schema))
}

/// Starts a write for a signed-in caller, narrowed to an app's grants.
pub async fn begin_caller_write(
    state: &AppState,
    caller: &RecordCaller,
    table_id: &str,
    client: Option<&str>,
) -> ApiResult<(Transaction<'static, Postgres>, Schema)> {
    let (tx, schema) = begin_write(state, table_id, client).await?;
    Ok((tx, caller.narrow(schema, GrantLevel::Write)?))
}

pub async fn create(
    State(state): State<AppState>,
    caller: RecordCaller,
    ClientTag(client): ClientTag,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<CreateRecordsRequest>,
) -> ApiResult<Json<RecordsResponse>> {
    let (mut tx, schema) = begin_caller_write(&state, &caller, &id, client.as_deref()).await?;
    let ids = writes::create(&mut tx, &schema, &req, Some(&caller.user.id)).await?;
    let res = writes::read(&mut tx, &schema, &ids).await?;
    tx.commit().await?;
    state.events.totals.forget_table(&id);
    Ok(Json(res))
}

/// One batch of an import: what fits is created, the rest is reported.
pub async fn import(
    State(state): State<AppState>,
    caller: RecordCaller,
    ClientTag(client): ClientTag,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<ImportRecordsRequest>,
) -> ApiResult<Json<ImportRecordsResponse>> {
    let (mut tx, schema) = begin_caller_write(&state, &caller, &id, client.as_deref()).await?;
    let res = writes::import(&mut tx, &schema, &req, Some(&caller.user.id)).await?;
    tx.commit().await?;
    state.events.totals.forget_table(&id);
    Ok(Json(res))
}

pub async fn update(
    State(state): State<AppState>,
    caller: RecordCaller,
    ClientTag(client): ClientTag,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<UpdateRecordsRequest>,
) -> ApiResult<Json<RecordsResponse>> {
    let (mut tx, schema) = begin_caller_write(&state, &caller, &id, client.as_deref()).await?;
    let ids = writes::update(&mut tx, &schema, &req).await?;
    let res = writes::read(&mut tx, &schema, &ids).await?;
    tx.commit().await?;
    state.events.totals.forget_table(&id);
    Ok(Json(res))
}

/// Untagged: the cascade sends `update`s for records that linked to the
/// deleted ones, and the deleting tab has to refetch those too.
pub async fn delete(
    State(state): State<AppState>,
    caller: RecordCaller,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<DeleteRecordsRequest>,
) -> ApiResult<StatusCode> {
    let (mut tx, schema) = begin_caller_write(&state, &caller, &id, None).await?;
    writes::delete(&mut tx, &schema, &req.ids).await?;
    tx.commit().await?;
    state.events.totals.forget_table(&id);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn get(
    State(state): State<AppState>,
    caller: RecordCaller,
    Path((id, rid)): Path<(String, String)>,
) -> ApiResult<Json<RecordDetail>> {
    let mut conn = state.pool.acquire().await?;
    let schema = caller.narrow(Schema::load(&mut conn, &id).await?, GrantLevel::Read)?;
    let meta = writes::meta(&mut conn, &schema, &rid).await?;
    let RecordsResponse { records, titles } =
        writes::read(&mut conn, &schema, std::slice::from_ref(&rid)).await?;
    if records.is_empty() {
        return Err(ApiError::not_found("No such record"));
    }
    Ok(Json(RecordDetail {
        records,
        titles,
        meta,
    }))
}

pub async fn move_record(
    State(state): State<AppState>,
    caller: RecordCaller,
    ClientTag(client): ClientTag,
    Path((id, rid)): Path<(String, String)>,
    ApiJson(req): ApiJson<MoveRecordRequest>,
) -> ApiResult<Json<RecordsResponse>> {
    let (mut tx, schema) = begin_caller_write(&state, &caller, &id, client.as_deref()).await?;
    writes::move_record(&mut tx, &schema, &rid, &req).await?;
    let res = writes::read(&mut tx, &schema, std::slice::from_ref(&rid)).await?;
    tx.commit().await?;
    state.events.totals.forget_table(&id);
    Ok(Json(res))
}
