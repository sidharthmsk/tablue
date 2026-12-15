//! One page of records: `POST /api/tables/:id/records/query`.

use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row};
use ts_rs::TS;

use crate::{
    error::{ApiError, ApiResult},
    events::totals::{TotalCache, TotalKey},
    meta::{Field, SortDir, SortItem},
    query::{
        Schema,
        builtin::{self, Builtin},
        columns::{Links, check_sortable, decode, select_expr, sort_exprs},
        count_u32,
        filter::Where,
        scope::Scope,
        sql::{Arg, Sql},
    },
};

pub const DEFAULT_LIMIT: u32 = 100;
pub const MAX_LIMIT: u32 = 500;

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QueryRequest {
    #[serde(default, rename = "where")]
    #[ts(as = "Option<Where>", optional)]
    pub filter: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub sort: Option<Vec<SortItem>>,
    #[serde(default)]
    #[ts(optional)]
    pub search: Option<String>,
    /// Field IDs to return, and the built-ins `@createdAt` and `@createdBy`
    /// when named. Every field with a column, and no built-ins, when omitted.
    #[serde(default)]
    #[ts(optional)]
    pub fields: Option<Vec<String>>,
    /// 1 to 500; 100 when omitted.
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub offset: Option<u32>,
    /// From an earlier response. Apps page with this instead of `offset`.
    #[serde(default)]
    #[ts(optional)]
    pub cursor: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct TableRecord {
    pub id: String,
    #[ts(
        type = "Record<string, string | number | boolean | Array<string> | Array<{ id: string; name: string; size: number; type: string; textState: 'pending' | 'done' | 'failed' | 'skipped'; thumbUrl?: string | null }> | null>"
    )]
    pub fields: BTreeMap<String, Value>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct QueryResponse {
    pub records: Vec<TableRecord>,
    /// Records matching `where` and `search`.
    pub total: u32,
    /// The primary value of every record this page links to.
    pub titles: BTreeMap<String, Option<String>>,
    /// Pass back for the next page; null on the last one.
    pub cursor: Option<String>,
    /// A non-blocking search warning, such as a temporary index outage.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    /// Short file-text excerpts for records matched by workspace search.
    #[ts(optional)]
    #[serde(
        default,
        rename = "searchSnippets",
        skip_serializing_if = "Option::is_none"
    )]
    pub search_snippets: Option<BTreeMap<String, String>>,
}

/// What a page sorts by: a field, or a built-in that can sort.
#[derive(Clone, Debug)]
pub enum SortKey {
    Field(Box<Field>),
    Builtin(Builtin),
}

/// A checked request: what to return, in which order, from where.
pub struct Page {
    pub sort: Vec<(SortKey, SortDir)>,
    pub fields: Vec<Field>,
    /// Returned after `fields`, under their `@` names.
    pub builtins: Vec<Builtin>,
    pub limit: u32,
    pub offset: u32,
}

/// The built-in `id` names, or None when it isn't one. A key starting with
/// `@` that names none is an error at `path`.
fn builtin_at(id: &str, path: &str) -> ApiResult<Option<Builtin>> {
    if !id.starts_with(builtin::PREFIX) {
        return Ok(None);
    }
    Builtin::parse(id)
        .map(Some)
        .ok_or_else(|| ApiError::invalid_query(path, builtin::unknown(id)))
}

impl Page {
    pub fn parse(req: &QueryRequest, schema: &Schema) -> ApiResult<Page> {
        let mut sort = Vec::new();
        for (i, s) in req.sort.iter().flatten().enumerate() {
            let path = format!("sort[{i}].field");
            if let Some(b) = builtin_at(&s.field, &path)? {
                if b.sort_expr().is_none() {
                    return Err(ApiError::invalid_query(
                        path,
                        format!("{} can't be sorted", b.name()),
                    ));
                }
                sort.push((SortKey::Builtin(b), s.dir));
                continue;
            }
            let f = schema.resolve(&s.field, &path)?;
            check_sortable(f, &path)?;
            sort.push((SortKey::Field(Box::new(f.clone())), s.dir));
        }
        let mut builtins = Vec::new();
        let fields = match &req.fields {
            Some(ids) => {
                let mut fields = Vec::new();
                for (i, id) in ids.iter().enumerate() {
                    let path = format!("fields[{i}]");
                    match builtin_at(id, &path)? {
                        Some(b) if !builtins.contains(&b) => builtins.push(b),
                        Some(_) => {}
                        None => fields.push(schema.resolve(id, &path)?.clone()),
                    }
                }
                fields
            }
            None => schema
                .fields
                .iter()
                .filter(|f| !f.broken)
                .cloned()
                .collect(),
        };
        let limit = req.limit.unwrap_or(DEFAULT_LIMIT);
        if !(1..=MAX_LIMIT).contains(&limit) {
            return Err(ApiError::invalid_request("Use a limit from 1 to 500").at("limit"));
        }
        let offset = match (&req.cursor, req.offset) {
            (Some(_), Some(_)) => {
                return Err(
                    ApiError::invalid_request("Send a cursor or an offset, not both").at("cursor"),
                );
            }
            (Some(c), None) => decode_cursor(c)?,
            (None, offset) => offset.unwrap_or(0),
        };
        Ok(Page {
            sort,
            fields,
            builtins,
            limit,
            offset,
        })
    }
}

pub fn page_sql(page: &Page, scope: &Scope, schema: &Schema, me: &str) -> Sql {
    let select = |f: &Field| select_expr(schema, f);
    let mut sql = select_sql(
        &page.fields,
        select,
        &page.builtins,
        &page.sort,
        scope,
        schema,
        me,
    );
    let limit = sql.bind(Arg::Int(page.limit.into()));
    let offset = sql.bind(Arg::Int(page.offset.into()));
    sql.push(&format!(" LIMIT {limit} OFFSET {offset}"));
    sql
}

/// Every record in `scope`: its ID, then `fields` read with `select`, in `sort`
/// order with position breaking ties. Exports read this, showing a date and
/// time the way a spreadsheet reads one; pages call [`select_sql`], which can
/// also sort on built-ins.
pub fn ordered_sql_with(
    fields: &[Field],
    select: impl Fn(&Field) -> String,
    sort: &[(Field, SortDir)],
    scope: &Scope,
    schema: &Schema,
    me: &str,
) -> Sql {
    let sort: Vec<(SortKey, SortDir)> = sort
        .iter()
        .map(|(f, dir)| (SortKey::Field(Box::new(f.clone())), *dir))
        .collect();
    select_sql(fields, select, &[], &sort, scope, schema, me)
}

/// [`ordered_sql_with`], with built-ins after the fields and sorts on either.
fn select_sql(
    fields: &[Field],
    select: impl Fn(&Field) -> String,
    builtins: &[Builtin],
    sort: &[(SortKey, SortDir)],
    scope: &Scope,
    schema: &Schema,
    me: &str,
) -> Sql {
    let mut sql = Sql::default();
    sql.push("SELECT t._id");
    for f in fields {
        sql.push(", ");
        sql.push(&select(f));
    }
    for b in builtins {
        sql.push(", ");
        sql.push(b.select_expr());
    }
    sql.push(&format!(" FROM {} AS t", schema.table.qualified()));
    scope.where_sql(schema, me, &mut sql);
    sql.push(" ORDER BY ");
    for (key, dir) in sort {
        let exprs = match key {
            SortKey::Field(f) => sort_exprs(schema, f, &mut sql),
            SortKey::Builtin(b) => b.sort_expr().map(str::to_owned).into_iter().collect(),
        };
        for e in exprs {
            sql.push(&format!("{e} {} NULLS LAST, ", dir.sql()));
        }
    }
    sql.push("t._order, t._id");
    sql
}

pub fn count_sql(scope: &Scope, schema: &Schema, me: &str) -> Sql {
    let mut sql = Sql::default();
    sql.push(&format!(
        "SELECT count(*) FROM {} AS t",
        schema.table.qualified()
    ));
    scope.where_sql(schema, me, &mut sql);
    sql
}

fn encode_cursor(offset: u32) -> String {
    URL_SAFE_NO_PAD.encode(format!("o{offset}"))
}

fn decode_cursor(cursor: &str) -> ApiResult<u32> {
    URL_SAFE_NO_PAD
        .decode(cursor)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| s.strip_prefix('o')?.parse().ok())
        .ok_or_else(|| ApiError::invalid_request("That cursor isn't valid").at("cursor"))
}

/// Runs the page and the count side by side on two connections.
pub async fn run(
    pool: &PgPool,
    schema: &Schema,
    req: &QueryRequest,
    me: &str,
    totals: &TotalCache,
) -> ApiResult<QueryResponse> {
    let scope = Scope::parse(req.filter.as_ref(), req.search.as_deref(), schema)?;
    let page = Page::parse(req, schema)?;
    let page_query = page_sql(&page, &scope, schema, me);
    let key = TotalKey::new(
        &schema.table.id,
        req.filter.as_ref(),
        scope.search.as_deref(),
        me,
    )
    .searching(&schema.fields);
    let (rows, total) = match totals.get(&key) {
        Some(total) => (page_query.fetch_all(pool).await?, total),
        None => {
            let generation = totals.generation();
            let count_query = count_sql(&scope, schema, me);
            let (rows, count) =
                tokio::try_join!(page_query.fetch_all(pool), count_query.fetch_one(pool))?;
            let total = count_u32(count.try_get(0)?);
            totals.put(key, generation, total);
            (rows, total)
        }
    };

    let mut links = Links::default();
    let mut records = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut fields = BTreeMap::new();
        for (i, f) in page.fields.iter().enumerate() {
            let value = decode(f, row, i + 1)?;
            links.add(f, &value);
            fields.insert(f.id.clone(), value);
        }
        for (i, b) in page.builtins.iter().enumerate() {
            let value = b.decode(row, page.fields.len() + i + 1)?;
            fields.insert(b.name().to_owned(), value);
        }
        records.push(TableRecord {
            id: row.try_get(0)?,
            fields,
        });
    }
    let end = page.offset.saturating_add(count_u32(records.len() as i64));
    let cursor = (!records.is_empty() && end < total).then(|| encode_cursor(end));
    let mut conn = pool.acquire().await?;
    Ok(QueryResponse {
        records,
        total,
        titles: links.titles(&mut conn, schema).await?,
        cursor,
        warning: None,
        search_snippets: None,
    })
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use serde_json::json;

    use super::*;
    use crate::query::{filter, testing::schema};

    fn page(
        s: &Schema,
        fields: &[&str],
        sort: &[(&str, SortDir)],
        limit: u32,
        offset: u32,
    ) -> Page {
        Page {
            sort: sort
                .iter()
                .map(|(id, dir)| (SortKey::Field(Box::new(s.field(id).unwrap().clone())), *dir))
                .collect(),
            fields: fields
                .iter()
                .map(|id| s.field(id).unwrap().clone())
                .collect(),
            builtins: Vec::new(),
            limit,
            offset,
        }
    }

    #[test]
    fn a_plain_page_orders_by_position() {
        let s = schema();
        let p = page(
            &s,
            &[
                "fld_name", "fld_amt", "fld_iss", "fld_done", "fld_cli", "fld_con",
            ],
            &[],
            100,
            0,
        );
        let scope = Scope {
            filter: None,
            search: None,
        };
        assert_snapshot!(page_sql(&p, &scope, &s, "usr_me0001").to_string(), @r#"
        SELECT t._id, t."name", t."amount"::float8, to_char(t."issued", 'YYYY-MM-DD'), t."done", t."client", ARRAY(SELECT j._to FROM "studio_ops"."invoices__contacts" AS j WHERE j._from = t._id ORDER BY j._order, j._to) FROM "studio_ops"."invoices" AS t ORDER BY t._order, t._id LIMIT $1 OFFSET $2
        $1 = Int(100)
        $2 = Int(0)
        "#);
    }

    #[test]
    fn filters_search_and_sorts_compose() {
        let s = schema();
        let p = page(
            &s,
            &["fld_name"],
            &[
                ("fld_stat", SortDir::Desc),
                ("fld_cli", SortDir::Asc),
                ("fld_own", SortDir::Asc),
                ("fld_name", SortDir::Asc),
            ],
            50,
            100,
        );
        let scope = Scope {
            filter: Some(filter::parse(&json!({ "fld_done": true }), &s.fields, "where").unwrap()),
            search: Some("50%".into()),
        };
        assert_snapshot!(page_sql(&p, &scope, &s, "usr_me0001").to_string(), @r#"
        SELECT t._id, t."name" FROM "studio_ops"."invoices" AS t WHERE t."done" = $1 AND (t."name" ILIKE $2 OR t."notes" ILIKE $2 OR t."amount"::text ILIKE $2 OR t."status" ILIKE $2 OR (to_char(t."issued", 'YYYY-MM-DD') ILIKE $2 OR to_char(t."issued", 'DD Mon YYYY') ILIKE $2 OR to_char(t."issued", 'Mon DD, YYYY') ILIKE $2) OR EXISTS (SELECT 1 FROM tabula.users u WHERE u.id = t."owner" AND (u.name ILIKE $2 OR u.email ILIKE $2)) OR EXISTS (SELECT 1 FROM "studio_ops"."clients" AS x WHERE x._id = t."client" AND x."name" ILIKE $2) OR EXISTS (SELECT 1 FROM "studio_ops"."invoices__contacts" AS j JOIN "studio_ops"."clients" AS x ON x._id = j._to WHERE j._from = t._id AND x."name" ILIKE $2) OR array_to_string(t."tags", ' ') ILIKE $2) ORDER BY array_position($3::text[], t."status") DESC NULLS LAST, t."status" DESC NULLS LAST, (SELECT x."name" FROM "studio_ops"."clients" AS x WHERE x._id = t."client") ASC NULLS LAST, t."client" ASC NULLS LAST, (SELECT u.name FROM tabula.users u WHERE u.id = t."owner") ASC NULLS LAST, t."owner" ASC NULLS LAST, NULLIF(t."name", '') ASC NULLS LAST, t._order, t._id LIMIT $4 OFFSET $5
        $1 = Bool(true)
        $2 = Text("%50\\%%")
        $3 = TextArray(["Draft", "Sent", "Paid"])
        $4 = Int(50)
        $5 = Int(100)
        "#);
        assert_snapshot!(count_sql(&scope, &s, "usr_me0001").to_string(), @r#"
        SELECT count(*) FROM "studio_ops"."invoices" AS t WHERE t."done" = $1 AND (t."name" ILIKE $2 OR t."notes" ILIKE $2 OR t."amount"::text ILIKE $2 OR t."status" ILIKE $2 OR (to_char(t."issued", 'YYYY-MM-DD') ILIKE $2 OR to_char(t."issued", 'DD Mon YYYY') ILIKE $2 OR to_char(t."issued", 'Mon DD, YYYY') ILIKE $2) OR EXISTS (SELECT 1 FROM tabula.users u WHERE u.id = t."owner" AND (u.name ILIKE $2 OR u.email ILIKE $2)) OR EXISTS (SELECT 1 FROM "studio_ops"."clients" AS x WHERE x._id = t."client" AND x."name" ILIKE $2) OR EXISTS (SELECT 1 FROM "studio_ops"."invoices__contacts" AS j JOIN "studio_ops"."clients" AS x ON x._id = j._to WHERE j._from = t._id AND x."name" ILIKE $2) OR array_to_string(t."tags", ' ') ILIKE $2)
        $1 = Bool(true)
        $2 = Text("%50\\%%")
        "#);
    }

    #[test]
    fn built_ins_return_filter_and_sort() {
        let s = schema();
        let req: QueryRequest = serde_json::from_value(json!({
            "fields": ["fld_name", "@createdBy", "@createdAt", "@CREATEDAT"],
            "sort": [{ "field": "@createdAt", "dir": "desc" }],
            "where": { "and": [
                { "@createdAt": { "onOrAfter": "2026-11-12" } },
                { "@createdAt": { "after": "2026-11-12T08:00:00Z" } },
                { "@createdBy": "me" },
                { "@createdBy": { "is": "tok_abc" } },
                { "@createdBy": { "in": ["usr_x", "tok_abc"] } },
                { "@createdBy": { "isNot": "usr_x" } },
                { "@createdBy": { "empty": false } },
            ] },
        }))
        .unwrap();
        let p = Page::parse(&req, &s).unwrap();
        assert_eq!(p.builtins, [Builtin::CreatedBy, Builtin::CreatedAt]);
        let scope = Scope::parse(req.filter.as_ref(), None, &s).unwrap();
        assert_snapshot!(page_sql(&p, &scope, &s, "usr_me0001").to_string(), @r#"
        SELECT t._id, t."name", t._created_by, to_char(t._created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') FROM "studio_ops"."invoices" AS t WHERE ((t._created_at AT TIME ZONE 'UTC')::date >= $1::date AND t._created_at > $2::timestamptz AND t._created_by = $3 AND t._created_token = $4 AND (t._created_by = ANY($5) OR t._created_token = ANY($6)) AND t._created_by IS DISTINCT FROM $7 AND t._created_by IS NOT NULL) ORDER BY t._created_at DESC NULLS LAST, t._order, t._id LIMIT $8 OFFSET $9
        $1 = Text("2026-11-12")
        $2 = Text("2026-11-12T08:00:00Z")
        $3 = Text("usr_me0001")
        $4 = Text("tok_abc")
        $5 = TextArray(["usr_x"])
        $6 = TextArray(["tok_abc"])
        $7 = Text("usr_x")
        $8 = Int(100)
        $9 = Int(0)
        "#);
    }

    #[test]
    fn built_in_mistakes_name_the_part() {
        let s = schema();
        let parse = |v: Value| {
            let req: QueryRequest = serde_json::from_value(v).unwrap();
            Page::parse(&req, &s)
                .and_then(|_| Scope::parse(req.filter.as_ref(), None, &s).map(|_| ()))
                .unwrap_err()
        };
        let e = parse(json!({ "fields": ["@createdOn"] }));
        assert_eq!(e.path.as_deref(), Some("fields[0]"));
        assert!(
            e.message.contains("@createdAt and @createdBy"),
            "{}",
            e.message
        );
        let e = parse(json!({ "sort": [{ "field": "@createdBy", "dir": "asc" }] }));
        assert_eq!(e.path.as_deref(), Some("sort[0].field"));
        let e = parse(json!({ "where": { "@createdAt": { "after": "2026-11-12T08:00" } } }));
        assert_eq!(e.path.as_deref(), Some("where.@createdAt.after"));
        let e = parse(json!({ "where": { "@createdAt": { "empty": true } } }));
        assert_eq!(e.message, "@createdAt can't use 'empty'");
        let e = parse(json!({ "where": { "@createdBy": { "contains": "a" } } }));
        assert_eq!(e.message, "@createdBy can't use 'contains'");
    }

    #[test]
    fn cursors_round_trip() {
        assert_eq!(decode_cursor(&encode_cursor(300)).unwrap(), 300);
        assert!(decode_cursor("nope").is_err());
    }
}
