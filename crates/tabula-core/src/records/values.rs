//! API JSON → the values a write binds, checked against each field's type.
//! Nothing is coerced: the browser parses pasted text before sending it.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    ddl::field::is_junction,
    error::{ApiError, ApiResult},
    meta::{Field, FieldType},
    query::{
        Schema,
        columns::is_text_like,
        filter::{is_date, is_date_time},
    },
};

/// A checked value, ready to bind.
#[derive(Clone, Debug, PartialEq)]
pub enum Bound {
    /// Text-like, select, user and one-record link values; numbers as the
    /// decimal text the client sent; dates as `YYYY-MM-DD`. SQL casts them.
    Scalar(Option<String>),
    Bool(bool),
    /// A link to many records: the whole ordered set.
    Links(Vec<String>),
    /// A multi select's option names, in the order given. Empty clears it.
    Tags(Vec<String>),
    /// An attachment cell's file IDs, in order.
    Files(Vec<String>),
}

impl Bound {
    /// What a new record holds for a field it doesn't set.
    pub fn empty(f: &Field) -> Bound {
        match f.field_type {
            FieldType::Checkbox => Bound::Bool(false),
            FieldType::MultiSelect => Bound::Tags(Vec::new()),
            _ if is_junction(f) => Bound::Links(Vec::new()),
            _ => Bound::Scalar(None),
        }
    }
}

/// One record's checked values, and where they sit in the request.
#[derive(Debug)]
pub struct RowValues<'a> {
    /// The `fields` object's path, such as `records[3].fields`.
    pub path: String,
    pub values: Vec<(&'a Field, Bound)>,
}

impl<'a> RowValues<'a> {
    pub fn path_of(&self, f: &Field) -> String {
        format!("{}.{}", self.path, f.id)
    }

    pub fn get(&self, f: &Field) -> Option<&Bound> {
        self.values
            .iter()
            .find(|(g, _)| g.id == f.id)
            .map(|(_, b)| b)
    }

    /// The fields stored in the table's own columns, in request order.
    pub fn columns(&self) -> impl Iterator<Item = &'a Field> + '_ {
        self.values
            .iter()
            .map(|(f, _)| *f)
            .filter(|f| !is_junction(f))
    }
}

/// Checks every value of one record. A field that doesn't exist, is broken,
/// or belongs to another table is `field_not_found`.
pub fn parse_row<'a>(
    schema: &'a Schema,
    fields: &BTreeMap<String, Value>,
    path: String,
) -> ApiResult<RowValues<'a>> {
    let mut values = Vec::with_capacity(fields.len());
    for (id, value) in fields {
        let at = format!("{path}.{id}");
        let f = schema
            .field(id)
            .filter(|f| !f.broken)
            .ok_or_else(|| ApiError::field_not_found().at(&at))?;
        values.push((f, parse_value(f, value, &at)?));
    }
    Ok(RowValues { path, values })
}

pub fn parse_value(f: &Field, v: &Value, path: &str) -> ApiResult<Bound> {
    let bad = |message: String| ApiError::invalid_value(path, message);
    match f.field_type {
        FieldType::Checkbox => match v {
            Value::Bool(b) => Ok(Bound::Bool(*b)),
            Value::Null => Ok(Bound::Bool(false)),
            _ => Err(bad(format!("{} needs true or false", f.name))),
        },
        FieldType::Number | FieldType::Currency => match v {
            Value::Number(n) => Ok(Bound::Scalar(Some(n.to_string()))),
            Value::Null => Ok(Bound::Scalar(None)),
            _ => Err(bad(format!("{} needs a number", f.name))),
        },
        FieldType::Link => parse_links(f, v, path),
        FieldType::MultiSelect => parse_tags(f, v, path),
        FieldType::Attachment => parse_files(f, v, path),
        _ => match v {
            Value::Null => Ok(Bound::Scalar(None)),
            Value::String(s) => parse_text(f, s).map(Bound::Scalar).map_err(bad),
            _ => Err(bad(format!("{} needs {}", f.name, wanted(f.field_type)))),
        },
    }
}

fn wanted(t: FieldType) -> &'static str {
    match t {
        FieldType::Date => "a date like 2025-09-01",
        FieldType::DateTime => "a date and time like 2025-09-01T09:30:00Z",
        FieldType::SingleSelect => "one of its options",
        FieldType::User => "a user ID",
        _ => "text",
    }
}

/// A string for a text-like, select, date or user field. Blank text is empty.
fn parse_text(f: &Field, s: &str) -> Result<Option<String>, String> {
    if is_text_like(f.field_type) && s.is_empty() {
        return Ok(None);
    }
    let problem = match f.field_type {
        FieldType::Email if !is_email(s) => {
            "Enter an email address, like ada@example.com".to_owned()
        }
        FieldType::Url if !is_url(s) => "Enter a web address, like example.com".to_owned(),
        FieldType::Phone if !is_phone(s) => {
            "Use digits, spaces and + - ( ) . in a phone number".to_owned()
        }
        FieldType::Date if !is_real_date(s) => "Use a real date, like 2025-09-01".to_owned(),
        FieldType::DateTime if !is_date(s) && !is_date_time(s) => {
            "Use a date and time like 2025-09-01T09:30:00Z, or 2025-09-01T15:00 in the field's time zone".to_owned()
        }
        FieldType::SingleSelect if !f.options.choices.iter().flatten().any(|c| c.name == s) => {
            format!("{} has no option '{s}'", f.name)
        }
        _ => return Ok(Some(s.to_owned())),
    };
    Err(problem)
}

/// One `@`, and a dot somewhere after it.
fn is_email(s: &str) -> bool {
    s.split_once('@')
        .is_some_and(|(_, domain)| !domain.contains('@') && domain.contains('.'))
}

fn is_url(s: &str) -> bool {
    s.contains('.') && !s.chars().any(char::is_whitespace)
}

fn is_phone(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_digit() || " +-().".contains(c))
}

/// `YYYY-MM-DD` naming a day that exists, from year 1.
fn is_real_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| -> Option<u32> {
        b[r.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| s[r].parse().ok())
            .flatten()
    };
    let (Some(y), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    y >= 1 && (1..=days).contains(&d)
}

fn parse_links(f: &Field, v: &Value, path: &str) -> ApiResult<Bound> {
    let bad = |message: String| ApiError::invalid_value(path, message);
    let not_a_list = || bad(format!("{} needs a list of record IDs", f.name));
    let ids: Vec<String> = match v {
        Value::Null => Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(|i| i.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or_else(not_a_list)?,
        _ => return Err(not_a_list()),
    };
    if f.options.is_single_link() {
        if ids.len() > 1 {
            return Err(bad(format!("{} links to one record", f.name)));
        }
        return Ok(Bound::Scalar(ids.into_iter().next()));
    }
    let unique = {
        let mut seen = HashSet::new();
        ids.iter().all(|id| seen.insert(id.as_str()))
    };
    if !unique {
        return Err(bad(format!("{} lists the same record twice", f.name)));
    }
    Ok(Bound::Links(ids))
}

/// A list of option names, each one of the field's choices and none twice.
fn parse_tags(f: &Field, v: &Value, path: &str) -> ApiResult<Bound> {
    let bad = |message: String| ApiError::invalid_value(path, message);
    let names: Vec<&str> = match v {
        Value::Null => Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(Value::as_str)
            .collect::<Option<_>>()
            .ok_or_else(|| bad(format!("{} needs a list of option names", f.name)))?,
        _ => return Err(bad(format!("{} needs a list of option names", f.name))),
    };
    let mut seen = HashSet::new();
    for name in &names {
        if !f.options.choices.iter().flatten().any(|c| c.name == *name) {
            return Err(bad(format!("{} has no option '{name}'", f.name)));
        }
        if !seen.insert(*name) {
            return Err(bad(format!("{} lists '{name}' twice", f.name)));
        }
    }
    Ok(Bound::Tags(names.into_iter().map(str::to_owned).collect()))
}

/// Most files one cell holds.
pub const MAX_FILES: usize = 100;

/// A list of file IDs, or of attachments (`{"id": …}`) as the API returns
/// them, so a read value can be written back as is.
fn parse_files(f: &Field, v: &Value, path: &str) -> ApiResult<Bound> {
    let bad = |message: String| ApiError::invalid_value(path, message);
    let not_a_list = || bad(format!("{} needs a list of file IDs", f.name));
    let ids: Vec<String> = match v {
        Value::Null => Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(|i| match i {
                Value::String(id) => Some(id.clone()),
                Value::Object(o) => o.get("id").and_then(Value::as_str).map(str::to_owned),
                _ => None,
            })
            .collect::<Option<_>>()
            .ok_or_else(not_a_list)?,
        _ => return Err(not_a_list()),
    };
    if ids.len() > MAX_FILES {
        return Err(bad(format!(
            "{} can hold at most {MAX_FILES} files",
            f.name
        )));
    }
    let mut seen = HashSet::new();
    if !ids.iter().all(|id| seen.insert(id.as_str())) {
        return Err(bad(format!("{} lists the same file twice", f.name)));
    }
    Ok(Bound::Files(ids))
}

/// Checks that every user ID and linked record ID exists, so the error can
/// name its path. (The foreign keys still catch a delete that races this.)
pub async fn check_refs(
    conn: &mut PgConnection,
    schema: &Schema,
    rows: &[RowValues<'_>],
) -> ApiResult<()> {
    // (path, id) pairs: users, and records by target table ID.
    let mut users: Vec<(String, String)> = Vec::new();
    let mut links: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut files: Vec<(String, String)> = Vec::new();
    for row in rows {
        for (f, value) in &row.values {
            let ids: Vec<&String> = match value {
                Bound::Scalar(Some(id)) => vec![id],
                Bound::Links(ids) | Bound::Files(ids) => ids.iter().collect(),
                _ => continue,
            };
            let refs = match (f.field_type, &f.options.link_table_id) {
                (FieldType::User, _) => &mut users,
                (FieldType::Attachment, _) => &mut files,
                (FieldType::Link, Some(target)) => links.entry(target.clone()).or_default(),
                _ => continue,
            };
            refs.extend(ids.into_iter().map(|id| (row.path_of(f), id.clone())));
        }
    }
    if let Some(path) = first_missing(conn, "tabula.users", "id", &users).await? {
        return Err(ApiError::invalid_value(&path, "That user doesn't exist"));
    }
    if let Some(path) = first_missing(conn, "tabula.files", "id", &files).await? {
        return Err(ApiError::invalid_value(&path, "That file doesn't exist"));
    }
    for (target, refs) in &links {
        let relation = schema
            .targets
            .get(target)
            .map(|t| t.table.qualified())
            .ok_or_else(ApiError::field_not_found)?;
        if let Some(path) = first_missing(conn, &relation, "_id", refs).await? {
            return Err(ApiError::invalid_value(&path, "That record doesn't exist"));
        }
    }
    Ok(())
}

/// The path of the first reference whose ID isn't in `relation`.
async fn first_missing(
    conn: &mut PgConnection,
    relation: &str,
    column: &str,
    refs: &[(String, String)],
) -> sqlx::Result<Option<String>> {
    if refs.is_empty() {
        return Ok(None);
    }
    let ids: Vec<String> = refs.iter().map(|(_, id)| id.clone()).collect();
    let found: HashSet<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT {column} FROM {relation} WHERE {column} = ANY($1)"
    )))
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    Ok(refs
        .iter()
        .find(|(_, id)| !found.contains(id))
        .map(|(path, _)| path.clone()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        color::TagColor,
        meta::{Choice, FieldOptions},
    };

    fn field(t: FieldType, options: FieldOptions) -> Field {
        Field {
            id: "fld_x".into(),
            table_id: "tbl_t".into(),
            name: "X".into(),
            db_name: "x".into(),
            field_type: t,
            options,
            primary: false,
            order: 0.0,
            broken: false,
        }
    }

    fn plain(t: FieldType) -> Field {
        field(t, FieldOptions::default())
    }

    fn ok(f: &Field, v: Value) -> Bound {
        parse_value(f, &v, "records[0].fields.fld_x").unwrap()
    }

    fn err(f: &Field, v: Value) -> String {
        let e = parse_value(f, &v, "records[0].fields.fld_x").unwrap_err();
        assert_eq!(e.code, "invalid_value");
        assert_eq!(e.path.as_deref(), Some("records[0].fields.fld_x"));
        e.message
    }

    fn text(s: &str) -> Bound {
        Bound::Scalar(Some(s.to_owned()))
    }

    const NONE: Bound = Bound::Scalar(None);

    #[test]
    fn text_takes_strings_and_blank_is_empty() {
        for t in [FieldType::Text, FieldType::LongText] {
            let f = plain(t);
            assert_eq!(ok(&f, json!("Rush job")), text("Rush job"));
            assert_eq!(ok(&f, json!("")), NONE);
            assert_eq!(ok(&f, json!(null)), NONE);
            assert_eq!(err(&f, json!(5)), "X needs text");
        }
    }

    #[test]
    fn formatted_text_is_checked_but_not_changed() {
        let email = plain(FieldType::Email);
        assert_eq!(
            ok(&email, json!("ada@example.com")),
            text("ada@example.com")
        );
        assert_eq!(ok(&email, json!("")), NONE);
        for bad in ["ada", "ada@example", "a@b@c.com", "ada.lovelace@"] {
            assert_eq!(
                err(&email, json!(bad)),
                "Enter an email address, like ada@example.com"
            );
        }

        let url = plain(FieldType::Url);
        assert_eq!(
            ok(&url, json!("example.com/a?b=1")),
            text("example.com/a?b=1")
        );
        for bad in ["example", "example .com"] {
            assert_eq!(
                err(&url, json!(bad)),
                "Enter a web address, like example.com"
            );
        }

        let phone = plain(FieldType::Phone);
        assert_eq!(
            ok(&phone, json!("+91 (80) 1234-5678.0")),
            text("+91 (80) 1234-5678.0")
        );
        for bad in ["call me", "()", "12 ext 3"] {
            assert_eq!(
                err(&phone, json!(bad)),
                "Use digits, spaces and + - ( ) . in a phone number"
            );
        }
    }

    #[test]
    fn numbers_keep_the_digits_sent() {
        for t in [FieldType::Number, FieldType::Currency] {
            let f = plain(t);
            assert_eq!(ok(&f, json!(42.50)), text("42.5"));
            assert_eq!(ok(&f, json!(-3)), text("-3"));
            assert_eq!(
                ok(&f, json!(12345678901234567_u64)),
                text("12345678901234567")
            );
            assert_eq!(ok(&f, json!(null)), NONE);
            assert_eq!(err(&f, json!("12")), "X needs a number");
        }
    }

    #[test]
    fn selects_take_a_choice_name() {
        let choices = ["Draft", "Sent"]
            .map(|n| Choice {
                id: Some(format!("cho_{n}")),
                name: n.into(),
                color: TagColor::Blue,
            })
            .to_vec();
        let f = field(
            FieldType::SingleSelect,
            FieldOptions {
                choices: Some(choices),
                ..Default::default()
            },
        );
        assert_eq!(ok(&f, json!("Sent")), text("Sent"));
        assert_eq!(ok(&f, json!(null)), NONE);
        assert_eq!(err(&f, json!("sent")), "X has no option 'sent'");
        assert_eq!(err(&f, json!("")), "X has no option ''");
        assert_eq!(err(&f, json!(1)), "X needs one of its options");
    }

    #[test]
    fn multi_selects_take_a_list_of_choice_names() {
        let choices = ["Red", "Blue"]
            .map(|n| Choice {
                id: Some(format!("cho_{n}")),
                name: n.into(),
                color: TagColor::Blue,
            })
            .to_vec();
        let f = field(
            FieldType::MultiSelect,
            FieldOptions {
                choices: Some(choices),
                ..Default::default()
            },
        );
        let tags = |names: &[&str]| Bound::Tags(names.iter().map(|n| (*n).to_owned()).collect());
        assert_eq!(ok(&f, json!(["Blue", "Red"])), tags(&["Blue", "Red"]));
        assert_eq!(ok(&f, json!([])), tags(&[]));
        assert_eq!(ok(&f, json!(null)), tags(&[]));
        assert_eq!(err(&f, json!(["Green"])), "X has no option 'Green'");
        assert_eq!(err(&f, json!(["Red", "Red"])), "X lists 'Red' twice");
        assert_eq!(err(&f, json!("Red")), "X needs a list of option names");
        assert_eq!(err(&f, json!([1])), "X needs a list of option names");
    }

    #[test]
    fn dates_must_be_real() {
        let f = plain(FieldType::Date);
        assert_eq!(ok(&f, json!("2024-02-29")), text("2024-02-29"));
        assert_eq!(ok(&f, json!(null)), NONE);
        for bad in [
            "2025-02-29",
            "2025-13-01",
            "2025-04-31",
            "0000-01-01",
            "2025-9-1",
            "Sep 1, 2025",
            "",
        ] {
            assert_eq!(
                err(&f, json!(bad)),
                "Use a real date, like 2025-09-01",
                "{bad}"
            );
        }
        assert_eq!(err(&f, json!(20250901)), "X needs a date like 2025-09-01");
    }

    #[test]
    fn checkboxes_take_booleans_and_null_is_false() {
        let f = plain(FieldType::Checkbox);
        assert_eq!(ok(&f, json!(true)), Bound::Bool(true));
        assert_eq!(ok(&f, json!(null)), Bound::Bool(false));
        assert_eq!(err(&f, json!("yes")), "X needs true or false");
    }

    #[test]
    fn users_take_an_id() {
        let f = plain(FieldType::User);
        assert_eq!(ok(&f, json!("usr_a1Xk9p")), text("usr_a1Xk9p"));
        assert_eq!(ok(&f, json!(null)), NONE);
        assert_eq!(err(&f, json!(["usr_a1Xk9p"])), "X needs a user ID");
    }

    #[test]
    fn links_take_lists_of_ids() {
        let link = |single: bool| {
            field(
                FieldType::Link,
                FieldOptions {
                    link_table_id: Some("tbl_c".into()),
                    single: Some(single),
                    ..Default::default()
                },
            )
        };
        let one = link(true);
        assert_eq!(ok(&one, json!(["rec_c1"])), text("rec_c1"));
        assert_eq!(ok(&one, json!([])), NONE);
        assert_eq!(ok(&one, json!(null)), NONE);
        assert_eq!(
            err(&one, json!(["rec_c1", "rec_c2"])),
            "X links to one record"
        );
        assert_eq!(err(&one, json!("rec_c1")), "X needs a list of record IDs");

        let many = link(false);
        assert_eq!(
            ok(&many, json!(["rec_c2", "rec_c1"])),
            Bound::Links(vec!["rec_c2".into(), "rec_c1".into()])
        );
        assert_eq!(ok(&many, json!(null)), Bound::Links(vec![]));
        assert_eq!(
            err(&many, json!(["rec_c1", "rec_c1"])),
            "X lists the same record twice"
        );
        assert_eq!(
            err(&many, json!(["rec_c1", 2])),
            "X needs a list of record IDs"
        );
    }

    #[test]
    fn rows_resolve_fields_and_name_paths() {
        let s = crate::query::testing::schema();
        let fields = BTreeMap::from([
            ("fld_amt".to_owned(), json!(5)),
            ("fld_con".to_owned(), json!(["rec_c1"])),
        ]);
        let row = parse_row(&s, &fields, "records[2].fields".into()).unwrap();
        assert_eq!(
            row.path_of(s.field("fld_amt").unwrap()),
            "records[2].fields.fld_amt"
        );
        assert_eq!(row.get(s.field("fld_amt").unwrap()), Some(&text("5")));
        let columns: Vec<&str> = row.columns().map(|f| f.id.as_str()).collect();
        assert_eq!(columns, ["fld_amt"], "links to many records have no column");

        let fields = BTreeMap::from([("fld_cname".to_owned(), json!("x"))]);
        let e = parse_row(&s, &fields, "records[2].fields".into()).unwrap_err();
        assert_eq!(e.code, "field_not_found");
        assert_eq!(e.path.as_deref(), Some("records[2].fields.fld_cname"));

        let mut broken = s.clone();
        broken.fields[0].broken = true;
        let fields = BTreeMap::from([("fld_name".to_owned(), json!("x"))]);
        let e = parse_row(&broken, &fields, "fields".into()).unwrap_err();
        assert_eq!(
            (e.code, e.path.as_deref()),
            ("field_not_found", Some("fields.fld_name"))
        );
    }

    #[test]
    fn empty_values_per_column() {
        let s = crate::query::testing::schema();
        assert_eq!(
            Bound::empty(s.field("fld_done").unwrap()),
            Bound::Bool(false)
        );
        assert_eq!(
            Bound::empty(s.field("fld_con").unwrap()),
            Bound::Links(vec![])
        );
        assert_eq!(Bound::empty(s.field("fld_cli").unwrap()), NONE);
    }
}
