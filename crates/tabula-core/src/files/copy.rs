//! `tabula-server copy-files`: copies every attachment from one store to
//! another, such as from `FILES_DIR` into a new S3 bucket. Files already in
//! the target are skipped, so it can be run again after an interruption.

use sqlx::PgPool;

use super::{Storage, spool};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CopyReport {
    pub copied: u64,
    pub skipped: u64,
    /// Rows whose bytes aren't in the source store.
    pub missing: Vec<String>,
}

pub async fn copy_all(pool: &PgPool, from: &Storage, to: &Storage) -> anyhow::Result<CopyReport> {
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, key, content_type, thumb_key FROM tabula.files ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await?;
    let mut report = CopyReport::default();
    for (id, key, content_type, thumb_key) in rows {
        let mut copied = false;
        let mut missing = false;
        for (object, mime) in std::iter::once((key, content_type))
            .chain(thumb_key.map(|key| (key, "image/png".to_owned())))
        {
            if to.exists(&object).await? {
                continue;
            }
            let Some((stream, _)) = from.get(&object).await? else {
                tracing::warn!(file = %id, key = %object, "not in the source store; skipped");
                missing = true;
                continue;
            };
            let (path, size) = match spool(&to.spool_dir(), stream, u64::MAX).await {
                Ok(spooled) => spooled,
                Err(super::SpoolError::Io(e)) => return Err(e.into()),
                Err(super::SpoolError::TooLarge) => unreachable!("no limit"),
            };
            to.put_file(&object, &path, size, &mime).await?;
            copied = true;
        }
        if missing {
            report.missing.push(id);
        } else if copied {
            report.copied += 1;
        } else {
            report.skipped += 1;
        }
    }
    Ok(report)
}
