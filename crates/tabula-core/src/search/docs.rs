//! A record as a search document: its title, each field as display text,
//! and extra text that matches but isn't shown (other date formats, emails).

use std::collections::BTreeMap;

use sqlx::{AssertSqlSafe, PgPool};

use crate::{
    ddl::{field::is_junction, ident},
    meta::{Field, FieldType},
    query::{
        Schema,
        columns::{self, col, text_expr},
        sql::{Arg, Sql},
    },
};

/// Long text is cut to this many characters per field.
const MAX_CELL: usize = 2_000;

/// Which records to read.
pub enum Which {
    /// These IDs.
    Ids(Vec<String>),
    /// The next `limit` records after `after`, by `_id`.
    Page { after: Option<String>, limit: i64 },
}

/// `SELECT id, title, cells, extra FROM … AS t …` for `schema`'s table.
/// `cells` is a JSON object of field ID → text, without empty fields.
pub fn select(schema: &Schema, which: Which, sql: &mut Sql) {
    let fields: Vec<&Field> = schema
        .fields
        .iter()
        .filter(|f| !f.broken && f.field_type != FieldType::Checkbox)
        .collect();
    let title = schema
        .fields
        .iter()
        .find(|f| f.primary && !f.broken)
        .map_or("''".to_owned(), |p| {
            format!("coalesce({}, '')", text_expr(&col(p), p))
        });
    let keys: Vec<String> = fields
        .iter()
        .map(|f| format!("'{}'", f.id.replace('\'', "''")))
        .collect();
    let values: Vec<String> = fields.iter().map(|f| cell_expr(schema, f)).collect();
    let cells = if fields.is_empty() {
        "'{}'::jsonb".to_owned()
    } else {
        format!(
            "jsonb_strip_nulls(jsonb_object(ARRAY[{}]::text[], ARRAY[{}]::text[]))",
            keys.join(", "),
            values.join(", ")
        )
    };
    let extra: Vec<String> = fields.iter().filter_map(|f| extra_expr(f)).collect();
    let extra = if extra.is_empty() {
        "''".to_owned()
    } else {
        format!("concat_ws(' ', {})", extra.join(", "))
    };
    sql.push(&format!(
        "SELECT t._id, {title}, {cells}, {extra} FROM {} AS t",
        schema.table.qualified()
    ));
    match which {
        Which::Ids(ids) => {
            let p = sql.bind(Arg::TextArray(ids));
            sql.push(&format!(" WHERE t._id = ANY({p})"));
        }
        Which::Page { after, limit } => {
            if let Some(after) = after {
                let p = sql.bind(Arg::Text(after));
                sql.push(&format!(" WHERE t._id > {p}"));
            }
            let p = sql.bind(Arg::Int(limit));
            sql.push(&format!(" ORDER BY t._id LIMIT {p}"));
        }
    }
}

/// `f` as the text the grid shows, or NULL when empty.
fn cell_expr(schema: &Schema, f: &Field) -> String {
    let c = col(f);
    match f.field_type {
        FieldType::Number | FieldType::Currency => format!("{c}::text"),
        FieldType::Date => format!("to_char({c}, 'YYYY-MM-DD')"),
        FieldType::DateTime => text_expr(&c, f),
        FieldType::User => {
            format!("(SELECT u.name FROM tabula.users u WHERE u.id = {c})")
        }
        FieldType::Link => {
            let Some((target, primary)) = schema
                .target(f)
                .and_then(|t| t.primary.as_ref().map(|p| (t, p)))
            else {
                return "NULL".to_owned();
            };
            let title = text_expr(&format!("x.{}", ident(&primary.db_name)), primary);
            if is_junction(f) {
                format!(
                    "(SELECT string_agg({title}, ', ' ORDER BY j._order, j._to) FROM {} AS j JOIN {} AS x ON x._id = j._to WHERE j._from = t._id)",
                    schema.table.relation(&f.db_name),
                    target.table.qualified()
                )
            } else {
                format!(
                    "(SELECT {title} FROM {} AS x WHERE x._id = {c})",
                    target.table.qualified()
                )
            }
        }
        FieldType::MultiSelect => {
            format!("nullif(left(array_to_string({c}, ', '), {MAX_CELL}), '')")
        }
        FieldType::Attachment => format!("left({}, {MAX_CELL})", columns::file_names(f)),
        _ => format!("nullif(left({c}, {MAX_CELL}), '')"),
    }
}

/// Text that should match `f` but isn't shown: dates as the grid writes
/// them, and people's emails.
fn extra_expr(f: &Field) -> Option<String> {
    let c = col(f);
    match f.field_type {
        FieldType::Date => Some(format!(
            "to_char({c}, 'DD Mon YYYY'), to_char({c}, 'Mon DD, YYYY')"
        )),
        FieldType::DateTime => {
            let local = format!("{c} AT TIME ZONE {}", f.options.zone_sql());
            Some(format!(
                "to_char({local}, 'DD Mon YYYY'), to_char({local}, 'Mon DD, YYYY')"
            ))
        }
        FieldType::User => Some(format!(
            "(SELECT u.email FROM tabula.users u WHERE u.id = {c})"
        )),
        FieldType::Attachment => Some(format!(
            "(SELECT string_agg(afile.text, ' ' ORDER BY a.n) FROM jsonb_array_elements_text({c}) WITH ORDINALITY AS a(id, n) JOIN tabula.files afile ON afile.id = a.id WHERE afile.text IS NOT NULL)"
        )),
        _ => None,
    }
}

/// Extracted text for records' attachment fields, joined across fields.
pub async fn file_texts(
    pool: &PgPool,
    schema: &Schema,
    ids: &[String],
) -> sqlx::Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    for f in schema
        .fields
        .iter()
        .filter(|f| !f.broken && f.field_type == FieldType::Attachment)
    {
        let rows: Vec<(String, String)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT t._id, string_agg(afile.text, ' ' ORDER BY a.n)
             FROM {} AS t
             CROSS JOIN LATERAL jsonb_array_elements_text({}) WITH ORDINALITY AS a(id, n)
             JOIN tabula.files afile ON afile.id = a.id
             WHERE t._id = ANY($1) AND afile.text IS NOT NULL
             GROUP BY t._id",
            schema.table.qualified(),
            col(f)
        )))
        .bind(ids)
        .fetch_all(pool)
        .await?;
        for (id, text) in rows {
            let value = out.entry(id).or_default();
            if !value.is_empty() {
                value.push(' ');
            }
            value.push_str(&text);
        }
    }
    Ok(out)
}

/// A short, char-safe excerpt around the first case-insensitive match.
pub fn snippet(text: &str, q: &str) -> String {
    const AFTER: usize = 60;
    let chars: Vec<char> = text.chars().collect();
    let lower = text.to_lowercase();
    let needle = q.to_lowercase();
    let at = lower
        .find(&needle)
        .map_or(0, |byte| lower[..byte].chars().count())
        .min(chars.len());
    let start = if at <= 15 { 0 } else { at - 10 };
    let end = (at + q.chars().count() + AFTER).min(chars.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::testing::schema;

    #[test]
    fn a_document_reads_every_field_but_checkboxes_as_text() {
        let mut sql = Sql::default();
        select(&schema(), Which::Ids(vec!["rec_1".into()]), &mut sql);
        insta::assert_snapshot!(sql.text, @r#"SELECT t._id, coalesce(t."name", ''), jsonb_strip_nulls(jsonb_object(ARRAY['fld_name', 'fld_notes', 'fld_amt', 'fld_stat', 'fld_iss', 'fld_own', 'fld_cli', 'fld_con', 'fld_tags']::text[], ARRAY[nullif(left(t."name", 2000), ''), nullif(left(t."notes", 2000), ''), t."amount"::text, nullif(left(t."status", 2000), ''), to_char(t."issued", 'YYYY-MM-DD'), (SELECT u.name FROM tabula.users u WHERE u.id = t."owner"), (SELECT x."name" FROM "studio_ops"."clients" AS x WHERE x._id = t."client"), (SELECT string_agg(x."name", ', ' ORDER BY j._order, j._to) FROM "studio_ops"."invoices__contacts" AS j JOIN "studio_ops"."clients" AS x ON x._id = j._to WHERE j._from = t._id), nullif(left(array_to_string(t."tags", ', '), 2000), '')]::text[])), concat_ws(' ', to_char(t."issued", 'DD Mon YYYY'), to_char(t."issued", 'Mon DD, YYYY'), (SELECT u.email FROM tabula.users u WHERE u.id = t."owner")) FROM "studio_ops"."invoices" AS t WHERE t._id = ANY($1)"#);
    }

    #[test]
    fn attachment_text_is_hidden_in_extra() {
        let mut schema = schema();
        schema.fields.push(crate::meta::Field {
            id: "fld_file".into(),
            table_id: schema.table.id.clone(),
            name: "File".into(),
            db_name: "file".into(),
            field_type: FieldType::Attachment,
            options: Default::default(),
            primary: false,
            order: 9.0,
            broken: false,
        });
        let mut sql = Sql::default();
        select(&schema, Which::Ids(vec!["rec_1".into()]), &mut sql);
        assert!(sql.text.contains("afile.text"), "{}", sql.text);
        assert!(
            sql.text.contains("jsonb_array_elements_text(t.\"file\")"),
            "{}",
            sql.text
        );
    }

    #[test]
    fn snippets_crop_around_the_match() {
        assert_eq!(snippet("alpha beta gamma", "gamma"), "alpha beta gamma");
        let long = format!("{}needle{}", "a".repeat(200), "b".repeat(200));
        let short = snippet(&long, "needle");
        assert!(short.contains("needle"));
        assert!(short.starts_with('…'));
        assert!(short.ends_with('…'));
        assert!(short.chars().count() < 300);
    }

    #[test]
    fn snippets_keep_the_match_near_the_start() {
        let text = "The crimson nebula clause requires annual review.";
        let short = snippet(text, "annual review");
        assert!(short.find("annual review").unwrap() < 20, "{short}");
    }

    #[test]
    fn pages_go_by_id() {
        let mut sql = Sql::default();
        select(
            &schema(),
            Which::Page {
                after: Some("rec_9".into()),
                limit: 500,
            },
            &mut sql,
        );
        assert!(
            sql.text
                .ends_with(" WHERE t._id > $1 ORDER BY t._id LIMIT $2"),
            "{}",
            sql.text
        );
    }
}
