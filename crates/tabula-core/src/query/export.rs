//! A view as CSV: which records and fields it shows, in its order, written
//! the way people read them rather than as IDs.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::{
    error::ApiResult,
    meta::{Field, FieldType, SortDir, View, ViewType},
    query::{
        Schema,
        columns::{check_sortable, col, select_expr, text_expr},
        records::ordered_sql_with,
        scope::Scope,
        sql::Sql,
    },
};

/// What an export of one view reads.
pub struct Export {
    /// The primary field first, then the rest in order. Grid views leave out
    /// their hidden fields; other views show every field.
    pub fields: Vec<Field>,
    /// A grid's group field first, as the grid shows it, then the view's sort.
    pub sort: Vec<(Field, SortDir)>,
    pub scope: Scope,
}

impl Export {
    /// Sort entries for fields that were deleted or can't sort any more are
    /// skipped rather than failing the whole export.
    pub fn for_view(view: &View, schema: &Schema, search: Option<&str>) -> ApiResult<Export> {
        let config = &view.config;
        let grid = view.view_type == ViewType::Grid;
        let fields =
            schema
                .fields
                .iter()
                .filter(|f| f.primary && !f.broken)
                .chain(schema.fields.iter().filter(|f| {
                    !f.primary && !f.broken && !(grid && config.hidden.contains(&f.id))
                }))
                .cloned()
                .collect();
        let sortable = |id: &str| {
            schema
                .field(id)
                .filter(|f| !f.broken && check_sortable(f, "").is_ok())
                .cloned()
        };
        let mut sort: Vec<(Field, SortDir)> = Vec::new();
        if grid && let Some(f) = config.group.as_deref().and_then(sortable) {
            sort.push((f, SortDir::Asc));
        }
        for s in &config.sort {
            if sort.iter().any(|(f, _)| f.id == s.field) {
                continue;
            }
            if let Some(f) = sortable(&s.field) {
                sort.push((f, s.dir));
            }
        }
        let scope = Scope::parse(config.filter.as_ref(), search, schema)?;
        Ok(Export {
            fields,
            sort,
            scope,
        })
    }

    /// Dates and times are read as the local time in their zone, like
    /// 2025-09-01 15:00, which spreadsheets read as a date and time.
    pub fn sql(&self, schema: &Schema, me: &str) -> Sql {
        let select = |f: &Field| match f.field_type {
            FieldType::DateTime => text_expr(&col(f), f),
            _ => select_expr(schema, f),
        };
        ordered_sql_with(&self.fields, select, &self.sort, &self.scope, schema, me)
    }
}

/// The names behind IDs: linked records' primary values and people.
pub struct Names<'a> {
    pub titles: &'a BTreeMap<String, Option<String>>,
    pub users: &'a HashMap<String, String>,
}

/// A value as a CSV cell: choice names, people's names, linked records'
/// titles, multi-select options and file names joined with ", ", dates as YYYY-MM-DD (and times as HH:MM in
/// the field's zone, read that way by [`Export::sql`]), checkboxes as true/false,
/// and numbers without grouping or currency symbols so spreadsheets read
/// them as numbers.
pub fn cell_text(f: &Field, value: &Value, names: &Names) -> String {
    match (f.field_type, value) {
        (_, Value::Null) => String::new(),
        (FieldType::Number | FieldType::Currency, Value::Number(n)) => {
            n.as_f64().map(|x| number_text(f, x)).unwrap_or_default()
        }
        (FieldType::Checkbox, Value::Bool(b)) => b.to_string(),
        (FieldType::User, Value::String(id)) => names.users.get(id).cloned().unwrap_or_default(),
        (FieldType::Link, Value::Array(ids)) => ids
            .iter()
            .filter_map(Value::as_str)
            .map(|id| {
                names
                    .titles
                    .get(id)
                    .cloned()
                    .flatten()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| "Untitled".to_owned())
            })
            .collect::<Vec<_>>()
            .join(", "),
        (FieldType::MultiSelect, Value::Array(names)) => names
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        (FieldType::Attachment, Value::Array(files)) => files
            .iter()
            .filter_map(|f| f.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(", "),
        (_, Value::String(s)) => s.clone(),
        (_, other) => other.to_string(),
    }
}

/// The field's decimal places, as the grid shows them, unless that would
/// round the stored value: then every digit.
fn number_text(f: &Field, x: f64) -> String {
    let decimals = f
        .options
        .decimals
        .unwrap_or(if f.field_type == FieldType::Currency {
            2
        } else {
            0
        });
    let fixed = format!("{x:.*}", usize::from(decimals));
    if fixed.parse::<f64>().ok() == Some(x) {
        fixed
    } else {
        x.to_string()
    }
}

/// Appends one RFC 4180 row, CRLF-terminated. Cells with a comma, quote or
/// line break are quoted, with quotes doubled.
pub fn push_row<'a>(out: &mut String, cells: impl IntoIterator<Item = &'a str>) {
    for (i, cell) in cells.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if cell.contains([',', '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&cell.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(cell);
        }
    }
    out.push_str("\r\n");
}

/// `attachment` with an ASCII fallback name and the real one per RFC 5987.
pub fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut encoded = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            encoded.push(char::from(b));
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}.csv\"; filename*=UTF-8''{encoded}.csv")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        meta::{SortItem, ViewConfig},
        query::testing::schema,
    };

    fn view(view_type: ViewType, config: ViewConfig) -> View {
        View {
            id: "viw_1".into(),
            table_id: "tbl_inv".into(),
            name: "All".into(),
            view_type,
            config,
            order: 0.0,
            icon: None,
        }
    }

    fn ids(e: &Export) -> Vec<&str> {
        e.fields.iter().map(|f| f.id.as_str()).collect()
    }

    #[test]
    fn grids_leave_out_hidden_fields_and_sort_by_group_first() {
        let s = schema();
        let config = ViewConfig {
            hidden: vec!["fld_notes".into(), "fld_con".into(), "fld_name".into()],
            group: Some("fld_stat".into()),
            sort: vec![
                SortItem {
                    field: "fld_amt".into(),
                    dir: SortDir::Desc,
                },
                SortItem {
                    field: "fld_stat".into(),
                    dir: SortDir::Desc,
                },
                SortItem {
                    field: "fld_con".into(),
                    dir: SortDir::Asc,
                },
                SortItem {
                    field: "fld_gone".into(),
                    dir: SortDir::Asc,
                },
            ],
            filter: Some(json!({ "fld_done": true })),
            ..ViewConfig::default()
        };
        let e = Export::for_view(&view(ViewType::Grid, config.clone()), &s, Some(" x ")).unwrap();
        // The primary field can't be hidden.
        assert_eq!(
            ids(&e),
            [
                "fld_name", "fld_amt", "fld_stat", "fld_iss", "fld_done", "fld_own", "fld_cli",
                "fld_tags"
            ]
        );
        let sort: Vec<_> = e.sort.iter().map(|(f, d)| (f.id.as_str(), *d)).collect();
        assert_eq!(
            sort,
            [("fld_stat", SortDir::Asc), ("fld_amt", SortDir::Desc)]
        );
        assert_eq!(e.scope.search.as_deref(), Some("x"));
        assert!(e.scope.filter.is_some());

        let board = Export::for_view(&view(ViewType::Kanban, config), &s, None).unwrap();
        assert_eq!(board.fields.len(), s.fields.len());
        assert_eq!(board.sort[0].0.id, "fld_amt");
    }

    #[test]
    fn a_bad_filter_is_an_error() {
        let config = ViewConfig {
            filter: Some(json!({ "fld_nope": 1 })),
            ..ViewConfig::default()
        };
        assert!(Export::for_view(&view(ViewType::Grid, config), &schema(), None).is_err());
    }

    #[test]
    fn cells_read_as_people_see_them() {
        let s = schema();
        let titles = BTreeMap::from([
            ("rec_a".to_owned(), Some("Acme, Inc.".to_owned())),
            ("rec_b".to_owned(), None),
        ]);
        let users = HashMap::from([("usr_1".to_owned(), "Ada".to_owned())]);
        let names = Names {
            titles: &titles,
            users: &users,
        };
        let cell = |id: &str, v: Value| cell_text(s.field(id).unwrap(), &v, &names);
        assert_eq!(cell("fld_name", json!("Café ☕")), "Café ☕");
        assert_eq!(cell("fld_name", Value::Null), "");
        assert_eq!(cell("fld_amt", json!(42000)), "42000.00");
        assert_eq!(cell("fld_amt", json!(18500.5)), "18500.50");
        assert_eq!(cell("fld_amt", json!(-0.125)), "-0.125");
        assert_eq!(cell("fld_stat", json!("Paid")), "Paid");
        assert_eq!(
            cell("fld_tags", json!(["Travel", "Urgent"])),
            "Travel, Urgent"
        );
        assert_eq!(cell("fld_iss", json!("2025-09-01")), "2025-09-01");
        assert_eq!(cell("fld_done", json!(true)), "true");
        assert_eq!(cell("fld_done", json!(false)), "false");
        assert_eq!(cell("fld_own", json!("usr_1")), "Ada");
        assert_eq!(cell("fld_own", json!("usr_gone")), "");
        assert_eq!(cell("fld_cli", json!(["rec_a"])), "Acme, Inc.");
        assert_eq!(
            cell("fld_con", json!(["rec_b", "rec_a", "rec_x"])),
            "Untitled, Acme, Inc., Untitled"
        );

        let mut files = s.field("fld_name").unwrap().clone();
        files.field_type = FieldType::Attachment;
        let shared = json!([{"id": "fil_1", "name": "receipt.png", "size": 3, "type": "image/png"}, {"id": "fil_2", "name": "a, b.pdf", "size": 9, "type": "application/pdf"}]);
        assert_eq!(cell_text(&files, &shared, &names), "receipt.png, a, b.pdf");

        let mut plain = s.field("fld_amt").unwrap().clone();
        plain.field_type = FieldType::Number;
        assert_eq!(cell_text(&plain, &json!(3), &names), "3");
        assert_eq!(cell_text(&plain, &json!(2.5), &names), "2.5");
        plain.options.decimals = Some(3);
        assert_eq!(cell_text(&plain, &json!(2.5), &names), "2.500");
    }

    #[test]
    fn rows_quote_what_needs_quoting() {
        let mut out = String::new();
        push_row(
            &mut out,
            ["plain", "a,b", "say \"hi\"", "two\nlines", "cr\r", ""],
        );
        push_row(&mut out, ["naïve 東京", " spaced "]);
        assert_eq!(
            out,
            "plain,\"a,b\",\"say \"\"hi\"\"\",\"two\nlines\",\"cr\r\",\r\nnaïve 東京, spaced \r\n"
        );
    }

    #[test]
    fn file_names_survive_any_characters() {
        assert_eq!(
            content_disposition("Invoices - All"),
            "attachment; filename=\"Invoices - All.csv\"; filename*=UTF-8''Invoices%20-%20All.csv"
        );
        assert_eq!(
            content_disposition("Café \"Q4\"/x"),
            "attachment; filename=\"Caf_ _Q4__x.csv\"; filename*=UTF-8''Caf%C3%A9%20%22Q4%22%2Fx.csv"
        );
    }
}
