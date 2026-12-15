//! Meilisearch over its HTTP API. Documents are `{table}-{record}` so a
//! record ID never collides across tables.

use std::{collections::BTreeMap, time::Duration};

use reqwest::{Client, Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

use crate::{
    query::{Schema, sql::Sql},
    search::{
        Hit,
        docs::{self, Which},
        settings::Meili,
    },
};

#[derive(Clone)]
pub struct MeiliClient {
    http: Client,
    url: String,
    key: Option<String>,
    index: String,
}

#[derive(Debug)]
pub struct MeiliError(pub String);

impl std::fmt::Display for MeiliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<reqwest::Error> for MeiliError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_connect() || err.is_timeout() {
            MeiliError("Can't reach Meilisearch at that URL".into())
        } else {
            MeiliError(format!("Meilisearch request failed: {err}"))
        }
    }
}

impl From<sqlx::Error> for MeiliError {
    fn from(err: sqlx::Error) -> Self {
        MeiliError(format!("Reading records failed: {err}"))
    }
}

type Result<T> = std::result::Result<T, MeiliError>;

impl MeiliClient {
    pub fn new(http: &Client, m: &Meili) -> Self {
        Self {
            http: http.clone(),
            url: m.url.trim_end_matches('/').to_owned(),
            key: m.key.clone().filter(|k| !k.is_empty()),
            index: m.index.clone(),
        }
    }

    fn req(&self, method: Method, path: &str) -> RequestBuilder {
        let r = self
            .http
            .request(method, format!("{}{path}", self.url))
            .timeout(Duration::from_secs(10));
        match &self.key {
            Some(key) => r.bearer_auth(key),
            None => r,
        }
    }

    async fn send(&self, r: RequestBuilder) -> Result<Value> {
        let res = r.send().await?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        let message = body["message"].as_str().unwrap_or("unknown error");
        Err(MeiliError(match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                format!("Meilisearch rejected the API key: {message}")
            }
            _ => format!("Meilisearch: {message}"),
        }))
    }

    fn docs_path(&self) -> String {
        format!("/indexes/{}/documents", self.index)
    }

    /// Checks the server and key, creates the index and sets which
    /// attributes are searched and filtered.
    pub async fn prepare(&self) -> Result<()> {
        self.send(self.req(Method::GET, "/health")).await?;
        let created = self
            .send(
                self.req(Method::POST, "/indexes")
                    .json(&json!({ "uid": self.index, "primaryKey": "id" })),
            )
            .await;
        if let Err(err) = created
            && !err.0.contains("already exists")
        {
            return Err(err);
        }
        self.send(
            self.req(Method::PATCH, &format!("/indexes/{}/settings", self.index))
                .json(&json!({
                    "searchableAttributes": ["title", "cells", "extra"],
                    "filterableAttributes": ["tableId"],
                    "displayedAttributes": ["tableId", "recordId", "title", "cells"],
                })),
        )
        .await?;
        Ok(())
    }

    async fn add(&self, docs: Vec<Value>) -> Result<()> {
        if docs.is_empty() {
            return Ok(());
        }
        self.send(self.req(Method::POST, &self.docs_path()).json(&docs))
            .await?;
        Ok(())
    }

    /// Reads documents with `docs::select` (already in `sql`) and sends them.
    /// Returns the record IDs sent.
    async fn send_rows(
        &self,
        conn: &mut PgConnection,
        table_id: &str,
        sql: Sql,
    ) -> Result<Vec<String>> {
        let rows = sql.fetch_all(&mut *conn).await?;
        let mut ids = Vec::with_capacity(rows.len());
        let mut docs = Vec::with_capacity(rows.len());
        for r in rows {
            let id: String = r.try_get(0)?;
            let title: String = r.try_get(1)?;
            let cells: sqlx::types::Json<Value> = r.try_get(2)?;
            let extra: String = r.try_get(3)?;
            docs.push(json!({
                "id": doc_id(table_id, &id),
                "tableId": table_id,
                "recordId": id,
                "title": title,
                "cells": cells.0,
                "extra": extra,
            }));
            ids.push(id);
        }
        self.add(docs).await?;
        Ok(ids)
    }

    pub async fn index_ids(
        &self,
        conn: &mut PgConnection,
        schema: &Schema,
        ids: Vec<String>,
    ) -> Result<()> {
        let mut sql = Sql::default();
        docs::select(schema, Which::Ids(ids.clone()), &mut sql);
        let found = self.send_rows(conn, &schema.table.id, sql).await?;
        let gone: Vec<String> = ids
            .iter()
            .filter(|id| !found.contains(id))
            .map(|id| doc_id(&schema.table.id, id))
            .collect();
        if !gone.is_empty() {
            self.send(
                self.req(Method::POST, &format!("{}/delete-batch", self.docs_path()))
                    .json(&gone),
            )
            .await?;
        }
        Ok(())
    }

    /// Replaces the table's documents.
    pub async fn index_table(
        &self,
        conn: &mut PgConnection,
        schema: &Schema,
        page: i64,
    ) -> Result<u64> {
        self.drop_tables(std::slice::from_ref(&schema.table.id))
            .await?;
        let mut after = None;
        let mut total = 0;
        loop {
            let mut sql = Sql::default();
            docs::select(
                schema,
                Which::Page {
                    after: after.clone(),
                    limit: page,
                },
                &mut sql,
            );
            let ids = self.send_rows(conn, &schema.table.id, sql).await?;
            total += ids.len() as u64;
            if (ids.len() as i64) < page {
                return Ok(total);
            }
            after = ids.into_iter().max();
        }
    }

    pub async fn drop_tables(&self, table_ids: &[String]) -> Result<()> {
        if table_ids.is_empty() {
            return Ok(());
        }
        self.send(
            self.req(Method::POST, &format!("{}/delete", self.docs_path()))
                .json(&json!({ "filter": [table_ids.iter().map(|t| format!("tableId = {}", quote(t))).collect::<Vec<_>>()] })),
        )
        .await?;
        Ok(())
    }

    /// Drops documents for tables that aren't in `keep`, such as deleted ones.
    pub async fn drop_others(&self, keep: &[String]) -> Result<()> {
        let filter = if keep.is_empty() {
            "tableId EXISTS".to_owned()
        } else {
            format!(
                "tableId NOT IN [{}]",
                keep.iter().map(|t| quote(t)).collect::<Vec<_>>().join(", ")
            )
        };
        self.send(
            self.req(Method::POST, &format!("{}/delete", self.docs_path()))
                .json(&json!({ "filter": filter })),
        )
        .await?;
        Ok(())
    }

    pub async fn count(&self) -> Result<u64> {
        let stats = self
            .send(self.req(Method::GET, &format!("/indexes/{}/stats", self.index)))
            .await?;
        Ok(stats["numberOfDocuments"].as_u64().unwrap_or(0))
    }

    pub async fn search(&self, q: &str, per_table: usize, limit: usize) -> Result<Vec<Hit>> {
        let body = self
            .send(
                self.req(Method::POST, &format!("/indexes/{}/search", self.index))
                    .json(&json!({ "q": q, "limit": limit * 3 })),
            )
            .await?;
        let mut per: BTreeMap<String, usize> = BTreeMap::new();
        let mut out = Vec::new();
        for h in body["hits"].as_array().into_iter().flatten() {
            let table_id = h["tableId"].as_str().unwrap_or_default().to_owned();
            let n = per.entry(table_id.clone()).or_default();
            if *n >= per_table {
                continue;
            }
            *n += 1;
            out.push(Hit {
                table_id,
                record_id: h["recordId"].as_str().unwrap_or_default().to_owned(),
                title: h["title"].as_str().unwrap_or_default().to_owned(),
                cells: serde_json::from_value(h["cells"].clone()).unwrap_or_default(),
            });
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    /// Matching record IDs in one table, for a view's search box. The caller
    /// applies its saved filter, sort and paging in Postgres.
    pub async fn search_table(&self, q: &str, table_id: &str, limit: usize) -> Result<Vec<String>> {
        let body = self
            .send(
                self.req(Method::POST, &format!("/indexes/{}/search", self.index))
                    .json(&json!({
                        "q": q,
                        "limit": limit,
                        "filter": format!("tableId = {}", quote(table_id)),
                    })),
            )
            .await?;
        Ok(body["hits"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|h| h["recordId"].as_str().map(str::to_owned))
            .collect())
    }
}

fn doc_id(table_id: &str, record_id: &str) -> String {
    format!("{table_id}-{record_id}")
}

/// A string in a Meilisearch filter.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}
