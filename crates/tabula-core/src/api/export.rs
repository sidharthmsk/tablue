//! `GET /api/views/:id/export.csv`: the view's records as CSV, streamed a
//! batch at a time so big tables don't sit in memory.

use std::collections::HashMap;

use axum::{
    body::{Body, Bytes},
    extract::{Path, Query, State},
    http::header,
    response::Response,
};
use futures_util::TryStreamExt;
use serde::Deserialize;
use sqlx::{PgPool, postgres::PgRow};
use tokio::sync::mpsc;

use crate::{
    auth::session::CurrentUser,
    error::{ApiError, ApiResult},
    meta,
    query::{
        Schema,
        columns::{Links, decode},
        export::{Export, Names, cell_text, content_disposition, push_row},
    },
    state::AppState,
    users,
};

/// Rows per batch: link titles are looked up once per batch.
const BATCH: usize = 500;

#[derive(Deserialize)]
pub struct ExportParams {
    /// The grid's search box, which isn't saved with the view.
    #[serde(default)]
    search: Option<String>,
    /// Starts the file with a byte order mark, so Excel reads it as UTF-8.
    #[serde(default)]
    bom: bool,
}

type Chunk = Result<Bytes, std::io::Error>;

pub async fn csv(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Query(params): Query<ExportParams>,
) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let view = meta::view(&mut *conn, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such view"))?;
    let schema = Schema::load(&mut conn, &view.table_id).await?;
    let export = Export::for_view(&view, &schema, params.search.as_deref())?;
    let users: HashMap<String, String> = users::list(&mut *conn)
        .await?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect();
    drop(conn);

    let disposition = content_disposition(&format!("{} - {}", schema.table.name, view.name));
    let (tx, rx) = mpsc::channel::<Chunk>(4);
    let pool = state.pool.clone();
    tokio::spawn(async move {
        let run = write(&pool, &schema, &export, &users, &me.id, params.bom, &tx);
        if let Err(e) = run.await {
            tracing::error!(error = %e, view = %view.id, "CSV export failed");
            // Ends the body with an error, so the download fails rather than
            // looking complete.
            let _ = tx.send(Err(std::io::Error::other("export failed"))).await;
        }
    });
    let body = Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|chunk| (chunk, rx))
    }));
    Response::builder()
        .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, disposition)
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .map_err(|_| ApiError::internal())
}

/// Sends the header row, then the records a batch at a time. Stops quietly
/// when the client goes away.
async fn write(
    pool: &PgPool,
    schema: &Schema,
    export: &Export,
    users: &HashMap<String, String>,
    me: &str,
    bom: bool,
    tx: &mpsc::Sender<Chunk>,
) -> sqlx::Result<()> {
    let mut head = String::new();
    if bom {
        head.push('\u{feff}');
    }
    push_row(&mut head, export.fields.iter().map(|f| f.name.as_str()));
    if tx.send(Ok(head.into())).await.is_err() {
        return Ok(());
    }
    let sql = export.sql(schema, me);
    let mut conn = pool.acquire().await?;
    let mut rows = sql.fetch(&mut *conn);
    let mut batch = Vec::with_capacity(BATCH);
    loop {
        let row = rows.try_next().await?;
        let done = row.is_none();
        batch.extend(row);
        if batch.len() == BATCH || (done && !batch.is_empty()) {
            let chunk = lines(pool, schema, export, users, &batch).await?;
            batch.clear();
            if tx.send(Ok(chunk.into())).await.is_err() {
                return Ok(());
            }
        }
        if done {
            return Ok(());
        }
    }
}

async fn lines(
    pool: &PgPool,
    schema: &Schema,
    export: &Export,
    users: &HashMap<String, String>,
    rows: &[PgRow],
) -> sqlx::Result<String> {
    let mut links = Links::default();
    let mut values = Vec::with_capacity(rows.len());
    for row in rows {
        let mut record = Vec::with_capacity(export.fields.len());
        for (i, f) in export.fields.iter().enumerate() {
            let value = decode(f, row, i + 1)?;
            links.add(f, &value);
            record.push(value);
        }
        values.push(record);
    }
    let mut conn = pool.acquire().await?;
    let titles = links.titles(&mut conn, schema).await?;
    drop(conn);
    let names = Names {
        titles: &titles,
        users,
    };
    let mut out = String::new();
    for record in &values {
        let cells: Vec<String> = export
            .fields
            .iter()
            .zip(record)
            .map(|(f, v)| cell_text(f, v, &names))
            .collect();
        push_row(&mut out, cells.iter().map(String::as_str));
    }
    Ok(out)
}
