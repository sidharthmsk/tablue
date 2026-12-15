//! Writing records: the bodies of the create, update, delete, move and get
//! endpoints. Reads for lists stay in `query`.
//!
//! A request becomes a few set-based statements, so a 1,000-row paste fires
//! each statement trigger once: one INSERT, one UPDATE per distinct set of
//! changed columns, and one DELETE plus one INSERT per many-record link field.

pub mod order;
pub mod values;

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection, Row};
use ts_rs::TS;

use crate::{
    ddl::{field::is_junction, ident},
    error::{ApiError, ApiResult},
    meta::{Field, FieldType},
    query::{
        Schema,
        columns::{Links, decode, select_expr},
        records::TableRecord,
        sql::{Arg, Sql},
    },
    records::{
        order::Anchor,
        values::{Bound, RowValues, check_refs, parse_row, parse_value},
    },
};

pub const MAX_RECORDS: usize = 1_000;

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateRecordsRequest {
    pub records: Vec<RecordInput>,
    /// Put the new records just before this record. At the end when neither is sent.
    #[serde(default)]
    #[ts(optional)]
    pub before: Option<String>,
    /// Put the new records just after this record.
    #[serde(default)]
    #[ts(optional)]
    pub after: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct RecordInput {
    /// Values by field ID. Fields not sent are empty.
    #[ts(
        type = "Record<string, string | number | boolean | Array<string> | Array<{ id: string; name: string; size: number; type: string; textState: 'pending' | 'done' | 'failed' | 'skipped'; thumbUrl?: string | null }> | null>"
    )]
    pub fields: BTreeMap<String, Value>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct UpdateRecordsRequest {
    pub records: Vec<RecordUpdate>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct RecordUpdate {
    pub id: String,
    /// Only these fields change.
    #[ts(
        type = "Record<string, string | number | boolean | Array<string> | Array<{ id: string; name: string; size: number; type: string; textState: 'pending' | 'done' | 'failed' | 'skipped'; thumbUrl?: string | null }> | null>"
    )]
    pub fields: BTreeMap<String, Value>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct DeleteRecordsRequest {
    pub ids: Vec<String>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveRecordRequest {
    /// At most one of `before` and `after`: the record to move next to. With neither, it goes to the end.
    #[serde(default)]
    #[ts(optional)]
    pub before: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub after: Option<String>,
    /// Values to write in the same transaction, such as a kanban card's new column.
    #[serde(default)]
    #[ts(
        optional,
        type = "Record<string, string | number | boolean | Array<string> | Array<{ id: string; name: string; size: number; type: string; textState: 'pending' | 'done' | 'failed' | 'skipped'; thumbUrl?: string | null }> | null>"
    )]
    pub fields: Option<BTreeMap<String, Value>>,
}

/// Records as stored, in request order.
#[derive(Serialize, TS)]
#[ts(export)]
pub struct RecordsResponse {
    pub records: Vec<TableRecord>,
    /// The primary value of every record these link to.
    pub titles: BTreeMap<String, Option<String>>,
}

/// Who made a record and when, for the record sheet's footer.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecordMeta {
    /// RFC 3339, UTC.
    pub created_at: String,
    /// A user ID; null for psql inserts and public form submissions.
    pub created_by: Option<String>,
    /// RFC 3339, UTC.
    pub updated_at: String,
}

/// `GET /api/tables/:id/records/:rid`: one record, its titles and its meta.
#[derive(Serialize, TS)]
#[ts(export)]
pub struct RecordDetail {
    pub records: Vec<TableRecord>,
    pub titles: BTreeMap<String, Option<String>>,
    pub meta: RecordMeta,
}

fn check_count(n: usize) -> ApiResult<()> {
    if n > MAX_RECORDS {
        return Err(ApiError::too_large("Send at most 1,000 records at a time"));
    }
    Ok(())
}

/// A user or record deleted between `check_refs` and the write.
fn write_error(err: sqlx::Error) -> ApiError {
    if err
        .as_database_error()
        .is_some_and(|db| db.code().as_deref() == Some("23503"))
    {
        return ApiError::invalid_value(
            "records",
            "A linked record or user was just deleted. Try again.",
        );
    }
    err.into()
}

/// Creates records and returns their IDs, in request order.
pub async fn create(
    conn: &mut PgConnection,
    schema: &Schema,
    req: &CreateRecordsRequest,
    created_by: Option<&str>,
) -> ApiResult<Vec<String>> {
    check_count(req.records.len())?;
    let anchor = Anchor::parse(req.before.as_deref(), req.after.as_deref())?;
    let mut rows = req
        .records
        .iter()
        .enumerate()
        .map(|(i, r)| parse_row(schema, &r.fields, format!("records[{i}].fields")))
        .collect::<ApiResult<Vec<_>>>()?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    apply_defaults(schema, &mut rows);
    check_refs(conn, schema, &rows).await?;
    insert_rows(conn, schema, &anchor, &rows, created_by).await
}

/// Fills in each field's default for a new record that doesn't set it. Only
/// create and import call this: existing records keep what they hold.
fn apply_defaults<'a>(schema: &'a Schema, rows: &mut [RowValues<'a>]) {
    for f in &schema.defaults {
        let value = f.options.default_value.clone().expect("defaults have one");
        for row in rows.iter_mut() {
            if row.get(f).is_some() {
                continue;
            }
            // It was checked when the field was saved; a stale one leaves the field empty.
            if let Ok(bound) = parse_value(f, &value, &row.path_of(f)) {
                row.values.push((f, bound));
            }
        }
    }
}

/// Inserts checked rows at `anchor` and returns their new IDs, in order.
async fn insert_rows(
    conn: &mut PgConnection,
    schema: &Schema,
    anchor: &Anchor,
    rows: &[RowValues<'_>],
    created_by: Option<&str>,
) -> ApiResult<Vec<String>> {
    let positions = order::place(conn, &schema.table, anchor, rows.len(), None).await?;
    let new_ids: Vec<String> = rows.iter().map(|_| crate::ids::new_id("rec", 12)).collect();
    insert_sql(schema, &new_ids, &positions, created_by, rows)
        .execute(&mut *conn)
        .await
        .map_err(write_error)?;
    let id_refs: Vec<&str> = new_ids.iter().map(String::as_str).collect();
    replace_links(conn, schema, &id_refs, rows).await?;
    Ok(new_ids)
}

/// `POST /api/tables/:id/records/import`: one batch of an import, such as a
/// CSV file. Unlike create, a record that doesn't fit is skipped and reported
/// rather than failing the batch. New records go at the end.
#[derive(Deserialize, TS)]
#[ts(export)]
pub struct ImportRecordsRequest {
    /// At most 1,000.
    pub records: Vec<RecordInput>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct ImportRecordsResponse {
    /// IDs of the records made, in request order.
    pub created: Vec<String>,
    /// The records skipped, in request order.
    pub failed: Vec<ImportFailure>,
}

#[derive(Serialize, TS, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportFailure {
    /// The record's position in `records`.
    pub index: u32,
    /// The field it failed on, when there is one.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_id: Option<String>,
    pub message: String,
}

/// Which record of a batch an error's path (`records[3].fields.fld_x`) points
/// at, and the field.
fn failed_at(path: Option<&str>) -> Option<(usize, Option<String>)> {
    let rest = path?.strip_prefix("records[")?;
    let (i, rest) = rest.split_once(']')?;
    let field = rest.strip_prefix(".fields.").map(str::to_owned);
    Some((i.parse().ok()?, field))
}

/// Creates the records of an import batch that fit and reports the rest.
pub async fn import(
    conn: &mut PgConnection,
    schema: &Schema,
    req: &ImportRecordsRequest,
    created_by: Option<&str>,
) -> ApiResult<ImportRecordsResponse> {
    check_count(req.records.len())?;
    let mut failed = Vec::new();
    let mut index = Vec::with_capacity(req.records.len());
    let mut rows = Vec::with_capacity(req.records.len());
    for (i, r) in req.records.iter().enumerate() {
        match parse_row(schema, &r.fields, format!("records[{i}].fields")) {
            Ok(row) => {
                index.push(i);
                rows.push(row);
            }
            Err(e) => failed.push(failure(i, e)),
        }
    }
    // A missing user or linked record fails only its own record. Each pass
    // drops the record check_refs names, so this ends after one pass per bad record.
    while !rows.is_empty() {
        let Err(e) = check_refs(conn, schema, &rows).await else {
            break;
        };
        let at = failed_at(e.path.as_deref()).and_then(|(i, _)| index.iter().position(|&j| j == i));
        let Some(at) = at else { return Err(e) };
        rows.remove(at);
        failed.push(failure(index.remove(at), e));
    }
    failed.sort_by_key(|f| f.index);
    apply_defaults(schema, &mut rows);
    let created = if rows.is_empty() {
        Vec::new()
    } else {
        insert_rows(conn, schema, &Anchor::End, &rows, created_by).await?
    };
    Ok(ImportRecordsResponse { created, failed })
}

fn failure(i: usize, e: ApiError) -> ImportFailure {
    let field_id = failed_at(e.path.as_deref()).and_then(|(_, f)| f);
    ImportFailure {
        index: i as u32,
        field_id,
        message: e.message,
    }
}

/// Changes only the given fields of each record; returns the IDs in request order.
pub async fn update(
    conn: &mut PgConnection,
    schema: &Schema,
    req: &UpdateRecordsRequest,
) -> ApiResult<Vec<String>> {
    check_count(req.records.len())?;
    let mut seen = HashSet::new();
    for (i, r) in req.records.iter().enumerate() {
        if !seen.insert(r.id.as_str()) {
            return Err(
                ApiError::invalid_request("This record appears twice in the request")
                    .at(format!("records[{i}].id")),
            );
        }
    }
    let rows = req
        .records
        .iter()
        .enumerate()
        .map(|(i, r)| parse_row(schema, &r.fields, format!("records[{i}].fields")))
        .collect::<ApiResult<Vec<_>>>()?;
    let ids: Vec<&str> = req.records.iter().map(|r| r.id.as_str()).collect();
    if let Some(i) = lock_missing(conn, schema, &ids, RowLock::Edit).await? {
        return Err(
            ApiError::not_found("That record no longer exists").at(format!("records[{i}].id"))
        );
    }
    check_refs(conn, schema, &rows).await?;
    write_updates(conn, schema, &ids, &rows).await?;
    Ok(ids.into_iter().map(str::to_owned).collect())
}

pub async fn delete(conn: &mut PgConnection, schema: &Schema, ids: &[String]) -> ApiResult<()> {
    check_count(ids.len())?;
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    if let Some(i) = lock_missing(conn, schema, &refs, RowLock::Delete).await? {
        return Err(ApiError::not_found("That record no longer exists").at(format!("ids[{i}]")));
    }
    sqlx::query(AssertSqlSafe(format!(
        "DELETE FROM {} WHERE _id = ANY($1)",
        schema.table.qualified()
    )))
    .bind(ids.to_vec())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Moves one record next to another, writing `fields` first.
pub async fn move_record(
    conn: &mut PgConnection,
    schema: &Schema,
    rid: &str,
    req: &MoveRecordRequest,
) -> ApiResult<()> {
    let anchor = Anchor::parse(req.before.as_deref(), req.after.as_deref())?;
    if anchor.id() == Some(rid) {
        return Err(
            ApiError::invalid_request("A record can't move next to itself").at(anchor.path()),
        );
    }
    if lock_missing(conn, schema, &[rid], RowLock::Edit)
        .await?
        .is_some()
    {
        return Err(ApiError::not_found("That record no longer exists"));
    }
    if let Some(fields) = &req.fields {
        let rows = [parse_row(schema, fields, "fields".to_owned())?];
        check_refs(conn, schema, &rows).await?;
        write_updates(conn, schema, &[rid], &rows).await?;
    }
    let position = order::place(conn, &schema.table, &anchor, 1, Some(rid)).await?[0];
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE {} SET _order = $2 WHERE _id = $1",
        schema.table.qualified()
    )))
    .bind(rid)
    .bind(position)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// How strongly [`lock_missing`] locks rows.
#[derive(Clone, Copy, Debug)]
pub enum RowLock {
    /// For edits and moves, which keep the record's ID. It doesn't conflict
    /// with the `KEY SHARE` lock a foreign key check takes, so writes that
    /// link to these records (or two records linking to each other) don't
    /// wait on it or deadlock.
    Edit,
    /// For deletes, which must wait out anything still linking to the record.
    Delete,
}

impl RowLock {
    fn clause(self) -> &'static str {
        match self {
            RowLock::Edit => "FOR NO KEY UPDATE",
            RowLock::Delete => "FOR UPDATE",
        }
    }
}

/// Locks the records with `lock`, in ID order so concurrent writes don't
/// deadlock, and returns the index of the first one that doesn't exist.
pub async fn lock_missing(
    conn: &mut PgConnection,
    schema: &Schema,
    ids: &[&str],
    lock: RowLock,
) -> ApiResult<Option<usize>> {
    let wanted: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    let found: HashSet<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT _id FROM {} WHERE _id = ANY($1) ORDER BY _id {}",
        schema.table.qualified(),
        lock.clause()
    )))
    .bind(wanted)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    Ok(ids.iter().position(|id| !found.contains(*id)))
}

/// Writes checked values to existing records: one UPDATE per distinct set
/// of columns, then the many-record links.
pub async fn write_updates(
    conn: &mut PgConnection,
    schema: &Schema,
    ids: &[&str],
    rows: &[RowValues<'_>],
) -> ApiResult<()> {
    let mut groups: Vec<(Vec<&str>, Vec<usize>)> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let key: Vec<&str> = row.columns().map(|f| f.id.as_str()).collect();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, members)) => members.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    for (_, members) in &groups {
        let group_ids: Vec<&str> = members.iter().map(|&i| ids[i]).collect();
        let group_rows: Vec<&RowValues> = members.iter().map(|&i| &rows[i]).collect();
        let columns: Vec<&Field> = group_rows[0].columns().collect();
        update_sql(schema, &group_ids, &group_rows, &columns)
            .execute(&mut *conn)
            .await
            .map_err(write_error)?;
    }
    replace_links(conn, schema, ids, rows).await
}

/// Replaces each many-record link sent, as an ordered set.
async fn replace_links(
    conn: &mut PgConnection,
    schema: &Schema,
    ids: &[&str],
    rows: &[RowValues<'_>],
) -> ApiResult<()> {
    for f in schema.fields.iter().filter(|f| is_junction(f) && !f.broken) {
        let sets: Vec<(&str, &[String])> = ids
            .iter()
            .zip(rows)
            .filter_map(|(id, row)| match row.get(f) {
                Some(Bound::Links(to)) => Some((*id, to.as_slice())),
                _ => None,
            })
            .collect();
        if sets.is_empty() {
            continue;
        }
        let (delete, insert) = links_sql(schema, f, &sets);
        delete.execute(&mut *conn).await?;
        if let Some(insert) = insert {
            insert.execute(&mut *conn).await.map_err(write_error)?;
        }
    }
    Ok(())
}

/// One bound array of a column's values, cast to the column's type.
fn array_param(f: &Field, values: Vec<Bound>, sql: &mut Sql) -> String {
    if f.field_type == FieldType::Checkbox {
        let flags = values
            .into_iter()
            .map(|b| matches!(b, Bound::Bool(true)))
            .collect();
        return format!("{}::bool[]", sql.bind(Arg::BoolArray(flags)));
    }
    let texts = values
        .into_iter()
        .map(|b| match b {
            Bound::Scalar(s) => s,
            // Arrays of arrays don't unnest one row at a time, so each record's
            // options travel as JSON text; `stored` turns them back into text[].
            Bound::Tags(names) if !names.is_empty() => serde_json::to_string(&names).ok(),
            Bound::Files(ids) if !ids.is_empty() => serde_json::to_string(&ids).ok(),
            _ => None,
        })
        .collect();
    let p = sql.bind(Arg::OptTextArray(texts));
    match f.field_type {
        FieldType::Attachment => format!("{p}::text[]::jsonb[]"),
        FieldType::Number | FieldType::Currency => format!("{p}::text[]::numeric[]"),
        FieldType::Date => format!("{p}::text[]::date[]"),
        // Times without an offset are in the field's zone.
        FieldType::DateTime => format!(
            "ARRAY(SELECT tabula.to_timestamptz_or_null(v, {}) FROM unnest({p}::text[]) WITH ORDINALITY AS u(v, n) ORDER BY n)",
            f.options.zone_sql()
        ),
        _ => format!("{p}::text[]"),
    }
}

/// The value written from unnest column `v`, made by [`array_param`].
fn stored(f: &Field, v: &str) -> String {
    if f.field_type == FieldType::MultiSelect {
        format!(
            "CASE WHEN {v} IS NOT NULL THEN ARRAY(SELECT jsonb_array_elements_text({v}::jsonb)) END"
        )
    } else {
        v.to_owned()
    }
}

/// `INSERT … SELECT … FROM unnest(…)`: every column any record sets; the
/// others get the column's empty value.
fn insert_sql(
    schema: &Schema,
    ids: &[String],
    positions: &[f64],
    created_by: Option<&str>,
    rows: &[RowValues<'_>],
) -> Sql {
    // A default fills in a field even when the caller can't see it, as in an app's grant.
    let mut columns: Vec<&Field> = Vec::new();
    for f in schema.fields.iter().chain(&schema.defaults) {
        let set = rows.iter().any(|r| r.get(f).is_some());
        if set && !is_junction(f) && !columns.iter().any(|c| c.id == f.id) {
            columns.push(f);
        }
    }
    let mut sql = Sql::default();
    let id_p = sql.bind(Arg::TextArray(ids.to_vec()));
    let order_p = sql.bind(Arg::TextArray(
        positions.iter().map(f64::to_string).collect(),
    ));
    let by_p = sql.bind(Arg::OptText(created_by.map(str::to_owned)));
    let mut arrays = vec![
        format!("{id_p}::text[]"),
        format!("{order_p}::text[]::float8[]"),
    ];
    let mut aliases = vec!["_id".to_owned(), "_order".to_owned()];
    let mut names = vec![
        "_id".to_owned(),
        "_order".to_owned(),
        "_created_by".to_owned(),
    ];
    let mut selects = vec![
        "v._id".to_owned(),
        "v._order".to_owned(),
        format!("{by_p}::text"),
    ];
    if let Some(token) = crate::auth::api_token::acting() {
        names.push("_created_token".to_owned());
        selects.push(format!("{}::text", sql.bind(Arg::Text(token))));
    }
    for (i, f) in columns.iter().enumerate() {
        let values = rows
            .iter()
            .map(|r| r.get(f).cloned().unwrap_or_else(|| Bound::empty(f)))
            .collect();
        arrays.push(array_param(f, values, &mut sql));
        aliases.push(format!("c{i}"));
        names.push(ident(&f.db_name));
        selects.push(stored(f, &format!("v.c{i}")));
    }
    sql.push(&format!(
        "INSERT INTO {} ({}) SELECT {} FROM unnest({}) AS v({})",
        schema.table.qualified(),
        names.join(", "),
        selects.join(", "),
        arrays.join(", "),
        aliases.join(", ")
    ));
    sql
}

/// `UPDATE … FROM unnest(…)` for records that set the same `columns`. It
/// always sets `_updated_at`, so a links-only change still counts as an edit.
fn update_sql(schema: &Schema, ids: &[&str], rows: &[&RowValues<'_>], columns: &[&Field]) -> Sql {
    let mut sql = Sql::default();
    let id_p = sql.bind(Arg::TextArray(
        ids.iter().map(|id| (*id).to_owned()).collect(),
    ));
    let mut arrays = vec![format!("{id_p}::text[]")];
    let mut aliases = vec!["_id".to_owned()];
    let mut sets = vec!["_updated_at = now()".to_owned()];
    for (i, f) in columns.iter().enumerate() {
        let values = rows
            .iter()
            .map(|r| r.get(f).cloned().unwrap_or_else(|| Bound::empty(f)))
            .collect();
        arrays.push(array_param(f, values, &mut sql));
        aliases.push(format!("c{i}"));
        sets.push(format!(
            "{} = {}",
            ident(&f.db_name),
            stored(f, &format!("v.c{i}"))
        ));
    }
    sql.push(&format!(
        "UPDATE {} AS t SET {} FROM unnest({}) AS v({}) WHERE t._id = v._id",
        schema.table.qualified(),
        sets.join(", "),
        arrays.join(", "),
        aliases.join(", ")
    ));
    sql
}

/// Clears the records' rows in `f`'s junction table, then inserts the new
/// sets with `_order` 1..n per record.
fn links_sql(schema: &Schema, f: &Field, sets: &[(&str, &[String])]) -> (Sql, Option<Sql>) {
    let j = schema.table.relation(&f.db_name);
    let mut delete = Sql::default();
    let p = delete.bind(Arg::TextArray(
        sets.iter().map(|(id, _)| (*id).to_owned()).collect(),
    ));
    delete.push(&format!("DELETE FROM {j} WHERE _from = ANY({p})"));
    let (froms, tos): (Vec<String>, Vec<String>) = sets
        .iter()
        .flat_map(|(id, to)| to.iter().map(move |t| ((*id).to_owned(), t.clone())))
        .unzip();
    if froms.is_empty() {
        return (delete, None);
    }
    let mut insert = Sql::default();
    let a = insert.bind(Arg::TextArray(froms));
    let b = insert.bind(Arg::TextArray(tos));
    insert.push(&format!(
        "INSERT INTO {j} (_from, _to, _order)
         SELECT u.f, u.t, row_number() OVER (PARTITION BY u.f ORDER BY u.n)
         FROM unnest({a}::text[], {b}::text[]) WITH ORDINALITY AS u(f, t, n)"
    ));
    (delete, Some(insert))
}

/// Reads records back as stored, in the order of `ids`. Missing IDs are skipped.
pub async fn read(
    conn: &mut PgConnection,
    schema: &Schema,
    ids: &[String],
) -> ApiResult<RecordsResponse> {
    let fields: Vec<&Field> = schema.fields.iter().filter(|f| !f.broken).collect();
    let mut sql = Sql::default();
    sql.push("SELECT t._id");
    for f in &fields {
        sql.push(", ");
        sql.push(&select_expr(schema, f));
    }
    let p = sql.bind(Arg::TextArray(ids.to_vec()));
    sql.push(&format!(
        " FROM {} AS t WHERE t._id = ANY({p})",
        schema.table.qualified()
    ));
    let rows = sql.fetch_all(&mut *conn).await?;
    let mut links = Links::default();
    let mut by_id = HashMap::with_capacity(rows.len());
    for row in &rows {
        let mut values = BTreeMap::new();
        for (i, f) in fields.iter().enumerate() {
            let value = decode(f, row, i + 1)?;
            links.add(f, &value);
            values.insert(f.id.clone(), value);
        }
        let id: String = row.try_get(0)?;
        by_id.insert(id.clone(), TableRecord { id, fields: values });
    }
    let records = ids.iter().filter_map(|id| by_id.remove(id)).collect();
    Ok(RecordsResponse {
        records,
        titles: links.titles(conn, schema).await?,
    })
}

/// A timestamp column as RFC 3339 in UTC, with microseconds.
fn rfc3339(column: &str) -> String {
    format!("to_char({column} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')")
}

pub async fn meta(conn: &mut PgConnection, schema: &Schema, id: &str) -> ApiResult<RecordMeta> {
    let (created_at, created_by, updated_at): (String, Option<String>, String) =
        sqlx::query_as(AssertSqlSafe(format!(
            "SELECT {}, _created_by, {} FROM {} WHERE _id = $1",
            rfc3339("_created_at"),
            rfc3339("_updated_at"),
            schema.table.qualified()
        )))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::not_found("No such record"))?;
    Ok(RecordMeta {
        created_at,
        created_by,
        updated_at,
    })
}
