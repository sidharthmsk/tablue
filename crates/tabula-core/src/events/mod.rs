//! Change events: what changed, sent through Postgres so every server
//! process hears about writes from the API, from psql and from other
//! processes.

pub mod listener;
pub mod totals;
pub mod triggers;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, PgPool};
use tokio::sync::{broadcast, watch};
use totals::TotalCache;
use ts_rs::TS;

/// The Postgres NOTIFY channel.
pub const CHANNEL: &str = "tabula_changes";

/// How far a slow stream may fall behind before it's told to resync.
pub const CAPACITY: usize = 1_024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RecordOp {
    Insert,
    Update,
    Delete,
    /// Too many records to list: refetch.
    Bulk,
}

/// One change, as triggers and schema endpoints send it and
/// `GET /api/events` streams it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum ChangeEvent {
    /// Records of `table` changed. `ids` is empty for `bulk`. `client` is the
    /// writing tab's `X-Tabula-Client`, or null for psql.
    Record {
        table: String,
        op: RecordOp,
        ids: Vec<String>,
        client: Option<String>,
    },
    /// The table's fields or views changed, or it was renamed.
    Schema { table: String },
    /// Projects, tables or people changed.
    Workspace,
    /// Events may have been missed: refetch everything on screen.
    Resync,
}

/// Queues `event` in the caller's transaction. Postgres sends it to every
/// server process when the transaction commits, and drops it on rollback.
pub async fn notify(conn: impl PgExecutor<'_>, event: &ChangeEvent) -> sqlx::Result<()> {
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(serde_json::to_string(event).expect("change events serialize"))
        .execute(conn)
        .await?;
    Ok(())
}

/// This process's side of the change feed: one listener, many streams.
pub struct Events {
    tx: broadcast::Sender<ChangeEvent>,
    ready: watch::Sender<bool>,
    started: AtomicBool,
    /// Query totals, cleared by change events.
    pub totals: TotalCache,
}

impl Default for Events {
    fn default() -> Self {
        Self::new()
    }
}

impl Events {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(CAPACITY);
        let (ready, _) = watch::channel(false);
        Self {
            tx,
            ready,
            started: AtomicBool::new(false),
            totals: TotalCache::default(),
        }
    }

    /// Starts the listener the first time it's called. Call inside a tokio runtime.
    pub fn start(self: &Arc<Self>, pool: PgPool) {
        if !self.started.swap(true, Ordering::SeqCst) {
            tokio::spawn(listener::run(pool, Arc::clone(self)));
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ChangeEvent> {
        self.tx.subscribe()
    }

    /// Clears affected totals, then sends the event to every open stream in
    /// this process. Clearing first means a tab that refetches on the event
    /// never gets the old count.
    pub fn publish(&self, event: ChangeEvent) {
        match &event {
            ChangeEvent::Record { table, .. } | ChangeEvent::Schema { table } => {
                self.totals.forget_table(table)
            }
            ChangeEvent::Workspace | ChangeEvent::Resync => self.totals.clear(),
        }
        // No receivers is fine: nobody is watching.
        let _ = self.tx.send(event);
    }

    /// Resolves once the listener has run LISTEN. Tests wait on this.
    pub async fn ready(&self) {
        let mut rx = self.ready.subscribe();
        let _ = rx.wait_for(|ready| *ready).await;
    }

    fn set_ready(&self) {
        self.ready.send_replace(true);
    }
}
