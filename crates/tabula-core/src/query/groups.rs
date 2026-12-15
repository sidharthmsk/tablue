//! Group headers: `POST /api/tables/:id/records/groups`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row};
use ts_rs::TS;

use crate::{
    error::{ApiError, ApiResult},
    meta::{Field, FieldType},
    query::{
        Schema,
        columns::{Links, check_sortable, decode, group_expr, group_select, sort_exprs},
        count_u32,
        filter::Where,
        scope::Scope,
        sql::{Arg, Sql},
    },
};

pub const MAX_GROUPS: usize = 1000;

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GroupsRequest {
    #[serde(default, rename = "where")]
    #[ts(as = "Option<Where>", optional)]
    pub filter: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub search: Option<String>,
    pub field: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct Group {
    #[ts(type = "string | number | boolean | Array<string> | null")]
    pub value: Value,
    pub count: u32,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct GroupsResponse {
    /// In the order a grid sorted by the field ascending shows them.
    pub groups: Vec<Group>,
    /// Titles of linked records, when grouping by a link.
    pub titles: BTreeMap<String, Option<String>>,
}

pub fn groups_sql(field: &Field, scope: &Scope, schema: &Schema, me: &str) -> Sql {
    let mut sql = Sql::default();
    sql.push(&format!(
        "SELECT {}, count(*) FROM {} AS t",
        group_select(schema, field),
        schema.table.qualified()
    ));
    scope.where_sql(schema, me, &mut sql);
    sql.push(&format!(" GROUP BY {} ORDER BY ", group_expr(field)));
    let exprs = if field.field_type == FieldType::DateTime {
        // Grouped by day, which sorts the same way the times do.
        vec![group_expr(field)]
    } else if field.field_type == FieldType::MultiSelect {
        // Only the first option is grouped on, so only it can order the groups.
        // Records sort by it first too, so each group's rows stay together.
        let mut first = sort_exprs(schema, field, &mut sql);
        first.truncate(1);
        first.push(group_expr(field));
        first
    } else {
        sort_exprs(schema, field, &mut sql)
    };
    let order: Vec<String> = exprs
        .into_iter()
        .map(|e| format!("{e} ASC NULLS LAST"))
        .collect();
    sql.push(&order.join(", "));
    let limit = sql.bind(Arg::Int(MAX_GROUPS as i64 + 1));
    sql.push(&format!(" LIMIT {limit}"));
    sql
}

pub async fn run(
    pool: &PgPool,
    schema: &Schema,
    req: &GroupsRequest,
    me: &str,
) -> ApiResult<GroupsResponse> {
    let scope = Scope::parse(req.filter.as_ref(), req.search.as_deref(), schema)?;
    let field = schema.resolve(&req.field, "field")?;
    check_sortable(field, "field")?;
    let rows = groups_sql(field, &scope, schema, me)
        .fetch_all(pool)
        .await?;
    if rows.len() > MAX_GROUPS {
        return Err(ApiError::invalid_query(
            "field",
            format!(
                "{} has more than 1,000 different values, which is too many to group by",
                field.name
            ),
        ));
    }
    let mut links = Links::default();
    let mut groups = Vec::with_capacity(rows.len());
    for row in &rows {
        let value = decode(field, row, 0)?;
        links.add(field, &value);
        groups.push(Group {
            value,
            count: count_u32(row.try_get(1)?),
        });
    }
    let mut conn = pool.acquire().await?;
    Ok(GroupsResponse {
        groups,
        titles: links.titles(&mut conn, schema).await?,
    })
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;
    use crate::query::testing::schema;

    fn sql(id: &str) -> String {
        let s = schema();
        let scope = Scope {
            filter: None,
            search: None,
        };
        groups_sql(s.field(id).unwrap(), &scope, &s, "usr_me0001").to_string()
    }

    #[test]
    fn groups_sort_like_records() {
        assert_snapshot!(sql("fld_stat"), @r#"
        SELECT t."status", count(*) FROM "studio_ops"."invoices" AS t GROUP BY t."status" ORDER BY array_position($1::text[], t."status") ASC NULLS LAST, t."status" ASC NULLS LAST LIMIT $2
        $1 = TextArray(["Draft", "Sent", "Paid"])
        $2 = Int(1001)
        "#);
        assert_snapshot!(sql("fld_name"), @r#"
        SELECT NULLIF(t."name", ''), count(*) FROM "studio_ops"."invoices" AS t GROUP BY NULLIF(t."name", '') ORDER BY NULLIF(t."name", '') ASC NULLS LAST LIMIT $1
        $1 = Int(1001)
        "#);
        assert_snapshot!(sql("fld_amt"), @r#"
        SELECT t."amount"::float8, count(*) FROM "studio_ops"."invoices" AS t GROUP BY t."amount" ORDER BY t."amount" ASC NULLS LAST LIMIT $1
        $1 = Int(1001)
        "#);
        // A multi select groups each record under its first option, in option order.
        assert_snapshot!(sql("fld_tags"), @r#"
        SELECT CASE WHEN t."tags"[1] IS NULL THEN NULL ELSE ARRAY[t."tags"[1]] END::text[], count(*) FROM "studio_ops"."invoices" AS t GROUP BY t."tags"[1] ORDER BY array_position($1::text[], t."tags"[1]) ASC NULLS LAST, t."tags"[1] ASC NULLS LAST LIMIT $2
        $1 = TextArray(["Urgent", "Travel", "Software"])
        $2 = Int(1001)
        "#);
    }
}
