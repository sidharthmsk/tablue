//! The `Where` filter: parsed from JSON (so errors can name the offending
//! part) and compiled to a SQL predicate.

use std::collections::HashMap;

use serde_json::{Map, Value};
use ts_rs::TS;

use crate::{
    ddl::field::is_junction,
    error::{ApiError, ApiResult},
    meta::{Field, FieldType},
    query::{
        Schema,
        builtin::{self, Builtin, TOKEN_PREFIX},
        columns::{col, empty_sql, is_text_like, local_day},
        resolve,
        sql::{Arg, Sql},
    },
};

const MAX_DEPTH: usize = 8;

/// The most values one `in` list may hold: a whole create batch's worth, so
/// a caller can ask which of the rows it is about to add are already there.
pub const MAX_IN: usize = 1_000;

/// What views store and clients send, for the generated TypeScript only:
/// `{ and: [...] }`, `{ or: [...] }`, or a condition with exactly one key,
/// `{ "fld_x": value }` or `{ "fld_x": { "op": value } }`. The server reads
/// raw JSON through [`parse`].
#[allow(dead_code)]
#[derive(TS)]
#[ts(export, untagged)]
pub enum Where {
    And { and: Vec<Where> },
    Or { or: Vec<Where> },
    Condition(HashMap<String, Operand>),
}

#[allow(dead_code)]
#[derive(TS)]
#[ts(export, untagged)]
pub enum Operand {
    Value(FilterValue),
    Op(HashMap<String, FilterValue>),
}

#[allow(dead_code)]
#[derive(TS)]
#[ts(export, untagged)]
pub enum FilterValue {
    Text(String),
    Number(f64),
    Bool(bool),
    List(Vec<String>),
    Null(()),
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // short-lived, one per condition
pub enum Filter {
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Cond(Cond),
}

#[derive(Clone, Debug)]
pub struct Cond {
    pub on: On,
    pub test: Test,
}

/// What a condition looks at: the record ID, a built-in or a field.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // short-lived, one per condition
pub enum On {
    Id,
    Builtin(Builtin),
    Field(Field),
}

#[derive(Clone, Debug)]
pub enum Test {
    Empty(bool),
    Is(Val),
    IsNot(Val),
    Contains(String),
    Compare(Cmp, Val),
    In(Vec<String>),
    Has(String),
    /// Multi select: has at least one of, every one of, or none of the options.
    HasAny(Vec<String>),
    HasAll(Vec<String>),
    HasNone(Vec<String>),
}

/// A checked value. Numbers and dates keep their JSON text and are cast in SQL.
#[derive(Clone, Debug)]
pub enum Val {
    Text(String),
    Number(String),
    Date(String),
    /// A date and time, with or without an offset; see [`is_date_time`]. For
    /// `@createdAt` the offset is required.
    Instant(String),
    Bool(bool),
}

#[derive(Clone, Copy, Debug)]
pub enum Cmp {
    Gt,
    Gte,
    Lt,
    Lte,
}

impl Cmp {
    fn sql(self) -> &'static str {
        match self {
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::Lt => "<",
            Self::Lte => "<=",
        }
    }
}

/// The operators a field type allows; None is the `id` pseudo-field.
pub fn ops_for(t: Option<FieldType>) -> &'static [&'static str] {
    use FieldType::*;
    match t {
        None => &["is", "in"],
        Some(Text | LongText | Email | Phone | Url) => &["is", "isNot", "contains", "in", "empty"],
        Some(Number | Currency) => &["is", "gt", "gte", "lt", "lte", "empty"],
        Some(Date | DateTime) => &["is", "before", "after", "onOrBefore", "onOrAfter", "empty"],
        Some(SingleSelect | User) => &["is", "isNot", "in", "empty"],
        Some(MultiSelect) => &["hasAny", "hasAll", "hasNone", "empty"],
        Some(Checkbox) => &["is"],
        Some(Link) => &["has", "empty"],
        Some(Attachment) => &["empty"],
    }
}

/// The operators a built-in allows.
pub fn builtin_ops(b: Builtin) -> &'static [&'static str] {
    match b {
        Builtin::CreatedAt => &["is", "before", "after", "onOrBefore", "onOrAfter"],
        Builtin::CreatedBy => &["is", "isNot", "in", "empty"],
    }
}

/// Reads a `Where` from JSON, checking every field ID against `fields` and
/// every operator and value against the field's type. Errors carry the path
/// of the offending part under `path`, such as `where.and[1].fld_x`.
pub fn parse(value: &Value, fields: &[Field], path: &str) -> ApiResult<Filter> {
    parse_at(value, fields, path, 0)
}

fn parse_at(value: &Value, fields: &[Field], path: &str, depth: usize) -> ApiResult<Filter> {
    if depth > MAX_DEPTH {
        return Err(ApiError::invalid_query(
            path,
            "Filters can nest at most 8 levels deep",
        ));
    }
    let Some((key, inner)) = value
        .as_object()
        .filter(|o| o.len() == 1)
        .and_then(|o| o.iter().next())
    else {
        return Err(ApiError::invalid_query(
            path,
            "Expected an object with exactly one key",
        ));
    };
    match key.as_str() {
        "and" | "or" => {
            let at = format!("{path}.{key}");
            let Some(items) = inner.as_array() else {
                return Err(ApiError::invalid_query(at, "Expected a list of filters"));
            };
            let parts = items
                .iter()
                .enumerate()
                .map(|(i, item)| parse_at(item, fields, &format!("{at}[{i}]"), depth + 1))
                .collect::<ApiResult<Vec<_>>>()?;
            Ok(if key == "and" {
                Filter::And(parts)
            } else {
                Filter::Or(parts)
            })
        }
        "id" => condition(On::Id, inner, &format!("{path}.id")),
        key if key.starts_with(builtin::PREFIX) => {
            let at = format!("{path}.{key}");
            let b = Builtin::parse(key)
                .ok_or_else(|| ApiError::invalid_query(&at, builtin::unknown(key)))?;
            condition(On::Builtin(b), inner, &at)
        }
        id => {
            let at = format!("{path}.{id}");
            let f = resolve(fields, id, &at)?;
            condition(On::Field(f.clone()), inner, &at)
        }
    }
}

fn subject(on: &On) -> &str {
    match on {
        On::Id => "Record ID",
        On::Builtin(b) => b.name(),
        On::Field(f) => &f.name,
    }
}

fn condition(on: On, operand: &Value, path: &str) -> ApiResult<Filter> {
    let (op, value, at) = match operand {
        Value::Object(o) => {
            let Some((op, v)) = o.iter().next().filter(|_| o.len() == 1) else {
                return Err(ApiError::invalid_query(
                    path,
                    "Expected one operator, such as { \"is\": … }",
                ));
            };
            (op.as_str(), v, format!("{path}.{op}"))
        }
        v => ("is", v, path.to_owned()),
    };
    let ops = match &on {
        On::Id => ops_for(None),
        On::Builtin(b) => builtin_ops(*b),
        On::Field(f) => ops_for(Some(f.field_type)),
    };
    if !ops.contains(&op) {
        return Err(ApiError::invalid_query(
            path,
            format!("{} can't use '{op}'", subject(&on)),
        ));
    }
    let test = test(&on, op, value, &at)?;
    Ok(Filter::Cond(Cond { on, test }))
}

fn test(on: &On, op: &str, v: &Value, at: &str) -> ApiResult<Test> {
    let bad = |msg: &str| ApiError::invalid_query(at, msg);
    let value = || scalar(on, v, at)?.ok_or_else(|| bad("Use a value, not null"));
    Ok(match op {
        "empty" => Test::Empty(v.as_bool().ok_or_else(|| bad("Use true or false"))?),
        "is" => scalar(on, v, at)?.map_or(Test::Empty(true), Test::Is),
        "isNot" => scalar(on, v, at)?.map_or(Test::Empty(false), Test::IsNot),
        "contains" => Test::Contains(v.as_str().ok_or_else(|| bad("Use text"))?.to_owned()),
        "gt" | "after" => Test::Compare(Cmp::Gt, value()?),
        "gte" | "onOrAfter" => Test::Compare(Cmp::Gte, value()?),
        "lt" | "before" => Test::Compare(Cmp::Lt, value()?),
        "lte" | "onOrBefore" => Test::Compare(Cmp::Lte, value()?),
        "in" => {
            let list = texts(v).ok_or_else(|| bad("Use a list of text"))?;
            if list.len() > MAX_IN {
                return Err(bad("Use at most 1,000 values in a list"));
            }
            Test::In(list)
        }
        "hasAny" => Test::HasAny(options_list(v, at)?),
        "hasAll" => Test::HasAll(options_list(v, at)?),
        "hasNone" => Test::HasNone(options_list(v, at)?),
        "has" => Test::Has(v.as_str().ok_or_else(|| bad("Use a record ID"))?.to_owned()),
        _ => unreachable!("ops_for lists only operators handled here"),
    })
}

fn texts(v: &Value) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|x| x.as_str().map(str::to_owned))
        .collect()
}

/// A multiple select's options, capped like an `in` list.
fn options_list(v: &Value, at: &str) -> ApiResult<Vec<String>> {
    let list = texts(v).ok_or_else(|| ApiError::invalid_query(at, "Use a list of options"))?;
    if list.len() > MAX_IN {
        return Err(ApiError::invalid_query(
            at,
            "Use at most 1,000 values in a list",
        ));
    }
    Ok(list)
}

/// One value for `is`, `isNot` and comparisons, or None for "empty".
fn scalar(on: &On, v: &Value, at: &str) -> ApiResult<Option<Val>> {
    let bad = |msg: &str| Err(ApiError::invalid_query(at, msg));
    let t = match on {
        On::Id => {
            return match v {
                Value::String(s) => Ok(Some(Val::Text(s.clone()))),
                _ => bad("Use a record ID"),
            };
        }
        On::Builtin(Builtin::CreatedAt) => {
            return match v {
                Value::String(s) if is_date(s) => Ok(Some(Val::Date(s.clone()))),
                Value::String(s) if builtin::is_timestamp(s) => Ok(Some(Val::Instant(s.clone()))),
                _ => bad("Use a date like 2025-01-31 or a time like 2025-01-31T09:30:00Z"),
            };
        }
        On::Builtin(Builtin::CreatedBy) => {
            return match v {
                Value::Null => Ok(None),
                Value::String(s) => Ok(Some(Val::Text(s.clone()))),
                _ => bad("Use a user ID or \"me\""),
            };
        }
        On::Field(f) => f.field_type,
    };
    match (t, v) {
        (FieldType::Checkbox, Value::Bool(b)) => Ok(Some(Val::Bool(*b))),
        (FieldType::Checkbox, _) => bad("Use true or false"),
        (_, Value::Null) => Ok(None),
        (FieldType::Number | FieldType::Currency, Value::Number(n)) => {
            Ok(Some(Val::Number(n.to_string())))
        }
        (FieldType::Number | FieldType::Currency, _) => bad("Use a number"),
        (FieldType::Date, Value::String(s)) if is_date(s) => Ok(Some(Val::Date(s.clone()))),
        (FieldType::Date, _) => bad("Use a date like 2025-01-31"),
        // A day compares with the day in the field's zone; a time, exactly.
        (FieldType::DateTime, Value::String(s)) if is_date(s) => Ok(Some(Val::Date(s.clone()))),
        (FieldType::DateTime, Value::String(s)) if is_date_time(s) => {
            Ok(Some(Val::Instant(s.clone())))
        }
        (FieldType::DateTime, _) => {
            bad("Use a date like 2025-01-31, or a date and time like 2025-01-31T09:30")
        }
        (t, Value::String(s)) if is_text_like(t) && s.is_empty() => Ok(None),
        (_, Value::String(s)) => Ok(Some(Val::Text(s.clone()))),
        _ => bad("Use text"),
    }
}

/// `YYYY-MM-DDTHH:MM`, optionally with seconds, a fraction, and `Z` or an
/// offset like `+05:30`. A space may stand in for the `T`.
pub fn is_date_time(s: &str) -> bool {
    let Some((date, rest)) = s.split_at_checked(10) else {
        return false;
    };
    let Some(time) = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' ')) else {
        return false;
    };
    if !is_date(date) {
        return false;
    }
    let (clock, zone) = match time.find(['Z', 'z', '+', '-']) {
        Some(i) => time.split_at(i),
        None => (time, ""),
    };
    let two = |p: &str, max: u32| {
        p.len() == 2
            && p.bytes().all(|c| c.is_ascii_digit())
            && p.parse::<u32>().is_ok_and(|n| n <= max)
    };
    let mut parts = clock.split(':');
    let (Some(h), Some(m)) = (parts.next(), parts.next()) else {
        return false;
    };
    let hour_ok = two(h, 23) || (h.len() == 1 && h.bytes().all(|c| c.is_ascii_digit()));
    let sec_ok = match parts.next() {
        None => true,
        Some(sec) => {
            let (whole, frac) = sec.split_once('.').unwrap_or((sec, "0"));
            two(whole, 59) && !frac.is_empty() && frac.bytes().all(|c| c.is_ascii_digit())
        }
    };
    let zone_ok = match zone {
        "" | "Z" | "z" => true,
        z => {
            let digits = z[1..].replace(':', "");
            (digits.len() == 2 || digits.len() == 4)
                && digits.bytes().all(|c| c.is_ascii_digit())
                && two(&digits[..2], 14)
                && (digits.len() == 2 || two(&digits[2..], 59))
        }
    };
    hour_ok && two(m, 59) && sec_ok && parts.next().is_none() && zone_ok
}

/// `YYYY-MM-DD`, and a real day.
pub(crate) fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| {
        s.get(r)
            .filter(|p| p.bytes().all(|c| c.is_ascii_digit()))
            .and_then(|p| p.parse::<u32>().ok())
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

/// `%text%` for ILIKE, with the pattern characters escaped.
pub fn like_pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('%');
    for ch in text.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

/// Appends the SQL predicate for `filter`. `me` is the viewing user's ID.
pub fn compile(filter: &Filter, schema: &Schema, me: &str, sql: &mut Sql) {
    let (parts, joiner, none) = match filter {
        Filter::And(parts) => (parts, " AND ", "TRUE"),
        Filter::Or(parts) => (parts, " OR ", "FALSE"),
        Filter::Cond(c) => return condition_sql(c, schema, me, sql),
    };
    if parts.is_empty() {
        return sql.push(none);
    }
    sql.push("(");
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            sql.push(joiner);
        }
        compile(part, schema, me, sql);
    }
    sql.push(")");
}

fn condition_sql(c: &Cond, schema: &Schema, me: &str, sql: &mut Sql) {
    let text = match (&c.on, &c.test) {
        (On::Id, Test::Is(Val::Text(id))) => {
            format!("t._id = {}", sql.bind(Arg::Text(id.clone())))
        }
        (On::Id, Test::In(ids)) => {
            format!("t._id = ANY({})", sql.bind(Arg::TextArray(ids.clone())))
        }
        (On::Id, _) => unreachable!("parse allows only is and in on id"),
        (On::Builtin(b), test) => builtin_sql(*b, test, me, sql),
        (On::Field(f), test) => field_sql(f, test, schema, me, sql),
    };
    sql.push(&text);
}

fn field_sql(f: &Field, test: &Test, schema: &Schema, me: &str, sql: &mut Sql) -> String {
    let c = col(f);
    match test {
        Test::Empty(true) => format!("({})", empty_sql(schema, f)),
        Test::Empty(false) => format!("NOT ({})", empty_sql(schema, f)),
        Test::Is(v) => format!("{} = {}", lhs(f, v), rhs(f, v, me, sql)),
        Test::IsNot(v) => format!("{} IS DISTINCT FROM {}", lhs(f, v), rhs(f, v, me, sql)),
        Test::Contains(s) if s.is_empty() => "TRUE".to_owned(),
        Test::Contains(s) => format!("{c} ILIKE {}", sql.bind(Arg::Text(like_pattern(s)))),
        Test::Compare(cmp, v) => format!("{} {} {}", lhs(f, v), cmp.sql(), rhs(f, v, me, sql)),
        Test::In(values) if is_text_like(f.field_type) => {
            // Like `is`: case doesn't matter, and "" matches an empty value.
            let p = sql.bind(Arg::TextArray(values.clone()));
            let any = format!("lower({c}) = ANY(SELECT lower(v) FROM unnest({p}::text[]) AS v)");
            if values.iter().any(String::is_empty) {
                format!("({any} OR {})", empty_sql(schema, f))
            } else {
                any
            }
        }
        Test::In(values) => {
            let values = values.iter().map(|v| me_or(f, v, me)).collect();
            format!("{c} = ANY({})", sql.bind(Arg::TextArray(values)))
        }
        Test::Has(id) if is_junction(f) => format!(
            "EXISTS (SELECT 1 FROM {} AS j WHERE j._from = t._id AND j._to = {})",
            schema.table.relation(&f.db_name),
            sql.bind(Arg::Text(id.clone()))
        ),
        Test::Has(id) => format!("{c} = {}", sql.bind(Arg::Text(id.clone()))),
        // An empty list matches everything, like an unfinished filter row.
        Test::HasAny(names) | Test::HasAll(names) | Test::HasNone(names) if names.is_empty() => {
            "TRUE".to_owned()
        }
        Test::HasAny(names) => {
            format!("{c} && {}::text[]", sql.bind(Arg::TextArray(names.clone())))
        }
        Test::HasAll(names) => {
            format!("{c} @> {}::text[]", sql.bind(Arg::TextArray(names.clone())))
        }
        Test::HasNone(names) => format!(
            "NOT coalesce({c} && {}::text[], false)",
            sql.bind(Arg::TextArray(names.clone()))
        ),
    }
}

fn builtin_sql(b: Builtin, test: &Test, me: &str, sql: &mut Sql) -> String {
    match (b, test) {
        (Builtin::CreatedAt, Test::Is(v)) => created_at_sql("=", v, sql),
        (Builtin::CreatedAt, Test::Compare(cmp, v)) => created_at_sql(cmp.sql(), v, sql),
        (Builtin::CreatedBy, Test::Empty(true)) => "t._created_by IS NULL".to_owned(),
        (Builtin::CreatedBy, Test::Empty(false)) => "t._created_by IS NOT NULL".to_owned(),
        (Builtin::CreatedBy, Test::Is(Val::Text(who))) => {
            let (c, who) = creator(who, me);
            format!("{c} = {}", sql.bind(Arg::Text(who)))
        }
        (Builtin::CreatedBy, Test::IsNot(Val::Text(who))) => {
            let (c, who) = creator(who, me);
            format!("{c} IS DISTINCT FROM {}", sql.bind(Arg::Text(who)))
        }
        (Builtin::CreatedBy, Test::In(list)) => {
            let (mut users, mut tokens) = (Vec::new(), Vec::new());
            for who in list {
                match creator(who, me) {
                    ("t._created_token", id) => tokens.push(id),
                    (_, id) => users.push(id),
                }
            }
            let mut parts = Vec::new();
            if !users.is_empty() || tokens.is_empty() {
                parts.push(format!(
                    "t._created_by = ANY({})",
                    sql.bind(Arg::TextArray(users))
                ));
            }
            if !tokens.is_empty() {
                parts.push(format!(
                    "t._created_token = ANY({})",
                    sql.bind(Arg::TextArray(tokens))
                ));
            }
            format!("({})", parts.join(" OR "))
        }
        _ => unreachable!("builtin_ops lists only operators handled here"),
    }
}

/// `@createdAt` against a day, in UTC as it reads back, or a moment.
fn created_at_sql(op: &str, v: &Val, sql: &mut Sql) -> String {
    match v {
        Val::Date(d) => format!(
            "(t._created_at AT TIME ZONE 'UTC')::date {op} {}::date",
            sql.bind(Arg::Text(d.clone()))
        ),
        Val::Instant(ts) => format!(
            "t._created_at {op} {}::timestamptz",
            sql.bind(Arg::Text(ts.clone()))
        ),
        _ => unreachable!("scalar gives @createdAt only dates and times"),
    }
}

/// The column a `@createdBy` value checks, and the value: an access token's
/// ID checks the token that made the record, `"me"` the viewing user.
fn creator(who: &str, me: &str) -> (&'static str, String) {
    if who.starts_with(TOKEN_PREFIX) {
        ("t._created_token", who.to_owned())
    } else if who == "me" {
        ("t._created_by", me.to_owned())
    } else {
        ("t._created_by", who.to_owned())
    }
}

/// `"me"` on a user field is the viewing user.
fn me_or(f: &Field, v: &str, me: &str) -> String {
    if f.field_type == FieldType::User && v == "me" {
        me.to_owned()
    } else {
        v.to_owned()
    }
}

fn lhs(f: &Field, v: &Val) -> String {
    if f.field_type == FieldType::DateTime && matches!(v, Val::Date(_)) {
        local_day(f)
    } else if is_text_like(f.field_type) {
        format!("lower({})", col(f))
    } else {
        col(f)
    }
}

fn rhs(f: &Field, v: &Val, me: &str, sql: &mut Sql) -> String {
    let p = match v {
        Val::Bool(b) => sql.bind(Arg::Bool(*b)),
        Val::Text(s) => sql.bind(Arg::Text(me_or(f, s, me))),
        Val::Number(s) | Val::Date(s) | Val::Instant(s) => sql.bind(Arg::Text(s.clone())),
    };
    if let Val::Instant(_) = v {
        return format!(
            "tabula.to_timestamptz_or_null({p}, {})",
            f.options.zone_sql()
        );
    }
    match f.field_type {
        t if is_text_like(t) => format!("lower({p})"),
        FieldType::Number | FieldType::Currency => format!("{p}::numeric"),
        FieldType::Date | FieldType::DateTime => format!("{p}::date"),
        _ => p,
    }
}

/// `filter` without the conditions on `field_id`, or None when nothing is
/// left. Works on raw JSON, so a stored filter can be cleaned without
/// checking the rest of it.
pub fn without_field(filter: &Value, field_id: &str) -> Option<Value> {
    let (key, inner) = filter.as_object()?.iter().next()?;
    match key.as_str() {
        "and" | "or" => {
            let kept: Vec<Value> = inner
                .as_array()?
                .iter()
                .filter_map(|w| without_field(w, field_id))
                .collect();
            if kept.is_empty() {
                return None;
            }
            let mut out = Map::new();
            out.insert(key.clone(), Value::Array(kept));
            Some(Value::Object(out))
        }
        k if k == field_id => None,
        _ => Some(filter.clone()),
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use serde_json::json;

    use super::*;
    use crate::query::testing::schema;

    #[test]
    fn date_times_are_iso_with_an_optional_offset() {
        for ok in [
            "2025-09-01T09:30",
            "2025-09-01 09:30",
            "2025-09-01T9:30",
            "2025-09-01T09:30:15",
            "2025-09-01T09:30:15.250Z",
            "2025-09-01T09:30:00+05:30",
            "2025-09-01T09:30:00-0800",
            "2025-09-01T09:30+02",
        ] {
            assert!(is_date_time(ok), "{ok}");
        }
        for bad in [
            "2025-09-01",
            "2025-02-30T10:00",
            "2025-09-01T24:00",
            "2025-09-01T09:60",
            "2025-09-01T09:30:61",
            "2025-09-01T09:30:00+25:00",
            "2025-09-01T09:30Zulu",
            "2025-09-01X09:30",
            "2025-09-01T09:30:00.",
            "2025-09-01T09",
            "soon",
        ] {
            assert!(!is_date_time(bad), "{bad}");
        }
    }

    fn compiled(w: Value) -> String {
        let s = schema();
        let f = parse(&w, &s.fields, "where").unwrap();
        let mut sql = Sql::default();
        compile(&f, &s, "usr_me0001", &mut sql);
        sql.to_string()
    }

    fn error(w: Value) -> ApiError {
        parse(&w, &schema().fields, "where").unwrap_err()
    }

    #[test]
    fn text_conditions_ignore_case_and_escape_patterns() {
        assert_snapshot!(compiled(json!({ "and": [
            { "fld_name": "INV-1" },
            { "fld_name": { "isNot": "x" } },
            { "fld_notes": { "contains": "50%_off" } },
            { "fld_notes": { "empty": true } },
            { "fld_name": { "is": "" } },
        ] })), @r#"
        (lower(t."name") = lower($1) AND lower(t."name") IS DISTINCT FROM lower($2) AND t."notes" ILIKE $3 AND (t."notes" IS NULL OR t."notes" = '') AND (t."name" IS NULL OR t."name" = ''))
        $1 = Text("INV-1")
        $2 = Text("x")
        $3 = Text("%50\\%\\_off%")
        "#);
    }

    #[test]
    fn numbers_dates_and_checkboxes_bind_typed_values() {
        assert_snapshot!(compiled(json!({ "or": [
            { "fld_amt": { "gte": 100 } },
            { "fld_amt": 0.5 },
            { "fld_iss": { "before": "2025-09-01" } },
            { "fld_done": true },
            { "fld_amt": { "empty": false } },
        ] })), @r#"
        (t."amount" >= $1::numeric OR t."amount" = $2::numeric OR t."issued" < $3::date OR t."done" = $4 OR NOT (t."amount" IS NULL))
        $1 = Text("100")
        $2 = Text("0.5")
        $3 = Text("2025-09-01")
        $4 = Bool(true)
        "#);
    }

    #[test]
    fn selects_users_links_and_ids() {
        assert_snapshot!(compiled(json!({ "and": [
            { "fld_stat": { "in": ["Draft", "Paid"] } },
            { "fld_stat": { "isNot": "Sent" } },
            { "fld_own": "me" },
            { "fld_own": { "in": ["me", "usr_other1"] } },
            { "fld_cli": { "has": "rec_1" } },
            { "fld_con": { "has": "rec_2" } },
            { "fld_con": { "empty": true } },
            { "id": { "in": ["rec_1", "rec_2"] } },
        ] })), @r#"
        (t."status" = ANY($1) AND t."status" IS DISTINCT FROM $2 AND t."owner" = $3 AND t."owner" = ANY($4) AND t."client" = $5 AND EXISTS (SELECT 1 FROM "studio_ops"."invoices__contacts" AS j WHERE j._from = t._id AND j._to = $6) AND (NOT EXISTS (SELECT 1 FROM "studio_ops"."invoices__contacts" AS j WHERE j._from = t._id)) AND t._id = ANY($7))
        $1 = TextArray(["Draft", "Paid"])
        $2 = Text("Sent")
        $3 = Text("usr_me0001")
        $4 = TextArray(["usr_me0001", "usr_other1"])
        $5 = Text("rec_1")
        $6 = Text("rec_2")
        $7 = TextArray(["rec_1", "rec_2"])
        "#);
    }

    #[test]
    fn multi_selects_match_any_all_or_none_of_their_options() {
        assert_snapshot!(compiled(json!({ "and": [
            { "fld_tags": { "hasAny": ["Urgent", "Travel"] } },
            { "fld_tags": { "hasAll": ["Urgent"] } },
            { "fld_tags": { "hasNone": ["Software"] } },
            { "fld_tags": { "hasAny": [] } },
            { "fld_tags": { "empty": true } },
        ] })), @r#"
        (t."tags" && $1::text[] AND t."tags" @> $2::text[] AND NOT coalesce(t."tags" && $3::text[], false) AND TRUE AND (coalesce(cardinality(t."tags"), 0) = 0))
        $1 = TextArray(["Urgent", "Travel"])
        $2 = TextArray(["Urgent"])
        $3 = TextArray(["Software"])
        "#);
        assert!(parse(&json!({ "fld_tags": "Urgent" }), &schema().fields, "where").is_err());
        assert!(
            parse(
                &json!({ "fld_tags": { "hasAny": "Urgent" } }),
                &schema().fields,
                "where"
            )
            .is_err()
        );
        assert!(
            parse(
                &json!({ "fld_stat": { "hasAny": ["Draft"] } }),
                &schema().fields,
                "where"
            )
            .is_err()
        );
    }

    #[test]
    fn text_in_ignores_case_and_matches_blank_for_an_empty_string() {
        assert_snapshot!(compiled(json!({ "and": [
            { "fld_name": { "in": ["INV-1", "inv-2"] } },
            { "fld_notes": { "in": ["rush", ""] } },
        ] })), @r#"
        (lower(t."name") = ANY(SELECT lower(v) FROM unnest($1::text[]) AS v) AND (lower(t."notes") = ANY(SELECT lower(v) FROM unnest($2::text[]) AS v) OR t."notes" IS NULL OR t."notes" = ''))
        $1 = TextArray(["INV-1", "inv-2"])
        $2 = TextArray(["rush", ""])
        "#);
    }

    #[test]
    fn an_empty_in_list_matches_nothing() {
        // `= ANY('{}')` is false for every row, as `{ "or": [] }` is.
        assert_snapshot!(compiled(json!({ "and": [
            { "fld_name": { "in": [] } },
            { "fld_stat": { "in": [] } },
        ] })), @r#"
        (lower(t."name") = ANY(SELECT lower(v) FROM unnest($1::text[]) AS v) AND t."status" = ANY($2))
        $1 = TextArray([])
        $2 = TextArray([])
        "#);
    }

    #[test]
    fn in_lists_are_capped() {
        let at_cap: Vec<String> = (0..MAX_IN).map(|i| format!("v{i}")).collect();
        assert!(
            parse(
                &json!({ "fld_name": { "in": at_cap } }),
                &schema().fields,
                "where"
            )
            .is_ok()
        );
        let over: Vec<String> = (0..=MAX_IN).map(|i| format!("v{i}")).collect();
        let e = error(json!({ "fld_name": { "in": over } }));
        assert_eq!(
            (e.code, e.path.as_deref()),
            ("invalid_query", Some("where.fld_name.in"))
        );
        let e = error(json!({ "fld_name": { "in": ["a", 1] } }));
        assert_eq!(e.message, "Use a list of text");
        let e = error(json!({ "fld_amt": { "in": ["1"] } }));
        assert_eq!(e.message, "Amount can't use 'in'");
    }

    #[test]
    fn on_or_before_and_after_include_the_day() {
        assert_snapshot!(compiled(json!({ "and": [
            { "fld_iss": { "onOrAfter": "2025-09-09" } },
            { "fld_iss": { "onOrBefore": "2025-09-13" } },
            { "fld_iss": { "after": "2025-09-01" } },
        ] })), @r#"
        (t."issued" >= $1::date AND t."issued" <= $2::date AND t."issued" > $3::date)
        $1 = Text("2025-09-09")
        $2 = Text("2025-09-13")
        $3 = Text("2025-09-01")
        "#);
        let e = error(json!({ "fld_iss": { "onOrAfter": "2025-09-31" } }));
        assert_eq!(e.path.as_deref(), Some("where.fld_iss.onOrAfter"));
        let e = error(json!({ "fld_amt": { "onOrAfter": 1 } }));
        assert_eq!(e.message, "Amount can't use 'onOrAfter'");
    }

    #[test]
    fn empty_groups_are_true_and_false() {
        assert_snapshot!(compiled(json!({ "and": [
            { "or": [] },
            { "and": [] },
            { "or": [{ "fld_done": false }] },
        ] })), @r#"
        (FALSE AND TRUE AND (t."done" = $1))
        $1 = Bool(false)
        "#);
    }

    #[test]
    fn errors_name_the_offending_part() {
        let e = error(json!({ "fld_nope": "x" }));
        assert_eq!(
            (e.code, e.path.as_deref()),
            ("field_not_found", Some("where.fld_nope"))
        );

        let e = error(json!({ "and": [{ "fld_amt": { "contains": "1" } }] }));
        assert_eq!(
            (e.code, e.path.as_deref()),
            ("invalid_query", Some("where.and[0].fld_amt"))
        );
        assert_eq!(e.message, "Amount can't use 'contains'");

        let e = error(json!({ "fld_amt": { "gt": "ten" } }));
        assert_eq!(e.path.as_deref(), Some("where.fld_amt.gt"));

        let e = error(json!({ "fld_iss": "2025-02-30" }));
        assert_eq!(e.path.as_deref(), Some("where.fld_iss"));

        let e = error(json!({ "fld_name": "a", "fld_amt": 1 }));
        assert_eq!(e.path.as_deref(), Some("where"));

        let e = error(json!({ "fld_amt": { "gt": 1, "lt": 2 } }));
        assert_eq!(e.path.as_deref(), Some("where.fld_amt"));

        let e = error(json!({ "and": {} }));
        assert_eq!(e.path.as_deref(), Some("where.and"));

        let e = error(json!({ "id": { "contains": "x" } }));
        assert_eq!(e.message, "Record ID can't use 'contains'");

        let e = error(json!({ "fld_done": null }));
        assert_eq!(e.code, "invalid_query");

        let mut deep = json!({ "fld_done": true });
        for _ in 0..10 {
            deep = json!({ "and": [deep] });
        }
        assert_eq!(error(deep).code, "invalid_query");
    }

    #[test]
    fn dates_must_be_real_days() {
        assert!(is_date("2024-02-29"));
        assert!(!is_date("2025-02-29"));
        assert!(!is_date("2025-13-01"));
        assert!(!is_date("2025-1-01"));
    }

    #[test]
    fn dropping_a_field_keeps_the_rest_of_the_filter() {
        let w = json!({ "and": [
            { "fld_a": 1 },
            { "or": [{ "fld_b": 2 }, { "fld_a": 3 }] },
            { "or": [{ "fld_a": 4 }] },
        ] });
        assert_eq!(
            without_field(&w, "fld_a"),
            Some(json!({ "and": [{ "or": [{ "fld_b": 2 }] }] }))
        );
        assert_eq!(without_field(&json!({ "fld_a": 1 }), "fld_a"), None);
        assert_eq!(
            without_field(&json!({ "fld_b": 1 }), "fld_a"),
            Some(json!({ "fld_b": 1 }))
        );
    }
}
