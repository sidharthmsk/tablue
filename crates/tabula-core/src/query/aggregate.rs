//! Footer totals: `POST /api/tables/:id/records/aggregate`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row, postgres::PgRow};
use ts_rs::TS;

use crate::{
    error::{ApiError, ApiResult},
    meta::{AggFn, Field, FieldType},
    query::{
        Schema,
        columns::{col, empty_sql, number, utc_text},
        filter::Where,
        scope::Scope,
        sql::Sql,
    },
};

const MAX_ITEMS: usize = 100;

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AggregateRequest {
    #[serde(default, rename = "where")]
    #[ts(as = "Option<Where>", optional)]
    pub filter: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub search: Option<String>,
    pub items: Vec<AggregateItem>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct AggregateItem {
    pub field: String,
    #[serde(rename = "fn")]
    pub func: AggFn,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct AggregateResponse {
    /// One per item, in order.
    #[ts(type = "Array<number | string | null>")]
    pub values: Vec<Value>,
}

fn total_expr(schema: &Schema, f: &Field, func: AggFn) -> String {
    let c = col(f);
    match func {
        AggFn::Count => "count(*)".to_owned(),
        AggFn::Empty => format!("count(*) FILTER (WHERE {})", empty_sql(schema, f)),
        AggFn::Filled => format!("count(*) FILTER (WHERE NOT ({}))", empty_sql(schema, f)),
        AggFn::Min | AggFn::Max if f.field_type == FieldType::Date => {
            format!("to_char({}({c}), 'YYYY-MM-DD')", func.as_str())
        }
        AggFn::Min | AggFn::Max if f.field_type == FieldType::DateTime => {
            utc_text(&format!("{}({c})", func.as_str()))
        }
        AggFn::Sum | AggFn::Avg | AggFn::Min | AggFn::Max => {
            format!("{}({c})::float8", func.as_str())
        }
    }
}

fn decode_total(f: &Field, func: AggFn, row: &PgRow, i: usize) -> sqlx::Result<Value> {
    Ok(match func {
        AggFn::Count | AggFn::Empty | AggFn::Filled => row.try_get::<i64, _>(i)?.into(),
        AggFn::Min | AggFn::Max if f.field_type.is_date() => row
            .try_get::<Option<String>, _>(i)?
            .map_or(Value::Null, Value::String),
        _ => number(row.try_get(i)?),
    })
}

pub fn aggregate_sql(items: &[(Field, AggFn)], scope: &Scope, schema: &Schema, me: &str) -> Sql {
    let exprs: Vec<String> = items
        .iter()
        .map(|(f, func)| total_expr(schema, f, *func))
        .collect();
    let mut sql = Sql::default();
    sql.push(&format!(
        "SELECT {} FROM {} AS t",
        exprs.join(", "),
        schema.table.qualified()
    ));
    scope.where_sql(schema, me, &mut sql);
    sql
}

pub async fn run(
    pool: &PgPool,
    schema: &Schema,
    req: &AggregateRequest,
    me: &str,
) -> ApiResult<AggregateResponse> {
    let scope = Scope::parse(req.filter.as_ref(), req.search.as_deref(), schema)?;
    if req.items.len() > MAX_ITEMS {
        return Err(ApiError::invalid_request("Ask for at most 100 totals at once").at("items"));
    }
    let mut items = Vec::with_capacity(req.items.len());
    for (i, item) in req.items.iter().enumerate() {
        let f = schema.resolve(&item.field, &format!("items[{i}].field"))?;
        if !item.func.allowed(f) {
            return Err(ApiError::invalid_query(
                format!("items[{i}].fn"),
                format!("{} can't use '{}'", f.name, item.func.as_str()),
            ));
        }
        items.push((f.clone(), item.func));
    }
    if items.is_empty() {
        return Ok(AggregateResponse { values: Vec::new() });
    }
    let row = aggregate_sql(&items, &scope, schema, me)
        .fetch_one(pool)
        .await?;
    let values = items
        .iter()
        .enumerate()
        .map(|(i, (f, func))| decode_total(f, *func, &row, i))
        .collect::<sqlx::Result<_>>()?;
    Ok(AggregateResponse { values })
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use serde_json::json;

    use super::*;
    use crate::query::{filter, testing::schema};

    #[test]
    fn totals_share_one_scan() {
        let s = schema();
        let items: Vec<(Field, AggFn)> = [
            ("fld_amt", AggFn::Sum),
            ("fld_amt", AggFn::Avg),
            ("fld_iss", AggFn::Max),
            ("fld_stat", AggFn::Empty),
            ("fld_con", AggFn::Filled),
            ("fld_name", AggFn::Count),
        ]
        .iter()
        .map(|(id, func)| (s.field(id).unwrap().clone(), *func))
        .collect();
        let scope = Scope {
            filter: Some(filter::parse(&json!({ "fld_done": true }), &s.fields, "where").unwrap()),
            search: None,
        };
        assert_snapshot!(aggregate_sql(&items, &scope, &s, "usr_me0001").to_string(), @r#"
        SELECT sum(t."amount")::float8, avg(t."amount")::float8, to_char(max(t."issued"), 'YYYY-MM-DD'), count(*) FILTER (WHERE t."status" IS NULL), count(*) FILTER (WHERE NOT (NOT EXISTS (SELECT 1 FROM "studio_ops"."invoices__contacts" AS j WHERE j._from = t._id))), count(*) FROM "studio_ops"."invoices" AS t WHERE t."done" = $1
        $1 = Bool(true)
        "#);
    }
}
