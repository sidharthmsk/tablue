//! Extracts searchable text from uploaded files. Pending rows are claimed with
//! a short lease so several server processes can share the work. PDFs use
//! `pdftotext`; plain text is read directly. OCR is deliberately out of scope.

use std::{path::Path, process::Stdio, sync::Arc, time::Duration};

use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use tokio::{
    fs::File,
    io::AsyncReadExt,
    process::Command,
    time::{sleep, timeout},
};

use crate::{
    ddl::ident,
    events::Events,
    files::{Files, SpoolError, spool},
    ids,
};

/// Text kept per file. Four UTF-8 bytes per character is the safe read cap.
pub const MAX_TEXT_CHARS: usize = 100_000;
const READ_BYTES: u64 = (MAX_TEXT_CHARS * 4) as u64 + 4;
const POLL: Duration = Duration::from_secs(1);
const PDF_TIMEOUT: Duration = Duration::from_secs(30);
const THUMB_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExtractKind {
    Text,
    Pdf,
    Skip,
}

fn kind(content_type: &str, name: &str) -> ExtractKind {
    if content_type == "application/pdf" || name.to_ascii_lowercase().ends_with(".pdf") {
        ExtractKind::Pdf
    } else if (content_type.starts_with("text/") && content_type != "text/html")
        || matches!(
            content_type,
            "application/json" | "application/xml" | "application/yaml" | "application/x-yaml"
        )
    {
        ExtractKind::Text
    } else {
        ExtractKind::Skip
    }
}

/// Valid search text: no NULs, single spaces, and a bounded character count.
pub fn normalize_text(bytes: &[u8]) -> String {
    let clean = String::from_utf8_lossy(bytes).replace('\0', " ");
    clean
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TEXT_CHARS)
        .collect()
}

struct Pending {
    id: String,
    key: String,
    name: String,
    content_type: String,
}

pub fn start(pool: PgPool, files: Arc<Files>, _events: Arc<Events>) {
    tokio::spawn(run(pool, files));
}

async fn run(pool: PgPool, files: Arc<Files>) {
    let closed = pool.close_event();
    tokio::pin!(closed);
    loop {
        tokio::select! {
            () = &mut closed => return,
            _ = sleep(POLL) => {}
        }
        let file = match next(&pool).await {
            Ok(Some(file)) => file,
            Ok(None) => continue,
            Err(err) => {
                tracing::warn!(error = %err, "can't claim pending file text");
                continue;
            }
        };
        if let Err(err) = extract_one(&pool, &files, file).await {
            tracing::warn!(error = %err, "file text extraction failed");
        }
    }
}

async fn next(pool: &PgPool) -> sqlx::Result<Option<Pending>> {
    let mut conn = pool.acquire().await?;
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "UPDATE tabula.files SET text_claimed_at = now()
         WHERE id = (
           SELECT id FROM tabula.files
           WHERE text_state = 'pending'
             AND (text_claimed_at IS NULL OR text_claimed_at < now() - interval '5 minutes')
           ORDER BY created_at, id LIMIT 1 FOR UPDATE SKIP LOCKED
         )
         RETURNING id, key, name, content_type",
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(id, key, name, content_type)| Pending {
        id,
        key,
        name,
        content_type,
    }))
}

async fn extract_one(pool: &PgPool, files: &Files, file: Pending) -> anyhow::Result<()> {
    match kind(&file.content_type, &file.name) {
        ExtractKind::Skip => {
            let mut conn = pool.acquire().await?;
            sqlx::query(
                "UPDATE tabula.files SET text_state = 'skipped', text = NULL WHERE id = $1",
            )
            .bind(&file.id)
            .execute(&mut *conn)
            .await?;
            touch_referencing_records(&mut conn, &file.id).await?;
            return Ok(());
        }
        ExtractKind::Text | ExtractKind::Pdf => {}
    }

    let dir = files.storage.spool_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let input = dir.join(ids::new_id("extract", 16));
    let output = dir.join(ids::new_id("text", 16));
    let result = async {
        let (stream, _) = files
            .storage
            .get(&file.key)
            .await?
            .ok_or_else(|| anyhow::anyhow!("file is missing from storage"))?;
        let (spooled, _) = spool(&dir, stream, files.max_bytes)
            .await
            .map_err(|e| match e {
                SpoolError::TooLarge => anyhow::anyhow!("file is larger than the upload limit"),
                SpoolError::Io(e) => e.into(),
            })?;
        tokio::fs::rename(spooled, &input).await?;

        let is_pdf = kind(&file.content_type, &file.name) == ExtractKind::Pdf;
        let bytes = if is_pdf {
            let out = File::create(&output).await?;
            let child = Command::new("pdftotext")
                .args(["-enc", "UTF-8"])
                .arg(&input)
                .arg(&output)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;
            let result = timeout(PDF_TIMEOUT, child.wait_with_output()).await;
            let result = result.map_err(|_| anyhow::anyhow!("pdftotext timed out"))??;
            drop(out);
            if !result.status.success() {
                anyhow::bail!(
                    "pdftotext failed: {}",
                    String::from_utf8_lossy(&result.stderr).trim()
                );
            }
            read_capped(&output).await?
        } else {
            read_capped(&input).await?
        };
        let text = normalize_text(&bytes);
        let thumb_key = if is_pdf {
            match make_thumbnail(files, &input, &file.id).await {
                Ok(key) => Some(key),
                Err(err) => {
                    tracing::warn!(error = %err, file = %file.id, "couldn't make a PDF thumbnail");
                    None
                }
            }
        } else {
            None
        };
        let mut conn = pool.acquire().await?;
        sqlx::query(
            "UPDATE tabula.files SET text_state = 'done', text = $2, thumb_key = $3 WHERE id = $1",
        )
        .bind(&file.id)
        .bind(&text)
        .bind(&thumb_key)
        .execute(&mut *conn)
        .await?;
        touch_referencing_records(&mut conn, &file.id).await?;
        Ok(())
    }
    .await;

    let _ = tokio::fs::remove_file(&input).await;
    let _ = tokio::fs::remove_file(&output).await;
    if let Err(err) = result {
        let mut conn = pool.acquire().await?;
        sqlx::query("UPDATE tabula.files SET text_state = 'failed', text = NULL, thumb_key = NULL WHERE id = $1")
            .bind(&file.id)
            .execute(&mut *conn)
            .await?;
        touch_referencing_records(&mut conn, &file.id).await?;
        return Err(err);
    }
    Ok(())
}

async fn make_thumbnail(files: &Files, input: &Path, id: &str) -> anyhow::Result<String> {
    let dir = files.storage.spool_dir();
    let prefix = dir.join(ids::new_id("thumb", 16));
    let output = prefix.with_extension("png");
    let result = async {
        let child = Command::new("pdftoppm")
            .args(["-f", "1", "-singlefile", "-scale-to", "600", "-png"])
            .arg(input)
            .arg(&prefix)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let result = timeout(THUMB_TIMEOUT, child.wait_with_output()).await;
        let result = result.map_err(|_| anyhow::anyhow!("pdftoppm timed out"))??;
        if !result.status.success() {
            anyhow::bail!(
                "pdftoppm failed: {}",
                String::from_utf8_lossy(&result.stderr).trim()
            );
        }
        let size = tokio::fs::metadata(&output).await?.len();
        let key = format!("files/{id}.thumb.png");
        files
            .storage
            .put_file(&key, &output, size, "image/png")
            .await?;
        Ok(key)
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&output).await;
    }
    result
}

async fn read_capped(path: &Path) -> std::io::Result<Vec<u8>> {
    let file = File::open(path).await?;
    let mut bytes = Vec::new();
    file.take(READ_BYTES).read_to_end(&mut bytes).await?;
    Ok(bytes)
}

/// Attachment columns are jsonb arrays of file IDs. Touching the record fires
/// the normal change trigger, so both search backends reindex the new text.
async fn touch_referencing_records(conn: &mut PgConnection, file_id: &str) -> sqlx::Result<()> {
    let fields: Vec<(String, String)> = sqlx::query_as(
        "SELECT format('%I.%I', p.db_schema, t.db_name), f.db_name
         FROM tabula.fields f
         JOIN tabula.tables t ON t.id = f.table_id
         JOIN tabula.projects p ON p.id = t.project_id
         WHERE f.type = 'attachment' AND NOT f.broken",
    )
    .fetch_all(&mut *conn)
    .await?;
    for (relation, column) in fields {
        let ids: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT _id FROM {} WHERE {} ? $1",
            relation,
            ident(&column)
        )))
        .bind(file_id)
        .fetch_all(&mut *conn)
        .await?;
        if !ids.is_empty() {
            sqlx::query(AssertSqlSafe(format!(
                "UPDATE {} SET _updated_at = now() WHERE _id = ANY($1)",
                relation
            )))
            .bind(&ids)
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_normalized_and_capped() {
        assert_eq!(
            normalize_text(b"alpha\0\r\n beta\t gamma"),
            "alpha beta gamma"
        );
        assert_eq!(
            normalize_text(&vec![b'x'; 400_000]).chars().count(),
            100_000
        );
    }

    #[test]
    fn unsupported_files_are_skipped() {
        assert_eq!(kind("image/png", "image.png"), ExtractKind::Skip);
        assert_eq!(kind("application/pdf", "scan.pdf"), ExtractKind::Pdf);
        assert_eq!(kind("text/plain", "notes.txt"), ExtractKind::Text);
    }
}
