//! Keeps the search index current. It follows the change feed, which
//! includes psql writes: changed records are reindexed after a short pause
//! that batches bursts, and records that show a changed record's title
//! through a link are reindexed after them. At startup, after settings
//! change and after missed events it catches up from `tabula.search_tables`.
//! One server process indexes at a time, under an advisory lock.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use sqlx::{Connection, PgConnection, PgPool};
use tokio::{sync::broadcast::error::RecvError, time::Instant};

use crate::{
    ddl,
    events::{ChangeEvent, Events, RecordOp},
    query::Schema,
    search::{IndexState, Search, pg, settings::SearchBackend, settings::Stored},
};

/// Waits this long after a change for more before indexing.
const DEBOUNCE: Duration = Duration::from_millis(200);
/// How often a waiting process tries to become the indexer, and retries after errors.
const TICK: Duration = Duration::from_secs(30);
/// Records per indexing query.
const PAGE: i64 = 1_000;
/// More changed records than this reindex the whole table.
const MAX_IDS: usize = 10_000;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CatchUp {
    /// Index tables the backend has never indexed, such as new ones.
    NewTables,
    /// Also reindex what changed in every table since it was last indexed.
    Everything,
}

#[derive(Default)]
enum Dirty {
    #[default]
    None,
    Ids(HashSet<String>),
    All,
}

impl Dirty {
    fn add(&mut self, ids: impl IntoIterator<Item = String>) {
        match self {
            Dirty::All => {}
            Dirty::None => {
                *self = Dirty::Ids(HashSet::new());
                self.add(ids);
            }
            Dirty::Ids(set) => {
                set.extend(ids);
                if set.len() > MAX_IDS {
                    *self = Dirty::All;
                }
            }
        }
    }
}

struct Indexer {
    pool: PgPool,
    search: Arc<Search>,
    /// Held while this process is the indexer.
    lock: Option<PgConnection>,
    dirty: HashMap<String, Dirty>,
    /// Records whose title may have changed, by table.
    titles: HashMap<String, Dirty>,
    /// Tables whose fields may have changed.
    schemas: HashSet<String>,
    /// Each table's fields as last indexed, to tell field changes from view changes.
    signatures: HashMap<String, String>,
    catch_up: Option<CatchUp>,
    flush_at: Option<Instant>,
}

pub async fn run(pool: PgPool, events: Arc<Events>, search: Arc<Search>) {
    let mut rx = events.subscribe();
    drop(events);
    let closed = pool.close_event();
    tokio::pin!(closed);
    let mut ix = Indexer {
        pool,
        search,
        lock: None,
        dirty: HashMap::new(),
        titles: HashMap::new(),
        schemas: HashSet::new(),
        signatures: HashMap::new(),
        catch_up: Some(CatchUp::Everything),
        flush_at: None,
    };
    ix.reload().await;
    let mut tick = tokio::time::interval(TICK);
    loop {
        let flush_at = ix.flush_at;
        tokio::select! {
            () = &mut closed => return,
            ev = rx.recv() => match ev {
                Ok(ev) => ix.handle(ev).await,
                Err(RecvError::Lagged(_)) => ix.want(CatchUp::Everything),
                Err(RecvError::Closed) => return,
            },
            () = ix.search.kick.notified() => {
                ix.signatures.clear();
                ix.want(CatchUp::Everything);
            }
            _ = tick.tick() => {}
            () = tokio::time::sleep_until(flush_at.unwrap_or_else(Instant::now)), if flush_at.is_some() => {}
        }
        ix.work().await;
    }
}

impl Indexer {
    fn backend(&self) -> SearchBackend {
        self.search.backend()
    }

    fn want(&mut self, c: CatchUp) {
        self.catch_up = self.catch_up.max(Some(c));
    }

    fn mark(&mut self, table: &str, ids: Vec<String>, titles: bool) {
        if titles {
            self.titles
                .entry(table.to_owned())
                .or_default()
                .add(ids.clone());
        }
        self.dirty.entry(table.to_owned()).or_default().add(ids);
        self.flush_at
            .get_or_insert_with(|| Instant::now() + DEBOUNCE);
    }

    /// Reads the settings, which another process may have changed.
    async fn reload(&mut self) {
        match Stored::load(&self.pool).await {
            Ok(stored) => {
                if self.search.set_stored(stored) {
                    self.signatures.clear();
                    self.want(CatchUp::Everything);
                }
            }
            Err(err) => tracing::warn!(error = %err, "can't read search settings"),
        }
    }

    async fn handle(&mut self, ev: ChangeEvent) {
        match ev {
            ChangeEvent::Workspace => {
                self.reload().await;
                self.want(CatchUp::NewTables);
            }
            ChangeEvent::Resync => self.want(CatchUp::Everything),
            _ if self.backend() == SearchBackend::Off => {}
            ChangeEvent::Record { table, op, ids, .. } => match op {
                RecordOp::Bulk => {
                    self.dirty.insert(table.clone(), Dirty::All);
                    self.titles.insert(table, Dirty::All);
                    self.flush_at
                        .get_or_insert_with(|| Instant::now() + DEBOUNCE);
                }
                RecordOp::Insert => self.mark(&table, ids, false),
                RecordOp::Update | RecordOp::Delete => self.mark(&table, ids, true),
            },
            ChangeEvent::Schema { table } => {
                self.schemas.insert(table);
                self.flush_at
                    .get_or_insert_with(|| Instant::now() + DEBOUNCE);
            }
        }
    }

    async fn work(&mut self) {
        if self.backend() == SearchBackend::Off {
            self.dirty.clear();
            self.titles.clear();
            self.schemas.clear();
            self.flush_at = None;
            return;
        }
        if !self.lead().await {
            return;
        }
        if let Some(mode) = self.catch_up.take()
            && let Err(err) = self.run_catch_up(mode).await
        {
            self.fail(err);
            self.want(mode);
            return;
        }
        if self.flush_at.is_some_and(|at| at <= Instant::now()) {
            self.flush_at = None;
            if let Err(err) = self.flush().await {
                self.fail(err);
                self.want(CatchUp::Everything);
            }
        }
    }

    fn fail(&self, err: String) {
        tracing::warn!(error = %err, "search indexing failed, retrying in {TICK:?}");
        self.search.set_status(|s| {
            s.state = IndexState::Error;
            s.error = Some(err);
        });
    }

    /// True while this process holds the indexer lock.
    async fn lead(&mut self) -> bool {
        if let Some(conn) = &mut self.lock {
            if conn.ping().await.is_ok() {
                return true;
            }
            self.lock = None;
            self.want(CatchUp::Everything);
        }
        let Ok(mut conn) = PgConnection::connect_with(&self.pool.connect_options()).await else {
            return false;
        };
        let got: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext('tabula.search'))")
                .fetch_one(&mut conn)
                .await
                .unwrap_or(false);
        if got {
            self.lock = Some(conn);
        }
        got
    }

    async fn run_catch_up(&mut self, mode: CatchUp) -> Result<(), String> {
        let backend = self.backend();
        let tables: Vec<(String, Option<f64>)> = sqlx::query_as(
            "SELECT t.id, extract(epoch FROM s.synced_to)::float8
             FROM tabula.tables t
             LEFT JOIN tabula.search_tables s ON s.table_id = t.id AND s.backend = $1
             ORDER BY t.id",
        )
        .bind(backend.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        if backend == SearchBackend::Meilisearch {
            let meili = self.search.meili().ok_or("Meilisearch isn't set up")?;
            let all: Vec<String> = tables.iter().map(|(id, _)| id.clone()).collect();
            meili.drop_others(&all).await.map_err(|e| e.0)?;
        }
        let todo: Vec<(String, Option<f64>)> = tables
            .into_iter()
            .filter(|(_, synced)| mode == CatchUp::Everything || synced.is_none())
            .collect();
        let total = todo.len() as u32;
        self.search.set_status(|s| {
            *s = super::IndexStatus {
                state: IndexState::Indexing,
                tables_done: 0,
                tables_total: total,
                error: None,
            }
        });
        for (done, (table, synced)) in todo.into_iter().enumerate() {
            let Some(schema) = self.schema(&table).await? else {
                continue;
            };
            self.signatures.insert(table.clone(), signature(&schema));
            let start = self.now().await?;
            match synced {
                None => self.index_table(&schema).await?,
                Some(since) => {
                    let ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT _id FROM {} WHERE _updated_at > to_timestamp($1) LIMIT $2",
                        schema.table.qualified()
                    )))
                    .bind(since)
                    .bind(MAX_IDS as i64 + 1)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(|e| e.to_string())?;
                    if ids.len() > MAX_IDS {
                        self.index_table(&schema).await?;
                    } else {
                        self.index_ids(&schema, ids).await?;
                        if backend == SearchBackend::Postgres {
                            self.sweep(&schema).await?;
                        }
                    }
                }
            }
            self.synced(&table, start).await?;
            self.search.set_status(|s| s.tables_done = done as u32 + 1);
        }
        self.search
            .set_status(|s| *s = super::IndexStatus::default());
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), String> {
        // Field changes reindex the table and the tables that show its titles.
        for table in std::mem::take(&mut self.schemas) {
            let Some(schema) = self.schema(&table).await? else {
                continue;
            };
            let sig = signature(&schema);
            if self.signatures.get(&table) != Some(&sig) {
                self.signatures.insert(table.clone(), sig);
                self.dirty.insert(table.clone(), Dirty::All);
                for (dep, ..) in self.dependents(&table).await? {
                    self.dirty.insert(dep, Dirty::All);
                }
            }
        }
        let start = self.now().await?;
        for (table, dirty) in std::mem::take(&mut self.dirty) {
            let Some(schema) = self.schema(&table).await? else {
                continue;
            };
            match dirty {
                Dirty::None => {}
                Dirty::All => self.index_table(&schema).await?,
                Dirty::Ids(ids) => self.index_ids(&schema, ids.into_iter().collect()).await?,
            }
            self.synced_if_indexed(&table, start).await?;
        }
        // Then the records that show those records' titles through links.
        for (table, changed) in std::mem::take(&mut self.titles) {
            for (dep, field) in self.dependents(&table).await? {
                match &changed {
                    Dirty::None => {}
                    Dirty::All => {
                        self.dirty.insert(dep, Dirty::All);
                    }
                    Dirty::Ids(ids) => {
                        let ids: Vec<String> = ids.iter().cloned().collect();
                        let refs = self.referencing(&dep, &field, &ids).await?;
                        self.dirty.entry(dep).or_default().add(refs);
                    }
                }
            }
        }
        if !self.dirty.is_empty() {
            self.flush_at = Some(Instant::now());
        }
        Ok(())
    }

    async fn schema(&self, table: &str) -> Result<Option<Schema>, String> {
        let mut conn = self.pool.acquire().await.map_err(|e| e.to_string())?;
        match Schema::load(&mut conn, table).await {
            Ok(s) => Ok(Some(s)),
            // Deleted since: Postgres documents went with it; Meilisearch
            // ones go at the next catch-up.
            Err(_) => Ok(None),
        }
    }

    async fn index_table(&self, schema: &Schema) -> Result<(), String> {
        let mut conn = self.pool.acquire().await.map_err(|e| e.to_string())?;
        match self.backend() {
            SearchBackend::Off => Ok(()),
            SearchBackend::Postgres => pg::index_table(&mut conn, schema, PAGE)
                .await
                .map(drop)
                .map_err(|e| e.to_string()),
            SearchBackend::Meilisearch => {
                let meili = self.search.meili().ok_or("Meilisearch isn't set up")?;
                meili
                    .index_table(&mut conn, schema, PAGE)
                    .await
                    .map(drop)
                    .map_err(|e| e.0)
            }
        }
    }

    async fn index_ids(&self, schema: &Schema, ids: Vec<String>) -> Result<(), String> {
        let mut conn = self.pool.acquire().await.map_err(|e| e.to_string())?;
        for chunk in ids.chunks(PAGE as usize) {
            match self.backend() {
                SearchBackend::Off => {}
                SearchBackend::Postgres => pg::index_ids(&mut conn, schema, chunk.to_vec())
                    .await
                    .map_err(|e| e.to_string())?,
                SearchBackend::Meilisearch => {
                    let meili = self.search.meili().ok_or("Meilisearch isn't set up")?;
                    meili
                        .index_ids(&mut conn, schema, chunk.to_vec())
                        .await
                        .map_err(|e| e.0)?
                }
            }
        }
        Ok(())
    }

    /// Drops Postgres documents for records deleted while nobody was listening.
    async fn sweep(&self, schema: &Schema) -> Result<(), String> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM tabula.search_docs d WHERE d.table_id = $1
               AND NOT EXISTS (SELECT 1 FROM {} AS t WHERE t._id = d.record_id)",
            schema.table.qualified()
        )))
        .bind(&schema.table.id)
        .execute(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    async fn now(&self) -> Result<f64, String> {
        sqlx::query_scalar("SELECT extract(epoch FROM clock_timestamp())::float8")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| e.to_string())
    }

    /// Records that the table is indexed up to `at`, less a margin for
    /// transactions that were still committing.
    async fn synced(&self, table: &str, at: f64) -> Result<(), String> {
        sqlx::query(
            "INSERT INTO tabula.search_tables (table_id, backend, synced_to)
             SELECT $1, $2, to_timestamp($3) - interval '5 seconds'
             WHERE EXISTS (SELECT 1 FROM tabula.tables WHERE id = $1)
             ON CONFLICT (table_id) DO UPDATE SET backend = EXCLUDED.backend, synced_to = EXCLUDED.synced_to",
        )
        .bind(table)
        .bind(self.backend().as_str())
        .bind(at)
        .execute(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Moves the mark forward for tables that were fully indexed before.
    async fn synced_if_indexed(&self, table: &str, at: f64) -> Result<(), String> {
        sqlx::query(
            "UPDATE tabula.search_tables SET synced_to = to_timestamp($3) - interval '5 seconds'
             WHERE table_id = $1 AND backend = $2",
        )
        .bind(table)
        .bind(self.backend().as_str())
        .bind(at)
        .execute(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Link fields that point at `table`: (their table, the field).
    async fn dependents(&self, table: &str) -> Result<Vec<(String, crate::meta::Field)>, String> {
        let fields: Vec<crate::meta::Field> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {} FROM tabula.fields
             WHERE type = 'link' AND options->>'linkTableId' = $1 AND NOT broken",
            crate::meta::FIELD_COLUMNS
        )))
        .bind(table)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        Ok(fields
            .into_iter()
            .map(|f| (f.table_id.clone(), f))
            .collect())
    }

    /// Records of `table` that link to `ids` through `field`.
    async fn referencing(
        &self,
        table: &str,
        field: &crate::meta::Field,
        ids: &[String],
    ) -> Result<Vec<String>, String> {
        let mut conn = self.pool.acquire().await.map_err(|e| e.to_string())?;
        let Ok(meta) = ddl::table_meta(&mut conn, table).await else {
            return Ok(Vec::new());
        };
        let sql = if ddl::field::is_junction(field) {
            format!(
                "SELECT DISTINCT _from FROM {} WHERE _to = ANY($1) LIMIT $2",
                meta.relation(&field.db_name)
            )
        } else {
            format!(
                "SELECT _id FROM {} WHERE {} = ANY($1) LIMIT $2",
                meta.qualified(),
                ddl::ident(&field.db_name)
            )
        };
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(ids)
            .bind(MAX_IDS as i64 + 1)
            .fetch_all(&mut *conn)
            .await
            .map_err(|e| e.to_string())
    }
}

/// What a table's documents depend on: its fields, and the fields its links take titles from.
fn signature(schema: &Schema) -> String {
    let mut parts: Vec<String> = schema
        .fields
        .iter()
        .map(|f| {
            format!(
                "{}:{}:{}:{}:{}:{:?}:{:?}",
                f.id,
                f.field_type.as_str(),
                f.db_name,
                f.primary,
                f.broken,
                f.options.link_table_id,
                f.options.single
            )
        })
        .collect();
    let mut targets: Vec<String> = schema
        .targets
        .iter()
        .map(|(id, t)| {
            format!(
                "{id}>{:?}",
                t.primary
                    .as_ref()
                    .map(|p| (&p.id, &p.db_name, p.field_type.as_str()))
            )
        })
        .collect();
    targets.sort();
    parts.extend(targets);
    parts.join("|")
}
