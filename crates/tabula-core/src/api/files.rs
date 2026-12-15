//! Uploading and downloading attachment files. Uploads are the raw bytes
//! with the name in `X-Tabula-File-Name`; the field's cell is then written
//! through the records API with the returned ID.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde::Deserialize;

use crate::{
    auth::session::CurrentUser,
    error::{ApiError, ApiResult},
    files::{self, Attachment, SpoolError},
    ids,
    state::AppState,
};

/// The upload's name, percent-encoded so any Unicode name fits in a header.
/// A custom header also means a cross-site page can't send the request
/// without a CORS preflight, which this server never allows.
pub const NAME_HEADER: &str = "x-tabula-file-name";

fn storage_error(e: impl std::fmt::Display) -> ApiError {
    tracing::error!("file storage: {e}");
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        "storage_unavailable",
        "The file store didn't respond. Try again.",
    )
}

fn too_large(max_bytes: u64) -> ApiError {
    ApiError::too_large(format!(
        "Files can be at most {} MB",
        max_bytes / (1024 * 1024)
    ))
}

pub async fn upload(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<(StatusCode, Json<Attachment>)> {
    let raw_name = headers
        .get(NAME_HEADER)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            ApiError::invalid_request(format!("Send the file's name in {NAME_HEADER}"))
        })?;
    let name =
        files::clean_name(&percent_encoding::percent_decode_str(raw_name).decode_utf8_lossy());
    let declared = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    let content_type = files::content_type_for(&name, declared);

    let store = &state.files;
    let declared_len = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared_len.is_some_and(|len| len > store.max_bytes) {
        return Err(too_large(store.max_bytes));
    }
    let (path, size) = match files::spool(
        &store.storage.spool_dir(),
        body.into_data_stream(),
        store.max_bytes,
    )
    .await
    {
        Ok(spooled) => spooled,
        Err(SpoolError::TooLarge) => return Err(too_large(store.max_bytes)),
        Err(SpoolError::Io(e)) => {
            tracing::error!("spooling an upload: {e}");
            return Err(ApiError::internal());
        }
    };

    let id = ids::new_id("fil", 16);
    let key = files::key_for(&id);
    if let Err(e) = store
        .storage
        .put_file(&key, &path, size, &content_type)
        .await
    {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(storage_error(e));
    }
    let size = i64::try_from(size).unwrap_or(i64::MAX);
    let saved = sqlx::query(
        "INSERT INTO tabula.files (id, key, name, size, content_type, created_by, text_state)
         VALUES ($1, $2, $3, $4, $5, $6, 'pending')",
    )
    .bind(&id)
    .bind(&key)
    .bind(&name)
    .bind(size)
    .bind(&content_type)
    .bind(&user.id)
    .execute(&state.pool)
    .await;
    if let Err(e) = saved {
        let _ = store.storage.delete(&key).await;
        return Err(e.into());
    }
    Ok((
        StatusCode::CREATED,
        Json(Attachment {
            id,
            name,
            size,
            content_type,
            text_state: crate::files::FileTextState::Pending,
            thumb_url: None,
        }),
    ))
}

#[derive(Deserialize)]
pub struct DownloadQuery {
    /// Always save instead of showing images and PDFs in the browser.
    #[serde(default)]
    download: Option<String>,
}

pub async fn thumbnail(
    State(state): State<AppState>,
    CurrentUser(_): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let key: Option<String> =
        sqlx::query_scalar("SELECT thumb_key FROM tabula.files WHERE id = $1")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    let key = key.ok_or_else(|| ApiError::not_found("That file doesn't have a thumbnail"))?;
    let (stream, len) = state
        .files
        .storage
        .get(&key)
        .await
        .map_err(storage_error)?
        .ok_or_else(|| ApiError::not_found("The thumbnail is missing from storage"))?;
    let mut res = Body::from_stream(stream).into_response();
    let headers = res.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    if let Some(len) = len {
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    }
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self'"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400, immutable"),
    );
    Ok(res)
}

const TEXT_PREVIEW_CHARS: usize = 20_000;
const TEXT_PREVIEW_BYTES: u64 = (TEXT_PREVIEW_CHARS * 4) as u64 + 4;

/// A capped, same-origin text preview. It never redirects to S3, so presigned
/// downloads don't require bucket CORS, and it stops reading after 20k chars.
pub async fn text_preview(
    State(state): State<AppState>,
    CurrentUser(_): CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let (file, key) = files::get(&state.pool, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("That file doesn't exist"))?;
    let text_type = (file.content_type.starts_with("text/") && file.content_type != "text/html")
        || matches!(
            file.content_type.as_str(),
            "application/json" | "application/xml" | "application/yaml" | "application/x-yaml"
        );
    if !text_type {
        return Err(ApiError::not_found("That file has no text preview"));
    }
    let (mut stream, _) = state
        .files
        .storage
        .get(&key)
        .await
        .map_err(storage_error)?
        .ok_or_else(|| ApiError::not_found("The file is missing from storage"))?;
    let mut bytes = Vec::new();
    while bytes.len() < TEXT_PREVIEW_BYTES as usize {
        let Some(chunk) = stream.next().await else {
            break;
        };
        let chunk = chunk.map_err(|_| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "storage_unavailable",
                "The file store didn't respond. Try again.",
            )
        })?;
        let room = TEXT_PREVIEW_BYTES as usize - bytes.len();
        bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
    }
    let text = String::from_utf8_lossy(&bytes)
        .chars()
        .take(TEXT_PREVIEW_CHARS)
        .collect::<String>();
    let len = text.len();
    let mut res = Body::from(text).into_response();
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400, immutable"),
    );
    Ok(res)
}

pub async fn download(
    State(state): State<AppState>,
    CurrentUser(_): CurrentUser,
    Path(id): Path<String>,
    Query(q): Query<DownloadQuery>,
) -> ApiResult<Response> {
    let (file, key) = files::get(&state.pool, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("That file doesn't exist"))?;
    let inline = q.download.is_none() && files::shows_inline(&file.content_type);
    let disposition = files::content_disposition(inline, &file.name);

    if let Some(url) = state
        .files
        .storage
        .download_link(&key, &file.content_type, &disposition)
    {
        let mut res = StatusCode::FOUND.into_response();
        let h = res.headers_mut();
        h.insert(
            header::LOCATION,
            HeaderValue::from_str(url.as_str()).map_err(|_| ApiError::internal())?,
        );
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return Ok(res);
    }

    let (stream, len) = state
        .files
        .storage
        .get(&key)
        .await
        .map_err(storage_error)?
        .ok_or_else(|| ApiError::not_found("The file is missing from storage"))?;
    let mut res = Body::from_stream(stream).into_response();
    let h = res.headers_mut();
    let value = |s: &str| HeaderValue::from_str(s).map_err(|_| ApiError::internal());
    h.insert(header::CONTENT_TYPE, value(&file.content_type)?);
    if let Some(len) = len {
        h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    }
    h.insert(header::CONTENT_DISPOSITION, value(&disposition)?);
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // Nothing in a file may run script on this origin. Chrome won't show
    // a PDF under `sandbox`, and PDFs can't reach the page anyway.
    let csp = if file.content_type == "application/pdf" {
        "default-src 'none'; object-src 'self'; plugin-types application/pdf"
    } else {
        "sandbox; default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'"
    };
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(csp),
    );
    // A file never changes under its ID.
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400, immutable"),
    );
    Ok(res)
}
