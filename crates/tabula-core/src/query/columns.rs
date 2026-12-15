//! How each field type reads, sorts, groups and counts as empty in SQL.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};

use crate::{
    ddl::{field::is_junction, ident},
    error::{ApiError, ApiResult},
    meta::{Field, FieldType},
    query::{
        Schema,
        sql::{Arg, Sql},
    },
};

/// `t."column"`
pub fn col(f: &Field) -> String {
    format!("t.{}", ident(&f.db_name))
}

pub fn is_text_like(t: FieldType) -> bool {
    matches!(
        t,
        FieldType::Text
            | FieldType::LongText
            | FieldType::Email
            | FieldType::Phone
            | FieldType::Url
    )
}

/// What a record query selects for `f`; [`decode`] reads it back.
pub fn select_expr(schema: &Schema, f: &Field) -> String {
    match f.field_type {
        FieldType::Number | FieldType::Currency => format!("{}::float8", col(f)),
        FieldType::Date => format!("to_char({}, 'YYYY-MM-DD')", col(f)),
        FieldType::DateTime => utc_text(&col(f)),
        // The cast keeps the SQL apart from a text column's of the same name:
        // after a conversion, a cached plan can't change its result type.
        FieldType::MultiSelect => format!("{}::text[]", col(f)),
        FieldType::Link if is_junction(f) => format!(
            "ARRAY(SELECT j._to FROM {} AS j WHERE j._from = t._id ORDER BY j._order, j._to)",
            schema.table.relation(&f.db_name)
        ),
        FieldType::Attachment => format!(
            "(SELECT jsonb_agg(jsonb_strip_nulls(jsonb_build_object('id', f.id, 'name', f.name, 'size', f.size, 'type', f.content_type, 'textState', f.text_state, 'thumbUrl', CASE WHEN f.thumb_key IS NULL THEN null ELSE '/api/files/' || f.id || '/thumb' END)) ORDER BY a.n) FROM jsonb_array_elements_text({}) WITH ORDINALITY AS a(id, n) JOIN tabula.files f ON f.id = a.id)",
            col(f)
        ),
        _ => col(f),
    }
}

/// An instant as the API writes it: UTC, to the second, like
/// 2025-09-01T09:30:00Z.
pub fn utc_text(expr: &str) -> String {
    format!("to_char({expr} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')")
}

/// A date and time field's value as the day it falls on in its zone.
pub fn local_day(f: &Field) -> String {
    format!("({} AT TIME ZONE {})::date", col(f), f.options.zone_sql())
}

/// An attachment cell's file names, comma-separated, or NULL.
pub fn file_names(f: &Field) -> String {
    format!(
        "(SELECT string_agg(f.name, ', ' ORDER BY a.n) FROM jsonb_array_elements_text({}) WITH ORDINALITY AS a(id, n) JOIN tabula.files f ON f.id = a.id)",
        col(f)
    )
}

/// A number as API JSON. NaN and infinity, which psql can store, become null.
pub fn number(v: Option<f64>) -> Value {
    v.and_then(serde_json::Number::from_f64)
        .map_or(Value::Null, Value::Number)
}

/// Reads column `i` of `row`, selected with [`select_expr`], as API JSON.
pub fn decode(f: &Field, row: &PgRow, i: usize) -> sqlx::Result<Value> {
    Ok(match f.field_type {
        FieldType::Number | FieldType::Currency => number(row.try_get(i)?),
        FieldType::Checkbox => Value::Bool(row.try_get::<Option<bool>, _>(i)?.unwrap_or(false)),
        FieldType::Link if is_junction(f) => {
            let ids: Vec<String> = row.try_get(i)?;
            if ids.is_empty() {
                Value::Null
            } else {
                ids.into()
            }
        }
        FieldType::MultiSelect => row
            .try_get::<Option<Vec<String>>, _>(i)?
            .filter(|names| !names.is_empty())
            .map_or(Value::Null, Into::into),
        FieldType::Attachment => row.try_get::<Option<Value>, _>(i)?.unwrap_or(Value::Null),
        FieldType::Link => row
            .try_get::<Option<String>, _>(i)?
            .map_or(Value::Null, |id| Value::Array(vec![id.into()])),
        _ => row
            .try_get::<Option<String>, _>(i)?
            .map_or(Value::Null, Value::String),
    })
}

/// Links to many records and attachments have no single value to sort or
/// group by.
pub fn check_sortable(f: &Field, path: &str) -> ApiResult<()> {
    if f.field_type == FieldType::Attachment {
        return Err(ApiError::invalid_query(
            path,
            format!("{} holds files, so it can't be sorted or grouped", f.name),
        ));
    }
    if is_junction(f) {
        return Err(ApiError::invalid_query(
            path,
            format!(
                "{} links to many records, so it can't be sorted or grouped",
                f.name
            ),
        ));
    }
    Ok(())
}

/// What ORDER BY uses for `f`, most significant first. Groups sort the same
/// way, so a grouped grid's rows line up with its group headers. Only call
/// this for fields that pass [`check_sortable`].
pub fn sort_exprs(schema: &Schema, f: &Field, sql: &mut Sql) -> Vec<String> {
    let c = col(f);
    match f.field_type {
        t if is_text_like(t) => vec![format!("NULLIF({c}, '')")],
        FieldType::SingleSelect => {
            let names = f
                .options
                .choices
                .iter()
                .flatten()
                .map(|ch| ch.name.clone())
                .collect();
            let p = sql.bind(Arg::TextArray(names));
            vec![format!("array_position({p}::text[], {c})"), c]
        }
        // By the first option, in option order; then by the rest.
        FieldType::MultiSelect => {
            let p = sql.bind(Arg::TextArray(choice_names(f)));
            vec![
                format!("array_position({p}::text[], {c}[1])"),
                format!("cardinality({c})"),
                format!("{c}::text"),
            ]
        }
        FieldType::User => vec![
            format!("(SELECT u.name FROM tabula.users u WHERE u.id = {c})"),
            c,
        ],
        FieldType::Link => vec![title_subquery(schema, f), c],
        _ => vec![c],
    }
}

fn choice_names(f: &Field) -> Vec<String> {
    f.options
        .choices
        .iter()
        .flatten()
        .map(|ch| ch.name.clone())
        .collect()
}

/// The linked record's primary value, for sorting single links.
fn title_subquery(schema: &Schema, f: &Field) -> String {
    match schema
        .target(f)
        .and_then(|t| t.primary.as_ref().map(|p| (t, p)))
    {
        Some((t, p)) => format!(
            "(SELECT x.{} FROM {} AS x WHERE x._id = {})",
            ident(&p.db_name),
            t.table.qualified(),
            col(f)
        ),
        None => "NULL::text".to_owned(),
    }
}

/// What GROUP BY uses: blank text groups with empty.
pub fn group_expr(f: &Field) -> String {
    if f.field_type == FieldType::DateTime {
        // Records group by the day, in the field's zone.
        local_day(f)
    } else if f.field_type == FieldType::MultiSelect {
        // A record goes under its first option.
        format!("{}[1]", col(f))
    } else if is_text_like(f.field_type) {
        format!("NULLIF({}, '')", col(f))
    } else {
        col(f)
    }
}

/// What a groups query selects for each group; [`decode`] reads it back.
pub fn group_select(schema: &Schema, f: &Field) -> String {
    if f.field_type == FieldType::DateTime {
        format!("to_char({}, 'YYYY-MM-DD')", group_expr(f))
    } else if f.field_type == FieldType::MultiSelect {
        // The first option as a one-item list, so it decodes like the field.
        let first = group_expr(f);
        format!("CASE WHEN {first} IS NULL THEN NULL ELSE ARRAY[{first}] END::text[]")
    } else if is_text_like(f.field_type) {
        group_expr(f)
    } else {
        select_expr(schema, f)
    }
}

/// True when `f` is empty on the row: null, blank text, unchecked, or no
/// links. Not parenthesized; callers wrap it.
pub fn empty_sql(schema: &Schema, f: &Field) -> String {
    let c = col(f);
    match f.field_type {
        t if is_text_like(t) => format!("{c} IS NULL OR {c} = ''"),
        FieldType::Checkbox => format!("NOT {c}"),
        FieldType::MultiSelect => format!("coalesce(cardinality({c}), 0) = 0"),
        FieldType::Link if is_junction(f) => format!(
            "NOT EXISTS (SELECT 1 FROM {} AS j WHERE j._from = t._id)",
            schema.table.relation(&f.db_name)
        ),
        FieldType::Attachment => format!("{c} IS NULL OR jsonb_array_length({c}) = 0"),
        _ => format!("{c} IS NULL"),
    }
}

/// A primary value as text, for titles.
pub fn text_expr(expr: &str, f: &Field) -> String {
    match f.field_type {
        FieldType::Number | FieldType::Currency => format!("{expr}::text"),
        FieldType::Date => format!("to_char({expr}, 'YYYY-MM-DD')"),
        FieldType::DateTime => format!(
            "to_char({expr} AT TIME ZONE {}, 'YYYY-MM-DD HH24:MI')",
            f.options.zone_sql()
        ),
        _ => expr.to_owned(),
    }
}

/// Linked record IDs seen in a result, by target table, so their titles can
/// be loaded in one query per target.
#[derive(Default)]
pub struct Links(BTreeMap<String, BTreeSet<String>>);

impl Links {
    pub fn add(&mut self, f: &Field, value: &Value) {
        let (FieldType::Link, Some(target), Value::Array(ids)) =
            (f.field_type, &f.options.link_table_id, value)
        else {
            return;
        };
        self.0
            .entry(target.clone())
            .or_default()
            .extend(ids.iter().filter_map(|v| v.as_str().map(str::to_owned)));
    }

    pub async fn titles(
        self,
        conn: &mut PgConnection,
        schema: &Schema,
    ) -> sqlx::Result<BTreeMap<String, Option<String>>> {
        let mut out = BTreeMap::new();
        for (target_id, ids) in self.0 {
            let ids: Vec<String> = ids.into_iter().collect();
            let target = schema
                .targets
                .get(&target_id)
                .and_then(|t| t.primary.as_ref().map(|p| (t, p)));
            let Some((target, primary)) = target else {
                out.extend(ids.into_iter().map(|id| (id, None)));
                continue;
            };
            let mut sql = Sql::default();
            let p = sql.bind(Arg::TextArray(ids));
            sql.push(&format!(
                "SELECT x._id, {} FROM {} AS x WHERE x._id = ANY({p})",
                text_expr(&format!("x.{}", ident(&primary.db_name)), primary),
                target.table.qualified()
            ));
            for row in sql.fetch_all(&mut *conn).await? {
                out.insert(row.try_get(0)?, row.try_get(1)?);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;
    use crate::query::testing::schema;

    #[test]
    fn each_type_reads_back_as_api_json() {
        let s = schema();
        let lines: Vec<String> = s.fields.iter().map(|f| select_expr(&s, f)).collect();
        assert_snapshot!(lines.join("\n"), @r#"
        t."name"
        t."notes"
        t."amount"::float8
        t."status"
        to_char(t."issued", 'YYYY-MM-DD')
        t."done"
        t."owner"
        t."client"
        ARRAY(SELECT j._to FROM "studio_ops"."invoices__contacts" AS j WHERE j._from = t._id ORDER BY j._order, j._to)
        t."tags"::text[]
        "#);
    }

    #[test]
    fn empty_means_null_blank_unchecked_or_unlinked() {
        let s = schema();
        let lines: Vec<String> = s.fields.iter().map(|f| empty_sql(&s, f)).collect();
        assert_snapshot!(lines.join("\n"), @r#"
        t."name" IS NULL OR t."name" = ''
        t."notes" IS NULL OR t."notes" = ''
        t."amount" IS NULL
        t."status" IS NULL
        t."issued" IS NULL
        NOT t."done"
        t."owner" IS NULL
        t."client" IS NULL
        NOT EXISTS (SELECT 1 FROM "studio_ops"."invoices__contacts" AS j WHERE j._from = t._id)
        coalesce(cardinality(t."tags"), 0) = 0
        "#);
    }

    #[test]
    fn sorts_follow_choice_order_and_titles() {
        let s = schema();
        let mut sql = Sql::default();
        let lines: Vec<String> = ["fld_name", "fld_stat", "fld_own", "fld_cli", "fld_amt"]
            .iter()
            .map(|id| sort_exprs(&s, s.field(id).unwrap(), &mut sql).join(", "))
            .collect();
        assert_snapshot!(format!("{}\n{sql}", lines.join("\n")), @r#"
        NULLIF(t."name", '')
        array_position($1::text[], t."status"), t."status"
        (SELECT u.name FROM tabula.users u WHERE u.id = t."owner"), t."owner"
        (SELECT x."name" FROM "studio_ops"."clients" AS x WHERE x._id = t."client"), t."client"
        t."amount"

        $1 = TextArray(["Draft", "Sent", "Paid"])
        "#);
    }

    #[test]
    fn links_to_many_records_cant_sort() {
        let s = schema();
        let err = check_sortable(s.field("fld_con").unwrap(), "sort[0].field").unwrap_err();
        assert_eq!(err.code, "invalid_query");
        assert_eq!(err.path.as_deref(), Some("sort[0].field"));
        assert!(check_sortable(s.field("fld_cli").unwrap(), "sort[0].field").is_ok());
    }
}
