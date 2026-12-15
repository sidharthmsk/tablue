//! Built-in search: `tabula.search_docs`, matched with a pg_trgm index.

use sqlx::{PgConnection, PgPool, Row};

use crate::query::filter::like_pattern;

use crate::{
    query::{
        Schema,
        sql::{Arg, Sql},
    },
    search::{
        Hit,
        docs::{self, Which},
    },
};

/// Creates pg_trgm and the trigram index. Fails when the extension isn't installed.
pub async fn prepare(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::raw_sql(
        "CREATE EXTENSION IF NOT EXISTS pg_trgm;
         CREATE INDEX IF NOT EXISTS search_docs_body_trgm
           ON tabula.search_docs USING gin (body gin_trgm_ops);",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Drops every document, for when built-in search is turned off.
pub async fn clear(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query("TRUNCATE tabula.search_docs")
        .execute(pool)
        .await?;
    Ok(())
}

/// Writes documents from `docs::select`, which must already be in `sql`.
/// Returns the IDs written.
async fn upsert(
    conn: &mut PgConnection,
    table_id: &str,
    mut sql: Sql,
) -> sqlx::Result<Vec<String>> {
    let select = std::mem::take(&mut sql.text);
    let p = sql.bind(Arg::Text(table_id.to_owned()));
    sql.push(&format!(
        "INSERT INTO tabula.search_docs (table_id, record_id, title, cells, body)
         SELECT {p}, d.id, d.title, d.cells,
                lower(concat_ws(' ', (SELECT string_agg(e.v, ' ') FROM jsonb_each_text(d.cells) AS e(k, v)), d.extra))
         FROM ({select}) AS d(id, title, cells, extra)
         ON CONFLICT (table_id, record_id) DO UPDATE
           SET title = EXCLUDED.title, cells = EXCLUDED.cells, body = EXCLUDED.body
         RETURNING record_id"
    ));
    let rows = sql.fetch_all(&mut *conn).await?;
    rows.iter().map(|r| r.try_get(0)).collect()
}

/// Reindexes `ids`, dropping the ones that no longer exist.
pub async fn index_ids(
    conn: &mut PgConnection,
    schema: &Schema,
    ids: Vec<String>,
) -> sqlx::Result<()> {
    let mut sql = Sql::default();
    docs::select(schema, Which::Ids(ids.clone()), &mut sql);
    upsert(conn, &schema.table.id, sql).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM tabula.search_docs d WHERE d.table_id = $1 AND d.record_id = ANY($2)
           AND NOT EXISTS (SELECT 1 FROM {} AS t WHERE t._id = d.record_id)",
        schema.table.qualified()
    )))
    .bind(&schema.table.id)
    .bind(&ids)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Reindexes the whole table a page at a time, then drops documents for
/// records that are gone. Returns how many records it indexed.
pub async fn index_table(conn: &mut PgConnection, schema: &Schema, page: i64) -> sqlx::Result<u64> {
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
        let ids = upsert(conn, &schema.table.id, sql).await?;
        total += ids.len() as u64;
        if (ids.len() as i64) < page {
            break;
        }
        after = ids.into_iter().max();
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM tabula.search_docs d WHERE d.table_id = $1
           AND NOT EXISTS (SELECT 1 FROM {} AS t WHERE t._id = d.record_id)",
        schema.table.qualified()
    )))
    .bind(&schema.table.id)
    .execute(&mut *conn)
    .await?;
    Ok(total)
}

pub async fn count(pool: &PgPool) -> sqlx::Result<u64> {
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM tabula.search_docs")
        .fetch_one(pool)
        .await?;
    Ok(n.max(0) as u64)
}

/// Candidates looked at before ranking, so a one-letter query that matches
/// every record stays fast.
const CANDIDATES: i64 = 400;

/// Records whose text contains `q`, then ones that match it loosely (typos),
/// best first, at most `per_table` from each table.
pub async fn search(pool: &PgPool, q: &str, per_table: i64, limit: i64) -> sqlx::Result<Vec<Hit>> {
    let q = q.to_lowercase();
    // Trigram matches need three characters to mean anything.
    let fuzzy = q.chars().count() >= 3;
    let rows = sqlx::query(
        "WITH e AS (
           SELECT d.table_id, d.record_id, d.title, d.cells, true AS exact
           FROM tabula.search_docs d WHERE d.body LIKE $6
           LIMIT $5
         ), f AS (
           SELECT d.table_id, d.record_id, d.title, d.cells, false AS exact
           FROM tabula.search_docs d WHERE $4 AND $1 <% d.body AND d.body NOT LIKE $6
           LIMIT $5 / 2
         ), r AS (
           SELECT m.*,
                  strpos(lower(m.title), $1) > 0 AS in_title,
                  CASE WHEN $4 THEN word_similarity($1, lower(m.title || ' ' || m.cells::text)) ELSE 0 END AS sim
           FROM (SELECT * FROM e UNION ALL SELECT * FROM f) AS m
         ), ranked AS (
           SELECT r.*, row_number() OVER (
             PARTITION BY r.table_id ORDER BY r.exact DESC, r.in_title DESC, r.sim DESC, r.title
           ) AS n
           FROM r
         )
         SELECT table_id, record_id, title, cells FROM ranked
         WHERE n <= $2
         ORDER BY exact DESC, in_title DESC, sim DESC, title
         LIMIT $3",
    )
    .bind(&q)
    .bind(per_table)
    .bind(limit)
    .bind(fuzzy)
    .bind(CANDIDATES)
    .bind(like_pattern(&q))
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(Hit {
                table_id: r.try_get(0)?,
                record_id: r.try_get(1)?,
                title: r.try_get(2)?,
                cells: r.try_get::<sqlx::types::Json<_>, _>(3)?.0,
            })
        })
        .collect()
}
