//! The search backend, stored in `tabula.settings` under `search`.

use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;
use ts_rs::TS;

pub const KEY: &str = "search";

/// Where record search runs. Off searches table and view names only, in the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum SearchBackend {
    #[default]
    Off,
    /// `tabula.search_docs` with a pg_trgm index.
    Postgres,
    Meilisearch,
}

impl SearchBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Postgres => "postgres",
            Self::Meilisearch => "meilisearch",
        }
    }
}

/// The stored value. The Meilisearch key never leaves the server.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stored {
    #[serde(default)]
    pub backend: SearchBackend,
    #[serde(default)]
    pub meili: Option<Meili>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meili {
    pub url: String,
    pub key: Option<String>,
    pub index: String,
}

impl Meili {
    pub const DEFAULT_INDEX: &str = "tabula";

    /// What's wrong with the URL or index name, if anything.
    pub fn problem(&self) -> Option<(&'static str, &'static str)> {
        if !(self.url.starts_with("http://") || self.url.starts_with("https://")) {
            return Some(("meiliUrl", "The URL starts with http:// or https://"));
        }
        if !self
            .index
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Some(("meiliIndex", "Index names use letters, numbers, - and _"));
        }
        None
    }
}

impl Stored {
    pub async fn load(conn: impl PgExecutor<'_>) -> sqlx::Result<Stored> {
        let value: Option<sqlx::types::Json<Stored>> =
            sqlx::query_scalar("SELECT value FROM tabula.settings WHERE key = $1")
                .bind(KEY)
                .fetch_optional(conn)
                .await?;
        Ok(value.map(|v| v.0).unwrap_or_default())
    }

    pub async fn save(&self, conn: impl PgExecutor<'_>) -> sqlx::Result<()> {
        sqlx::query(
            "INSERT INTO tabula.settings (key, value) VALUES ($1, $2)
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
        )
        .bind(KEY)
        .bind(sqlx::types::Json(self))
        .execute(conn)
        .await?;
        Ok(())
    }
}
