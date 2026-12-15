//! What every read shares: the filter and the search box.

use serde_json::Value;

use crate::{
    ddl::{field::is_junction, ident},
    error::ApiResult,
    meta::{Field, FieldType},
    query::{
        Schema,
        columns::{self, col, text_expr},
        filter::{self, Filter, like_pattern},
        sql::{Arg, Sql},
    },
};

pub struct Scope {
    pub filter: Option<Filter>,
    /// Trimmed; None when blank.
    pub search: Option<String>,
}

impl Scope {
    pub fn parse(
        filter: Option<&Value>,
        search: Option<&str>,
        schema: &Schema,
    ) -> ApiResult<Scope> {
        let filter = match filter {
            None | Some(Value::Null) => None,
            Some(w) => Some(filter::parse(w, &schema.fields, "where")?),
        };
        let search = search
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Ok(Scope { filter, search })
    }

    /// Appends ` WHERE …`, or nothing when there is no filter or search.
    pub fn where_sql(&self, schema: &Schema, me: &str, sql: &mut Sql) {
        let mut keyword = " WHERE ";
        if let Some(f) = &self.filter {
            sql.push(keyword);
            filter::compile(f, schema, me, sql);
            keyword = " AND ";
        }
        if let Some(text) = &self.search {
            sql.push(keyword);
            search_sql(schema, text, sql);
        }
    }
}

/// A case-insensitive match on any field but checkboxes: numbers as typed,
/// dates as ISO and as the grid shows them, people by name or email, and
/// links by the linked records' titles.
fn search_sql(schema: &Schema, text: &str, sql: &mut Sql) {
    let p = sql.bind(Arg::Text(like_pattern(text)));
    let parts: Vec<String> = schema
        .fields
        .iter()
        .filter(|f| !f.broken)
        .filter_map(|f| field_match(schema, f, &p))
        .collect();
    if parts.is_empty() {
        return sql.push("FALSE");
    }
    sql.push(&format!("({})", parts.join(" OR ")));
}

/// `f` ILIKE the pattern bound as `p`, or None when nothing could match.
fn field_match(schema: &Schema, f: &Field, p: &str) -> Option<String> {
    let c = col(f);
    Some(match f.field_type {
        FieldType::Number | FieldType::Currency => format!("{c}::text ILIKE {p}"),
        FieldType::Date => format!(
            "(to_char({c}, 'YYYY-MM-DD') ILIKE {p} OR to_char({c}, 'DD Mon YYYY') ILIKE {p} OR to_char({c}, 'Mon DD, YYYY') ILIKE {p})"
        ),
        FieldType::DateTime => {
            let local = format!("{c} AT TIME ZONE {}", f.options.zone_sql());
            format!(
                "(to_char({local}, 'YYYY-MM-DD HH24:MI') ILIKE {p} OR to_char({local}, 'DD Mon YYYY') ILIKE {p} OR to_char({local}, 'Mon DD, YYYY') ILIKE {p})"
            )
        }
        FieldType::User => format!(
            "EXISTS (SELECT 1 FROM tabula.users u WHERE u.id = {c} AND (u.name ILIKE {p} OR u.email ILIKE {p}))"
        ),
        FieldType::Link => {
            let (target, primary) = schema
                .target(f)
                .and_then(|t| t.primary.as_ref().map(|pr| (t, pr)))?;
            let title = text_expr(&format!("x.{}", ident(&primary.db_name)), primary);
            if is_junction(f) {
                format!(
                    "EXISTS (SELECT 1 FROM {} AS j JOIN {} AS x ON x._id = j._to WHERE j._from = t._id AND {title} ILIKE {p})",
                    schema.table.relation(&f.db_name),
                    target.table.qualified()
                )
            } else {
                format!(
                    "EXISTS (SELECT 1 FROM {} AS x WHERE x._id = {c} AND {title} ILIKE {p})",
                    target.table.qualified()
                )
            }
        }
        FieldType::Checkbox => return None,
        FieldType::MultiSelect => format!("array_to_string({c}, ' ') ILIKE {p}"),
        FieldType::Attachment => format!("{} ILIKE {p}", columns::file_names(f)),
        _ => format!("{c} ILIKE {p}"),
    })
}
