//! Postgres names for projects, tables and fields, derived from display names.

use std::collections::HashSet;

use crate::error::ApiError;

/// Postgres truncates identifiers longer than this many bytes.
pub const MAX_IDENT: usize = 63;

/// Trims a display name and checks it's 1 to 100 characters.
pub fn display_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid_value("name", "Enter a name"));
    }
    if name.chars().count() > 100 {
        return Err(ApiError::invalid_value(
            "name",
            "Use at most 100 characters",
        ));
    }
    Ok(name.to_owned())
}

/// snake_case ASCII for `name`: lowercase letters and digits joined by single
/// underscores, starting with a letter, at most 63 bytes. Other scripts are
/// transliterated ("Café" → "cafe"). A name with nothing usable becomes
/// `fallback`; one starting with a digit gets `fallback_` in front.
pub fn slug(name: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for ch in deunicode::deunicode(name).chars() {
        if ch.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('_');
            }
            gap = false;
            out.push(ch.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    if out.is_empty() {
        return fallback.to_owned();
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out = format!("{fallback}_{out}");
    }
    shorten(&mut out, MAX_IDENT);
    out
}

/// Schema name for a project. Postgres reserves names starting with `pg_`.
pub fn schema_slug(name: &str) -> String {
    let mut s = slug(name, "project");
    if s.starts_with("pg_") {
        s = format!("project_{s}");
        shorten(&mut s, MAX_IDENT);
    }
    s
}

/// Junction table for a link to many records: `<table>__<field>`.
pub fn junction(table: &str, field: &str) -> String {
    let mut s = format!("{table}__{field}");
    shorten(&mut s, MAX_IDENT);
    s
}

/// `base` if it's free, otherwise `base_2`, `base_3`…, shortened to fit 63 bytes.
pub fn unique(base: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| {
            let suffix = format!("_{n}");
            let mut stem = base.to_owned();
            shorten(&mut stem, MAX_IDENT - suffix.len());
            stem + &suffix
        })
        .find(|candidate| !taken.contains(candidate))
        .expect("some suffix is free")
}

/// Cuts an ASCII name to `max` bytes without leaving a trailing underscore.
fn shorten(s: &mut String, max: usize) {
    s.truncate(max);
    while s.ends_with('_') {
        s.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn slugs_are_snake_case_ascii() {
        assert_eq!(slug("Studio ops", "project"), "studio_ops");
        assert_eq!(slug("  Due date!! ", "field"), "due_date");
        assert_eq!(slug("Café crème", "field"), "cafe_creme");
        assert_eq!(slug("_private", "field"), "private");
        assert_eq!(slug("A--B__C", "field"), "a_b_c");
    }

    #[test]
    fn slugs_start_with_a_letter() {
        assert_eq!(slug("2024 budget", "table"), "table_2024_budget");
        assert_eq!(slug("!!!", "field"), "field");
        assert_eq!(slug("", "field"), "field");
    }

    #[test]
    fn slugs_fit_postgres_identifiers() {
        let s = slug(&"word ".repeat(30), "field");
        assert!(s.len() <= MAX_IDENT);
        assert!(!s.ends_with('_'));
    }

    #[test]
    fn schema_slugs_avoid_the_pg_prefix() {
        assert_eq!(schema_slug("PG stats"), "project_pg_stats");
        assert_eq!(schema_slug("Pages"), "pages");
    }

    #[test]
    fn clashes_get_numeric_suffixes() {
        assert_eq!(unique("status", &taken(&[])), "status");
        assert_eq!(unique("status", &taken(&["status"])), "status_2");
        assert_eq!(
            unique("status", &taken(&["status", "status_2"])),
            "status_3"
        );
    }

    #[test]
    fn suffixed_names_still_fit() {
        let base = "a".repeat(MAX_IDENT);
        let s = unique(&base, &taken(&[&base]));
        assert_eq!(s.len(), MAX_IDENT);
        assert!(s.ends_with("_2"));
    }

    #[test]
    fn junction_names_fit() {
        assert_eq!(junction("invoices", "clients"), "invoices__clients");
        assert!(junction(&"t".repeat(60), "field").len() <= MAX_IDENT);
    }

    #[test]
    fn display_names_are_trimmed_and_bounded() {
        assert_eq!(display_name("  Invoices ").unwrap(), "Invoices");
        assert_eq!(display_name("   ").unwrap_err().code, "invalid_value");
        assert!(display_name(&"x".repeat(101)).is_err());
        assert!(display_name(&"x".repeat(100)).is_ok());
    }
}
