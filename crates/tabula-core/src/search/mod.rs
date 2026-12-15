//! Workspace search: record documents kept current from change events, in
//! Postgres (`tabula.search_docs` with pg_trgm) or Meilisearch. Off by
//! default; the browser then searches table and view names only.

pub mod docs;
mod indexer;
pub mod meili;
pub mod pg;
pub mod settings;

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::Notify;
use ts_rs::TS;

use crate::events::Events;
use meili::MeiliClient;
use settings::{Meili, SearchBackend, Stored};

/// One matching record, before the API picks the cells to show.
#[derive(Clone, Debug)]
pub struct Hit {
    pub table_id: String,
    pub record_id: String,
    pub title: String,
    /// Each non-empty field as text, by field ID.
    pub cells: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum IndexState {
    #[default]
    Idle,
    Indexing,
    Error,
}

/// What the indexer is doing, for Settings.
#[derive(Clone, Debug, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IndexStatus {
    pub state: IndexState,
    /// While indexing: tables done and to do.
    pub tables_done: u32,
    pub tables_total: u32,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// This process's search settings, status and indexer.
pub struct Search {
    stored: RwLock<Stored>,
    status: Mutex<IndexStatus>,
    /// Made on first use: building it loads the system's certificates.
    http: OnceLock<reqwest::Client>,
    /// Settings changed here: reload and catch up.
    kick: Notify,
    started: AtomicBool,
    /// Meilisearch set by the environment, used in place of any saved one.
    env_meili: Option<Meili>,
}

impl Default for Search {
    fn default() -> Self {
        Self::new()
    }
}

impl Search {
    pub fn new() -> Self {
        Self::with_env_meili(None)
    }

    pub fn with_env_meili(env_meili: Option<Meili>) -> Self {
        Self {
            stored: RwLock::new(Stored {
                meili: env_meili.clone(),
                ..Stored::default()
            }),
            status: Mutex::new(IndexStatus::default()),
            http: OnceLock::new(),
            kick: Notify::new(),
            started: AtomicBool::new(false),
            env_meili,
        }
    }

    /// Starts the indexer the first time it's called. Call inside a tokio runtime.
    pub fn start(self: &Arc<Self>, pool: PgPool, events: Arc<Events>) {
        if !self.started.swap(true, Ordering::SeqCst) {
            tokio::spawn(indexer::run(pool, events, Arc::clone(self)));
        }
    }

    /// Whether the environment sets the Meilisearch server.
    pub fn meili_from_env(&self) -> bool {
        self.env_meili.is_some()
    }

    /// `stored` with the environment's Meilisearch in place of the saved one.
    pub fn with_env(&self, mut stored: Stored) -> Stored {
        if let Some(m) = &self.env_meili {
            stored.meili = Some(m.clone());
        }
        stored
    }

    /// The settings in effect: the saved ones, with the environment's Meilisearch.
    pub fn stored(&self) -> Stored {
        self.stored.read().unwrap().clone()
    }

    pub fn backend(&self) -> SearchBackend {
        self.stored.read().unwrap().backend
    }

    /// Replaces the settings and has the indexer catch up.
    pub fn apply(&self, stored: Stored) {
        *self.stored.write().unwrap() = self.with_env(stored);
        self.kick.notify_one();
    }

    fn set_stored(&self, stored: Stored) -> bool {
        let stored = self.with_env(stored);
        let mut cur = self.stored.write().unwrap();
        let changed = *cur != stored;
        *cur = stored;
        changed
    }

    pub fn status(&self) -> IndexStatus {
        self.status.lock().unwrap().clone()
    }

    fn set_status(&self, f: impl FnOnce(&mut IndexStatus)) {
        f(&mut self.status.lock().unwrap());
    }

    pub fn meili_for(&self, stored: &Stored) -> Option<MeiliClient> {
        stored
            .meili
            .as_ref()
            .map(|m| MeiliClient::new(self.http.get_or_init(reqwest::Client::new), m))
    }

    pub fn meili(&self) -> Option<MeiliClient> {
        self.meili_for(&self.stored())
    }
}
