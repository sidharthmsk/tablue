//! File attachments: the `tabula.files` rows, where their bytes are stored,
//! and the rules for naming and serving them.

pub mod copy;
pub mod extract;
pub mod store;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;
use ts_rs::TS;

pub use store::{S3Config, Storage, StorageConfig};

/// 50 MB unless `FILES_MAX_MB` says otherwise.
pub const DEFAULT_MAX_MB: u64 = 50;
const MAX_NAME_CHARS: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum FileTextState {
    #[default]
    Pending,
    Done,
    Failed,
    Skipped,
}

impl From<String> for FileTextState {
    fn from(value: String) -> Self {
        match value.as_str() {
            "done" => Self::Done,
            "failed" => Self::Failed,
            "skipped" => Self::Skipped,
            _ => Self::Pending,
        }
    }
}

/// One file in an attachment cell.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    /// Bytes.
    #[ts(type = "number")]
    pub size: i64,
    /// The MIME type, such as `image/png`.
    #[serde(rename = "type")]
    pub content_type: String,
    /// Whether searchable text is pending, ready, failed, or unsupported.
    #[serde(default)]
    pub text_state: FileTextState,
    /// Private first-page thumbnail, when one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FilesConfig {
    pub storage: StorageConfig,
    pub max_bytes: u64,
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self {
            storage: StorageConfig::Local {
                dir: PathBuf::from("data/files"),
            },
            max_bytes: DEFAULT_MAX_MB * 1024 * 1024,
        }
    }
}

impl FilesConfig {
    /// Reads `FILES_DIR`, `FILES_MAX_MB` and the `S3_*` variables through
    /// `var`. Files go to S3 when `S3_BUCKET` is set, to disk otherwise.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let var = |name: &str| {
            var(name)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let flag =
            |name: &str| var(name).is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes"));
        let max_bytes = match var("FILES_MAX_MB") {
            Some(mb) => {
                let mb: u64 = mb
                    .parse()
                    .ok()
                    .filter(|mb| (1..=100_000).contains(mb))
                    .ok_or_else(|| {
                        anyhow::anyhow!("FILES_MAX_MB must be a whole number from 1 to 100000")
                    })?;
                mb * 1024 * 1024
            }
            None => DEFAULT_MAX_MB * 1024 * 1024,
        };
        let storage = match var("S3_BUCKET") {
            None => StorageConfig::Local {
                dir: var("FILES_DIR").map_or_else(|| PathBuf::from("data/files"), PathBuf::from),
            },
            Some(bucket) => {
                let key = var("S3_ACCESS_KEY_ID").or_else(|| var("AWS_ACCESS_KEY_ID"));
                let secret = var("S3_SECRET_ACCESS_KEY").or_else(|| var("AWS_SECRET_ACCESS_KEY"));
                let (Some(access_key_id), Some(secret_access_key)) = (key, secret) else {
                    anyhow::bail!(
                        "S3_BUCKET needs S3_ACCESS_KEY_ID and S3_SECRET_ACCESS_KEY to be set"
                    );
                };
                let mut prefix = var("S3_PREFIX").unwrap_or_default();
                prefix = prefix.trim_matches('/').to_owned();
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                let config = S3Config {
                    bucket,
                    region: var("S3_REGION")
                        .or_else(|| var("AWS_REGION"))
                        .unwrap_or_else(|| "us-east-1".to_owned()),
                    endpoint: var("S3_ENDPOINT"),
                    access_key_id,
                    secret_access_key,
                    path_style: flag("S3_PATH_STYLE"),
                    prefix,
                    presigned_downloads: flag("S3_PRESIGNED_DOWNLOADS"),
                };
                config.endpoint_url()?;
                StorageConfig::S3(config)
            }
        };
        Ok(Self { storage, max_bytes })
    }
}

/// The attachment store and its upload limit, shared by the handlers.
pub struct Files {
    pub storage: Storage,
    pub max_bytes: u64,
    started: AtomicBool,
}

impl Files {
    pub fn new(config: FilesConfig) -> anyhow::Result<Self> {
        Ok(Self {
            storage: Storage::new(config.storage)?,
            max_bytes: config.max_bytes,
            started: AtomicBool::new(false),
        })
    }

    /// Starts pending-file extraction once for this server process.
    pub fn start_extractor(self: &Arc<Self>, pool: sqlx::PgPool, events: Arc<crate::Events>) {
        if !self.started.swap(true, std::sync::atomic::Ordering::SeqCst) {
            extract::start(pool, Arc::clone(self), events);
        }
    }
}

/// Where a file's bytes are kept, relative to the store.
pub fn key_for(id: &str) -> String {
    format!("files/{id}")
}

/// The name shown for an upload: its last path segment, without control
/// characters, at most 200 characters.
pub fn clean_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_owned()
    } else {
        cleaned.to_owned()
    }
}

/// The upload's MIME type: what the browser said, unless that's missing or
/// generic, then a guess from the name.
pub fn content_type_for(name: &str, declared: Option<&str>) -> String {
    let declared = declared
        .map(|d| {
            d.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|d| {
            d != "application/octet-stream"
                && d.split_once('/').is_some_and(|(t, s)| {
                    let token = |p: &str| {
                        !p.is_empty()
                            && p.chars()
                                .all(|c| c.is_ascii_alphanumeric() || "!#$&-^_.+".contains(c))
                    };
                    token(t) && token(s)
                })
        });
    declared.unwrap_or_else(|| {
        mime_guess::from_path(name)
            .first_raw()
            .unwrap_or("application/octet-stream")
            .to_owned()
    })
}

/// Types the browser may show in a tab. Everything else is downloaded, and
/// SVG and HTML never render on this origin.
pub fn shows_inline(content_type: &str) -> bool {
    matches!(
        content_type,
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/avif"
            | "application/pdf"
            | "text/plain"
            | "audio/mpeg"
            | "audio/wav"
            | "audio/ogg"
            | "video/mp4"
            | "video/webm"
    )
}

/// A `Content-Disposition` header value with an ASCII fallback name and the
/// UTF-8 name in `filename*`.
pub fn content_disposition(inline: bool, name: &str) -> String {
    let fallback: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut encoded = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    let kind = if inline { "inline" } else { "attachment" };
    format!("{kind}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

pub enum SpoolError {
    TooLarge,
    Io(std::io::Error),
}

impl From<std::io::Error> for SpoolError {
    fn from(e: std::io::Error) -> Self {
        SpoolError::Io(e)
    }
}

/// Writes `body` to a new file in `dir`, refusing to go past `max_bytes`.
/// Returns the file and its size; the file is removed on error.
pub async fn spool<E: std::fmt::Display>(
    dir: &Path,
    mut body: impl futures_util::Stream<Item = Result<bytes::Bytes, E>> + Unpin,
    max_bytes: u64,
) -> Result<(PathBuf, u64), SpoolError> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    tokio::fs::create_dir_all(dir).await?;
    let path = dir.join(crate::ids::new_id("upload", 16));
    let result = async {
        let mut file = tokio::fs::File::create(&path).await?;
        let mut size = 0u64;
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|e| std::io::Error::other(e.to_string()))?;
            size += chunk.len() as u64;
            if size > max_bytes {
                return Err(SpoolError::TooLarge);
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        file.sync_all().await?;
        Ok(size)
    }
    .await;
    match result {
        Ok(size) => Ok((path, size)),
        Err(e) => {
            let _ = tokio::fs::remove_file(&path).await;
            Err(e)
        }
    }
}

pub async fn get(db: impl PgExecutor<'_>, id: &str) -> sqlx::Result<Option<(Attachment, String)>> {
    let row: Option<(String, String, i64, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, name, size, content_type, key, text_state, thumb_key FROM tabula.files WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(
        |(id, name, size, content_type, key, text_state, thumb_key)| {
            let thumb_url = thumb_key.map(|_| {
                format!(
                    "/api/files/{}/thumb",
                    url::form_urlencoded::byte_serialize(id.as_bytes()).collect::<String>()
                )
            });
            (
                Attachment {
                    id,
                    name,
                    size,
                    content_type,
                    text_state: FileTextState::from(text_state),
                    thumb_url,
                },
                key,
            )
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn disk_is_the_default() {
        let c = FilesConfig::from_env(env(&[])).unwrap();
        assert!(
            matches!(c.storage, StorageConfig::Local { ref dir } if dir == &PathBuf::from("data/files"))
        );
        assert_eq!(c.max_bytes, 50 * 1024 * 1024);
        let c = FilesConfig::from_env(env(&[("FILES_DIR", "/srv/files"), ("FILES_MAX_MB", "5")]))
            .unwrap();
        assert!(
            matches!(c.storage, StorageConfig::Local { ref dir } if dir == &PathBuf::from("/srv/files"))
        );
        assert_eq!(c.max_bytes, 5 * 1024 * 1024);
        assert!(FilesConfig::from_env(env(&[("FILES_MAX_MB", "0")])).is_err());
        assert!(FilesConfig::from_env(env(&[("FILES_MAX_MB", "lots")])).is_err());
    }

    #[test]
    fn s3_bucket_switches_to_s3() {
        let c = FilesConfig::from_env(env(&[
            ("S3_BUCKET", "files"),
            ("S3_ENDPOINT", "http://localhost:9000"),
            ("S3_ACCESS_KEY_ID", "k"),
            ("S3_SECRET_ACCESS_KEY", "s"),
            ("S3_PATH_STYLE", "true"),
            ("S3_PREFIX", "/tablue/"),
        ]))
        .unwrap();
        let StorageConfig::S3(s3) = c.storage else {
            panic!("not S3")
        };
        assert_eq!(s3.region, "us-east-1");
        assert!(s3.path_style && !s3.presigned_downloads);
        assert_eq!(s3.prefix, "tablue/");

        // The AWS names work too, and R2's region is passed through.
        let c = FilesConfig::from_env(env(&[
            ("S3_BUCKET", "files"),
            ("S3_REGION", "auto"),
            ("AWS_ACCESS_KEY_ID", "k"),
            ("AWS_SECRET_ACCESS_KEY", "s"),
        ]))
        .unwrap();
        let StorageConfig::S3(s3) = c.storage else {
            panic!("not S3")
        };
        assert_eq!((s3.region.as_str(), s3.prefix.as_str()), ("auto", ""));

        let missing =
            FilesConfig::from_env(env(&[("S3_BUCKET", "files"), ("S3_ACCESS_KEY_ID", "k")]));
        assert!(
            missing
                .unwrap_err()
                .to_string()
                .contains("S3_SECRET_ACCESS_KEY")
        );
        let bad = FilesConfig::from_env(env(&[
            ("S3_BUCKET", "files"),
            ("S3_ENDPOINT", "localhost:9000"),
            ("S3_ACCESS_KEY_ID", "k"),
            ("S3_SECRET_ACCESS_KEY", "s"),
        ]));
        assert!(bad.is_err());
    }

    #[test]
    fn names_lose_paths_and_control_characters() {
        assert_eq!(clean_name("C:\\Users\\me\\report.pdf"), "report.pdf");
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("a\u{0}b\nc.txt"), "abc.txt");
        assert_eq!(clean_name("  "), "file");
        assert_eq!(clean_name(".."), "file");
        assert_eq!(clean_name(&"x".repeat(500)).chars().count(), 200);
        assert_eq!(clean_name("Résumé 2026.docx"), "Résumé 2026.docx");
    }

    #[test]
    fn content_types_fall_back_to_the_name() {
        assert_eq!(content_type_for("a.png", Some("image/png")), "image/png");
        assert_eq!(
            content_type_for("a.txt", Some("Text/Plain; charset=utf-8")),
            "text/plain"
        );
        assert_eq!(
            content_type_for("a.pdf", Some("application/octet-stream")),
            "application/pdf"
        );
        assert_eq!(content_type_for("a.pdf", None), "application/pdf");
        assert_eq!(content_type_for("a.png", Some("not a type")), "image/png");
        assert_eq!(content_type_for("noext", None), "application/octet-stream");
    }

    #[test]
    fn only_safe_types_open_in_the_browser() {
        assert!(shows_inline("image/png") && shows_inline("application/pdf"));
        for risky in [
            "image/svg+xml",
            "text/html",
            "application/xhtml+xml",
            "application/javascript",
            "text/xml",
        ] {
            assert!(!shows_inline(risky), "{risky}");
        }
    }

    #[test]
    fn dispositions_quote_safely() {
        assert_eq!(
            content_disposition(false, "a \"b\".txt"),
            "attachment; filename=\"a _b_.txt\"; filename*=UTF-8''a%20%22b%22.txt"
        );
        assert_eq!(
            content_disposition(true, "café.png"),
            "inline; filename=\"caf_.png\"; filename*=UTF-8''caf%C3%A9.png"
        );
    }
}
