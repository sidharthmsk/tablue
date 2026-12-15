//! Built-in fields (#143): who made a record and when, from the columns every
//! user table has. They are named with a leading `@`, which no field ID has,
//! so they can't be confused with a field a person called "Created at".

use serde_json::Value;
use sqlx::{Row, postgres::PgRow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    /// `_created_at`, read as RFC 3339 in UTC.
    CreatedAt,
    /// `_created_by`, the user who made the record (null for psql inserts and
    /// form submissions). Filters may also name the access token that made
    /// it, which `_created_token` records.
    CreatedBy,
}

/// What every built-in's name starts with.
pub const PREFIX: char = '@';

/// An access token's ID, as `_created_token` holds it.
pub const TOKEN_PREFIX: &str = "tok_";

impl Builtin {
    pub const ALL: [Builtin; 2] = [Builtin::CreatedAt, Builtin::CreatedBy];

    pub fn name(self) -> &'static str {
        match self {
            Self::CreatedAt => "@createdAt",
            Self::CreatedBy => "@createdBy",
        }
    }

    /// The built-in `key` names, ignoring case: `@createdat` works too.
    pub fn parse(key: &str) -> Option<Builtin> {
        Self::ALL
            .into_iter()
            .find(|b| b.name().eq_ignore_ascii_case(key))
    }

    /// What a record query selects; [`Builtin::decode`] reads it back.
    pub fn select_expr(self) -> &'static str {
        match self {
            Self::CreatedAt => {
                "to_char(t._created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')"
            }
            Self::CreatedBy => "t._created_by",
        }
    }

    pub fn decode(self, row: &PgRow, i: usize) -> sqlx::Result<Value> {
        Ok(row
            .try_get::<Option<String>, _>(i)?
            .map_or(Value::Null, Value::String))
    }

    /// What ORDER BY uses, or None when it can't sort.
    pub fn sort_expr(self) -> Option<&'static str> {
        match self {
            Self::CreatedAt => Some("t._created_at"),
            Self::CreatedBy => None,
        }
    }
}

/// The error for a key that starts with `@` but names no built-in.
pub fn unknown(key: &str) -> String {
    let names: Vec<&str> = Builtin::ALL.iter().map(|b| b.name()).collect();
    format!(
        "No built-in field '{key}'. The built-ins are {}",
        names.join(" and ")
    )
}

/// `YYYY-MM-DDTHH:MM[:SS[.fraction]]` with `Z` or a `±HH:MM` offset: a moment
/// Postgres reads the same way whatever its time zone.
pub fn is_timestamp(s: &str) -> bool {
    if !s.is_ascii() {
        return false;
    }
    let b = s.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|p| p.iter().all(u8::is_ascii_digit));
    if b.len() < 17 || !(b[10] == b'T' || b[10] == b't' || b[10] == b' ') {
        return false;
    }
    if !super::filter::is_date(&s[..10]) || !digits(11..13) || b[13] != b':' || !digits(14..16) {
        return false;
    }
    let mut i = 16;
    if b.get(i) == Some(&b':') {
        if !digits(i + 1..i + 3) {
            return false;
        }
        i += 3;
        if b.get(i) == Some(&b'.') {
            let start = i + 1;
            i = start;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if i == start {
                return false;
            }
        }
    }
    let (h, m) = (&s[11..13], &s[14..16]);
    if h > "23" || m > "59" || (i > 16 && &s[17..19] > "59") {
        return false;
    }
    match &b[i..] {
        [b'Z' | b'z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => {
            [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit())
                && [*h1, *h2] <= *b"14"
                && *m1 <= b'5'
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse_ignoring_case() {
        assert_eq!(Builtin::parse("@createdAt"), Some(Builtin::CreatedAt));
        assert_eq!(Builtin::parse("@CREATEDBY"), Some(Builtin::CreatedBy));
        assert_eq!(Builtin::parse("createdAt"), None);
        assert_eq!(Builtin::parse("Created at"), None);
    }

    #[test]
    fn timestamps_need_a_zone() {
        for ok in [
            "2026-11-12T08:00:00Z",
            "2026-11-12T08:00Z",
            "2026-11-12T08:00:00.123456Z",
            "2026-11-12T08:00:00+05:30",
            "2026-11-12 23:59:59-08:00",
        ] {
            assert!(is_timestamp(ok), "{ok}");
        }
        for bad in [
            "2026-11-12",
            "2026-11-12T08:00:00",
            "2026-11-31T08:00:00Z",
            "2026-11-12T24:00:00Z",
            "2026-11-12T08:60Z",
            "2026-11-12T08:00:00.Z",
            "2026-11-12T08:00:00+5:30",
            "2026-11-12T08:00:00Zjunk",
            "2026-11-12T08:00:00+15:00",
            "2026-11-12T08:00:00+05:60",
        ] {
            assert!(!is_timestamp(bad), "{bad}");
        }
    }
}
