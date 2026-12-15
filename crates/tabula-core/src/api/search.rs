use std::{collections::HashMap, time::Instant};

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    api::json::ApiJson,
    auth::session::CurrentUser,
    color::TagColor,
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    meta::FieldType,
    query::filter::like_pattern,
    search::{
        Hit, IndexStatus, pg,
        settings::{Meili, SearchBackend, Stored},
    },
    state::AppState,
    users::{Role, User},
};

/// Records from each table, and in all, that one search returns.
const PER_TABLE: usize = 5;
const MAX_RECORDS: usize = 30;
const MAX_NAMES: i64 = 8;
/// Cells shown under each record.
const MAX_CELLS: usize = 3;

fn admin(me: &User) -> ApiResult<()> {
    if me.role != Role::Admin {
        return Err(ApiError::forbidden(
            "Only admins can change search settings",
        ));
    }
    Ok(())
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchSettings {
    pub backend: SearchBackend,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meili_url: Option<String>,
    pub meili_index: String,
    pub meili_key_set: bool,
    /// The server's environment sets the Meilisearch URL, key and index.
    pub meili_from_env: bool,
    pub status: IndexStatus,
    /// Records in the index, when the backend can say.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indexed: Option<u64>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateSearchSettingsRequest {
    pub backend: SearchBackend,
    #[serde(default)]
    #[ts(optional)]
    pub meili_url: Option<String>,
    /// Omit to keep the saved key; send "" to remove it.
    #[serde(default)]
    #[ts(optional)]
    pub meili_key: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub meili_index: Option<String>,
}

async fn settings_response(state: &AppState) -> SearchSettings {
    let stored = state.search.stored();
    let indexed = match stored.backend {
        SearchBackend::Off => None,
        SearchBackend::Postgres => pg::count(&state.pool).await.ok(),
        SearchBackend::Meilisearch => match state.search.meili() {
            Some(m) => m.count().await.ok(),
            None => None,
        },
    };
    SearchSettings {
        backend: stored.backend,
        meili_url: stored.meili.as_ref().map(|m| m.url.clone()),
        meili_index: stored
            .meili
            .as_ref()
            .map_or(Meili::DEFAULT_INDEX.to_owned(), |m| m.index.clone()),
        meili_key_set: stored.meili.as_ref().is_some_and(|m| m.key.is_some()),
        meili_from_env: state.search.meili_from_env(),
        status: state.search.status(),
        indexed,
    }
}

pub async fn get_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> ApiResult<Json<SearchSettings>> {
    admin(&me)?;
    Ok(Json(settings_response(&state).await))
}

pub async fn update_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    ApiJson(req): ApiJson<UpdateSearchSettingsRequest>,
) -> ApiResult<Json<SearchSettings>> {
    admin(&me)?;
    let old = Stored::load(&state.pool).await?;
    let mut next = Stored {
        backend: req.backend,
        meili: old.meili.clone(),
    };
    // The environment's Meilisearch can't be changed here, and isn't saved.
    let env = state.search.meili_from_env();
    if !env && (req.meili_url.is_some() || req.meili_key.is_some() || req.meili_index.is_some()) {
        let prev = old.meili.clone();
        let url = req
            .meili_url
            .or_else(|| prev.as_ref().map(|m| m.url.clone()))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let key = match req.meili_key {
            Some(k) if k.trim().is_empty() => None,
            Some(k) => Some(k.trim().to_owned()),
            None => prev.as_ref().and_then(|m| m.key.clone()),
        };
        let index = req
            .meili_index
            .or_else(|| prev.as_ref().map(|m| m.index.clone()))
            .map(|i| i.trim().to_owned())
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| Meili::DEFAULT_INDEX.to_owned());
        next.meili = Some(Meili { url, key, index });
    }

    match next.backend {
        SearchBackend::Off => {}
        SearchBackend::Postgres => pg::prepare(&state.pool).await.map_err(|err| {
            ApiError::invalid_value(
                "backend",
                format!("Built-in search needs the pg_trgm extension, which this Postgres can't create: {err}"),
            )
        })?,
        SearchBackend::Meilisearch => {
            let next = state.search.with_env(next.clone());
            let m = next
                .meili
                .as_ref()
                .filter(|m| !m.url.is_empty())
                .ok_or_else(|| ApiError::invalid_value("meiliUrl", "Enter your Meilisearch URL"))?;
            if let Some((path, message)) = m.problem() {
                return Err(ApiError::invalid_value(path, message));
            }
            let client = state.search.meili_for(&next).expect("meili is set");
            client
                .prepare()
                .await
                .map_err(|err| {
                    let path = if err.0.contains("API key") { "meiliKey" } else { "meiliUrl" };
                    ApiError::invalid_value(path, err.0)
                })?;
        }
    }

    let mut tx = state.pool.begin().await?;
    next.save(&mut *tx).await?;
    if next != old {
        // A new backend or index starts from nothing.
        sqlx::query("DELETE FROM tabula.search_tables")
            .execute(&mut *tx)
            .await?;
    }
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    tx.commit().await?;
    if old.backend == SearchBackend::Postgres && next.backend != SearchBackend::Postgres {
        pg::clear(&state.pool).await?;
    }
    state.search.apply(next);
    Ok(Json(settings_response(&state).await))
}

/// Rebuilds the index from scratch.
pub async fn reindex(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> ApiResult<StatusCode> {
    admin(&me)?;
    if state.search.backend() == SearchBackend::Off {
        return Err(ApiError::invalid_request("Search is off"));
    }
    sqlx::query("DELETE FROM tabula.search_tables")
        .execute(&state.pool)
        .await?;
    state.search.apply(state.search.stored());
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchRequest {
    pub q: String,
}

/// A cell to show under a result.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HitCell {
    pub field_id: String,
    pub name: String,
    pub text: String,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecordHit {
    pub table_id: String,
    pub record_id: String,
    pub title: String,
    /// The cells that match, or the first few when only the title does.
    pub cells: Vec<HitCell>,
}

#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FieldHit {
    pub table_id: String,
    pub field_id: String,
    pub name: String,
    #[sqlx(try_from = "String")]
    #[serde(rename = "type")]
    pub field_type: FieldType,
}

#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OptionHit {
    pub table_id: String,
    pub field_id: String,
    pub field_name: String,
    pub name: String,
    #[sqlx(try_from = "String")]
    pub color: TagColor,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchResponse {
    pub records: Vec<RecordHit>,
    pub fields: Vec<FieldHit>,
    pub options: Vec<OptionHit>,
    pub took_ms: u32,
}

pub async fn search(
    State(state): State<AppState>,
    _: CurrentUser,
    ApiJson(req): ApiJson<SearchRequest>,
) -> ApiResult<Json<SearchResponse>> {
    let started = Instant::now();
    let backend = state.search.backend();
    if backend == SearchBackend::Off {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "search_off",
            "Search is off. An admin can turn it on in Settings.",
        ));
    }
    let q = req.q.trim();
    if q.is_empty() || q.chars().count() > 200 {
        return Err(ApiError::invalid_value(
            "q",
            "Search for 1 to 200 characters",
        ));
    }
    let pattern = like_pattern(q);
    let names = async {
        tokio::try_join!(
            sqlx::query_as::<_, FieldHit>(
                "SELECT table_id, id AS field_id, name, type AS field_type FROM tabula.fields
                 WHERE name ILIKE $1 AND NOT broken
                 ORDER BY lower(name) LIKE lower($2) || '%' DESC, name, id LIMIT $3",
            )
            .bind(&pattern)
            .bind(q)
            .bind(MAX_NAMES)
            .fetch_all(&state.pool),
            sqlx::query_as::<_, OptionHit>(
                "SELECT f.table_id, f.id AS field_id, f.name AS field_name, c->>'name' AS name, c->>'color' AS color
                 FROM tabula.fields f, jsonb_array_elements(f.options->'choices') AS c
                 WHERE f.type IN ('singleSelect', 'multiSelect') AND NOT f.broken AND c->>'name' ILIKE $1
                 ORDER BY c->>'name', f.id LIMIT $2",
            )
            .bind(&pattern)
            .bind(MAX_NAMES)
            .fetch_all(&state.pool),
        )
    };
    let records = async {
        match backend {
            SearchBackend::Off => Ok(Vec::new()),
            SearchBackend::Postgres => {
                Ok(pg::search(&state.pool, q, PER_TABLE as i64, MAX_RECORDS as i64).await?)
            }
            SearchBackend::Meilisearch => {
                let meili = state
                    .search
                    .meili()
                    .ok_or_else(|| ApiError::invalid_request("Meilisearch isn't set up"))?;
                meili
                    .search(q, PER_TABLE, MAX_RECORDS)
                    .await
                    .map_err(|err| {
                        tracing::warn!(error = %err, "Meilisearch search failed");
                        ApiError::new(StatusCode::BAD_GATEWAY, "search_unavailable", err.0)
                    })
            }
        }
    };
    let ((fields, options), hits) =
        tokio::try_join!(async { names.await.map_err(ApiError::from) }, records)?;
    let records = with_cells(&state, q, hits).await?;
    Ok(Json(SearchResponse {
        records,
        fields,
        options,
        took_ms: u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX),
    }))
}

/// Picks each hit's cells to show and names them.
async fn with_cells(state: &AppState, q: &str, hits: Vec<Hit>) -> ApiResult<Vec<RecordHit>> {
    let tables: Vec<String> = hits.iter().map(|h| h.table_id.clone()).collect();
    let fields: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT id, name, is_primary FROM tabula.fields WHERE table_id = ANY($1) ORDER BY \"order\", id",
    )
    .bind(&tables)
    .fetch_all(&state.pool)
    .await?;
    let order: HashMap<&str, usize> = fields
        .iter()
        .enumerate()
        .map(|(i, (id, ..))| (id.as_str(), i))
        .collect();
    let q = q.to_lowercase();
    Ok(hits
        .into_iter()
        .map(|h| {
            let mut cells: Vec<(usize, &String, &String)> = h
                .cells
                .iter()
                .filter_map(|(id, text)| {
                    let i = *order.get(id.as_str())?;
                    (!fields[i].2).then_some((i, id, text))
                })
                .collect();
            cells.sort_by_key(|c| c.0);
            let matching: Vec<_> = cells
                .iter()
                .filter(|c| c.2.to_lowercase().contains(&q))
                .cloned()
                .collect();
            let shown = if matching.is_empty() { cells } else { matching };
            RecordHit {
                cells: shown
                    .into_iter()
                    .take(MAX_CELLS)
                    .map(|(i, id, text)| HitCell {
                        field_id: id.clone(),
                        name: fields[i].1.clone(),
                        text: excerpt(text, &q),
                    })
                    .collect(),
                table_id: h.table_id,
                record_id: h.record_id,
                title: h.title,
            }
        })
        .collect())
}

/// Long text cut around the first match.
fn excerpt(text: &str, q: &str) -> String {
    const AROUND: usize = 60;
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= AROUND * 2 {
        return text.to_owned();
    }
    let lower: String = text.to_lowercase();
    let at = lower
        .find(q)
        .map_or(0, |byte| lower[..byte].chars().count())
        .min(chars.len());
    let start = at.saturating_sub(AROUND);
    let end = (at + q.chars().count() + AROUND).min(chars.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}
