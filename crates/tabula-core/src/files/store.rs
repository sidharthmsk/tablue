//! Where attachment bytes live: a directory on the server's disk (the
//! default) or an S3-compatible bucket (AWS S3, MinIO, Cloudflare R2,
//! Backblaze B2 and the like). Requests to S3 are presigned with
//! `rusty-s3` and sent with `reqwest`, so the bytes stream both ways.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use bytes::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream::BoxStream};
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
use tokio_util::io::ReaderStream;
use url::Url;

/// A file's bytes, as they arrive.
pub type ByteStream = BoxStream<'static, io::Result<Bytes>>;

/// How long a presigned request stays valid.
const SIGNED_FOR: Duration = Duration::from_secs(15 * 60);
/// How long a presigned download link the browser follows stays valid.
const DOWNLOAD_LINK_FOR: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug)]
pub enum StorageConfig {
    /// `FILES_DIR`, or `data/files` under the working directory.
    Local {
        dir: PathBuf,
    },
    S3(S3Config),
}

#[derive(Clone)]
pub struct S3Config {
    pub bucket: String,
    /// `us-east-1` by default; R2 uses `auto`.
    pub region: String,
    /// `https://s3.<region>.amazonaws.com` when unset.
    pub endpoint: Option<String>,
    pub access_key_id: String,
    pub secret_access_key: String,
    /// `bucket` in the path (`endpoint/bucket/key`), as MinIO needs, instead
    /// of in the host name.
    pub path_style: bool,
    /// Put before every key, such as `tablue/`.
    pub prefix: String,
    /// Send browsers to a short-lived presigned URL instead of streaming
    /// downloads through the server.
    pub presigned_downloads: bool,
}

// Keeps the secret out of logs.
impl std::fmt::Debug for S3Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("endpoint", &self.endpoint)
            .field("path_style", &self.path_style)
            .field("prefix", &self.prefix)
            .field("presigned_downloads", &self.presigned_downloads)
            .finish_non_exhaustive()
    }
}

impl S3Config {
    pub fn endpoint_url(&self) -> anyhow::Result<Url> {
        let raw = match &self.endpoint {
            Some(e) => e.trim().trim_end_matches('/').to_owned(),
            None => format!("https://s3.{}.amazonaws.com", self.region),
        };
        let url = Url::parse(&raw).map_err(|e| anyhow::anyhow!("S3_ENDPOINT {raw:?}: {e}"))?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            anyhow::bail!("S3_ENDPOINT must be an http:// or https:// URL");
        }
        Ok(url)
    }
}

pub enum Storage {
    Local(LocalStore),
    S3(Box<S3Store>),
}

pub struct LocalStore {
    dir: PathBuf,
}

pub struct S3Store {
    bucket: Bucket,
    credentials: Credentials,
    client: reqwest::Client,
    prefix: String,
    presigned_downloads: bool,
}

/// Keys are made by Tablue (`files/fil_…`); anything else is refused so a key
/// can never climb out of the files directory.
fn check_key(key: &str) -> io::Result<()> {
    let ok = !key.is_empty()
        && !key.starts_with('/')
        && key.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        });
    if ok {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidInput, "bad file key"))
    }
}

impl Storage {
    pub fn new(config: StorageConfig) -> anyhow::Result<Self> {
        Ok(match config {
            StorageConfig::Local { dir } => Storage::Local(LocalStore { dir }),
            StorageConfig::S3(c) => {
                let style = if c.path_style {
                    UrlStyle::Path
                } else {
                    UrlStyle::VirtualHost
                };
                let bucket =
                    Bucket::new(c.endpoint_url()?, style, c.bucket.clone(), c.region.clone())
                        .map_err(|e| anyhow::anyhow!("S3 bucket: {e}"))?;
                let client = reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .build()?;
                Storage::S3(Box::new(S3Store {
                    bucket,
                    credentials: Credentials::new(c.access_key_id, c.secret_access_key),
                    client,
                    prefix: c.prefix,
                    presigned_downloads: c.presigned_downloads,
                }))
            }
        })
    }

    /// For the startup log. Never includes credentials.
    pub fn describe(&self) -> String {
        match self {
            Storage::Local(l) => format!("local directory {}", l.dir.display()),
            Storage::S3(s) => format!("S3 bucket {} at {}", s.bucket.name(), s.bucket.base_url()),
        }
    }

    /// Where uploads are spooled before they're stored: next to the files
    /// on disk, so storing is a rename.
    pub fn spool_dir(&self) -> PathBuf {
        match self {
            Storage::Local(l) => l.dir.join(".uploads"),
            Storage::S3(_) => std::env::temp_dir().join("tablue-uploads"),
        }
    }

    /// Stores the finished file at `src` as `key`, consuming it.
    pub async fn put_file(
        &self,
        key: &str,
        src: &Path,
        size: u64,
        content_type: &str,
    ) -> io::Result<()> {
        check_key(key)?;
        match self {
            Storage::Local(l) => {
                let dest = l.dir.join(key);
                if let Some(parent) = dest.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                tokio::fs::rename(src, &dest).await
            }
            Storage::S3(s) => {
                let file = tokio::fs::File::open(src).await?;
                let body = reqwest::Body::wrap_stream(ReaderStream::new(file));
                let url = s
                    .bucket
                    .put_object(Some(&s.credentials), &s.key(key))
                    .sign(SIGNED_FOR);
                let res = s
                    .client
                    .put(url)
                    .header(reqwest::header::CONTENT_LENGTH, size)
                    .header(reqwest::header::CONTENT_TYPE, content_type)
                    .body(body)
                    .send()
                    .await
                    .map_err(io::Error::other)?;
                let result = s3_error(res, "PUT").await;
                let _ = tokio::fs::remove_file(src).await;
                result
            }
        }
    }

    /// The file's bytes and length, or None when it isn't there.
    pub async fn get(&self, key: &str) -> io::Result<Option<(ByteStream, Option<u64>)>> {
        check_key(key)?;
        match self {
            Storage::Local(l) => match tokio::fs::File::open(l.dir.join(key)).await {
                Ok(file) => {
                    let len = file.metadata().await?.len();
                    Ok(Some((ReaderStream::new(file).boxed(), Some(len))))
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            },
            Storage::S3(s) => {
                let url = s
                    .bucket
                    .get_object(Some(&s.credentials), &s.key(key))
                    .sign(SIGNED_FOR);
                let res = s.client.get(url).send().await.map_err(io::Error::other)?;
                if res.status() == reqwest::StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                if !res.status().is_success() {
                    s3_error(res, "GET").await?;
                    return Ok(None);
                }
                let len = res.content_length();
                Ok(Some((
                    res.bytes_stream().map_err(io::Error::other).boxed(),
                    len,
                )))
            }
        }
    }

    pub async fn exists(&self, key: &str) -> io::Result<bool> {
        check_key(key)?;
        match self {
            Storage::Local(l) => tokio::fs::try_exists(l.dir.join(key)).await,
            Storage::S3(s) => {
                let url = s
                    .bucket
                    .head_object(Some(&s.credentials), &s.key(key))
                    .sign(SIGNED_FOR);
                let res = s.client.head(url).send().await.map_err(io::Error::other)?;
                match res.status() {
                    st if st.is_success() => Ok(true),
                    reqwest::StatusCode::NOT_FOUND => Ok(false),
                    _ => s3_error(res, "HEAD").await.map(|()| false),
                }
            }
        }
    }

    pub async fn delete(&self, key: &str) -> io::Result<()> {
        check_key(key)?;
        match self {
            Storage::Local(l) => match tokio::fs::remove_file(l.dir.join(key)).await {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
            Storage::S3(s) => {
                let url = s
                    .bucket
                    .delete_object(Some(&s.credentials), &s.key(key))
                    .sign(SIGNED_FOR);
                let res = s
                    .client
                    .delete(url)
                    .send()
                    .await
                    .map_err(io::Error::other)?;
                s3_error(res, "DELETE").await
            }
        }
    }

    /// A short-lived link straight to the bucket, when `S3_PRESIGNED_DOWNLOADS`
    /// is on. The bucket sends the given headers back with the file.
    pub fn download_link(&self, key: &str, content_type: &str, disposition: &str) -> Option<Url> {
        let Storage::S3(s) = self else { return None };
        if !s.presigned_downloads || check_key(key).is_err() {
            return None;
        }
        let k = s.key(key);
        let mut action = s.bucket.get_object(Some(&s.credentials), &k);
        action
            .query_mut()
            .insert("response-content-type", content_type.to_owned());
        action
            .query_mut()
            .insert("response-content-disposition", disposition.to_owned());
        Some(action.sign(DOWNLOAD_LINK_FOR))
    }
}

impl S3Store {
    fn key(&self, key: &str) -> String {
        format!("{}{key}", self.prefix)
    }
}

/// Ok on a 2xx; otherwise an error naming the status and S3's error code.
async fn s3_error(res: reqwest::Response, what: &str) -> io::Result<()> {
    let status = res.status();
    if status.is_success() {
        return Ok(());
    }
    let body = res.text().await.unwrap_or_default();
    let code = body
        .split_once("<Code>")
        .and_then(|(_, rest)| rest.split_once("</Code>"))
        .map_or("", |(code, _)| code);
    Err(io::Error::other(format!(
        "S3 {what} failed: {status} {code}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s3(endpoint: Option<&str>, path_style: bool) -> S3Config {
        S3Config {
            bucket: "attachments".into(),
            region: "eu-west-1".into(),
            endpoint: endpoint.map(str::to_owned),
            access_key_id: "AKIAEXAMPLE".into(),
            secret_access_key: "very-secret".into(),
            path_style,
            prefix: "tablue/".into(),
            presigned_downloads: true,
        }
    }

    #[test]
    fn keys_stay_inside_the_store() {
        for good in ["files/fil_a1B2c3", "a", "files/x.y"] {
            assert!(check_key(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "/etc/passwd",
            "files/../../x",
            "files//x",
            "./x",
            "files/a b",
            "files/ä",
        ] {
            assert!(check_key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn endpoints_default_to_aws_and_must_be_http() {
        assert_eq!(
            s3(None, false).endpoint_url().unwrap().as_str(),
            "https://s3.eu-west-1.amazonaws.com/"
        );
        assert_eq!(
            s3(Some("http://127.0.0.1:9000/"), true)
                .endpoint_url()
                .unwrap()
                .as_str(),
            "http://127.0.0.1:9000/"
        );
        assert!(s3(Some("ftp://x"), true).endpoint_url().is_err());
        assert!(s3(Some("not a url"), true).endpoint_url().is_err());
    }

    #[test]
    fn debug_output_hides_the_secret() {
        let shown = format!("{:?}", s3(None, false));
        assert!(
            !shown.contains("very-secret") && !shown.contains("AKIAEXAMPLE"),
            "{shown}"
        );
    }

    #[test]
    fn download_links_are_signed_and_carry_the_headers() {
        let path =
            Storage::new(StorageConfig::S3(s3(Some("http://127.0.0.1:9000"), true))).unwrap();
        let url = path
            .download_link("files/fil_x", "image/png", "inline; filename=\"a.png\"")
            .unwrap();
        assert!(
            url.as_str()
                .starts_with("http://127.0.0.1:9000/attachments/tablue/files/fil_x?"),
            "{url}"
        );
        let q: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let has = |k: &str| q.iter().any(|(n, _)| n == k);
        assert!(has("X-Amz-Signature") && has("X-Amz-Credential") && has("X-Amz-Expires"));
        assert!(q.contains(&("response-content-type".into(), "image/png".into())));
        assert!(!url.as_str().contains("very-secret"));

        let host = Storage::new(StorageConfig::S3(s3(None, false))).unwrap();
        let url = host
            .download_link("files/fil_x", "image/png", "inline")
            .unwrap();
        assert_eq!(
            url.host_str(),
            Some("attachments.s3.eu-west-1.amazonaws.com")
        );

        let local = Storage::new(StorageConfig::Local { dir: "x".into() }).unwrap();
        assert!(
            local
                .download_link("files/fil_x", "image/png", "inline")
                .is_none()
        );
    }
}
