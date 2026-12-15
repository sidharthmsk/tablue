//! Adding, renaming and deleting fields, and the options each type carries.

use std::collections::HashSet;

use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    ddl::{Lock, TableMeta, column_names, exec, ident, lock_table, relation_names},
    error::{ApiError, ApiResult, name_taken_on},
    ids,
    meta::{self, Choice, Field, FieldOptions, FieldType},
    naming,
    records::values::{self, Bound},
};

pub const MAX_CHOICES: usize = 200;

/// The column's Postgres type.
pub fn base_type(t: FieldType) -> &'static str {
    match t {
        FieldType::Number | FieldType::Currency => "numeric",
        FieldType::Date => "date",
        FieldType::DateTime => "timestamptz",
        FieldType::Checkbox => "boolean",
        FieldType::MultiSelect => "text[]",
        FieldType::Attachment => "jsonb",
        _ => "text",
    }
}

/// The column definition for `ADD COLUMN`. A one-record link needs its target table.
pub fn column_def(t: FieldType, link_target: Option<&TableMeta>) -> String {
    match (t, link_target) {
        (FieldType::Checkbox, _) => "boolean NOT NULL DEFAULT false".to_owned(),
        (FieldType::User, _) => "text REFERENCES tabula.users(id) ON DELETE SET NULL".to_owned(),
        (FieldType::Link, Some(target)) => format!(
            "text REFERENCES {}(_id) ON DELETE SET NULL",
            target.qualified()
        ),
        (t, _) => base_type(t).to_owned(),
    }
}

/// Keeps only the options that apply to `t`, fills in defaults and checks them.
pub fn normalize_options(t: FieldType, given: FieldOptions) -> ApiResult<FieldOptions> {
    let mut options = match t {
        FieldType::SingleSelect | FieldType::MultiSelect => FieldOptions {
            choices: Some(normalize_choices(given.choices.unwrap_or_default())?),
            ..Default::default()
        },
        FieldType::Number => FieldOptions {
            decimals: Some(decimals(given.decimals, 0)?),
            ..Default::default()
        },
        FieldType::Currency => FieldOptions {
            currency: Some(currency(given.currency)?),
            decimals: Some(decimals(given.decimals, 2)?),
            ..Default::default()
        },
        FieldType::Link => FieldOptions {
            link_table_id: Some(given.link_table_id.ok_or_else(|| {
                ApiError::invalid_value("options.linkTableId", "Choose a table to link to")
            })?),
            single: Some(given.single.unwrap_or(false)),
            ..Default::default()
        },
        FieldType::DateTime => FieldOptions {
            time_zone: Some(time_zone(given.time_zone)?),
            ..Default::default()
        },
        _ => FieldOptions::default(),
    };
    options.default_value = default_value(t, given.default_value, &options)?;
    Ok(options)
}

/// A single select's default follows the choice it belongs to: given that
/// choice's ID, it takes the choice's new name, and goes away with a deleted
/// choice. Without an ID — an API client that names choices, or an option the
/// field hasn't saved yet — the name is kept as it is, and `normalize_options`
/// decides whether a choice answers to it.
pub fn follow_default(mut options: FieldOptions, choice_id: Option<&str>) -> FieldOptions {
    let Some(id) = choice_id else {
        return options;
    };
    if !options
        .default_value
        .as_ref()
        .is_some_and(|v| v.is_string())
    {
        return options;
    }
    options.default_value = options
        .choices
        .iter()
        .flatten()
        .find(|c| c.id.as_deref() == Some(id))
        .map(|c| Value::String(c.name.clone()));
    options
}

/// The checked value a new record starts with. A single select's default that
/// no longer names a choice is dropped, so renaming or deleting a choice
/// can't block a field update.
fn default_value(
    t: FieldType,
    given: Option<Value>,
    options: &FieldOptions,
) -> ApiResult<Option<Value>> {
    let Some(given) = given.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    // Choices are saved with their names trimmed, so a default's name must be too.
    let given = match given {
        Value::String(s) => Value::String(s.trim().to_owned()),
        other => other,
    };
    // A link to a deleted record or a deactivated user would fail every new
    // record's insert, so neither keeps a default; a multiple select has no
    // default control either, so it takes none.
    if matches!(
        t,
        FieldType::Link | FieldType::User | FieldType::MultiSelect
    ) {
        return Err(ApiError::invalid_value(
            "options.defaultValue",
            "Link, user and multiple select fields can't have a default value",
        ));
    }
    let names_a_choice = options
        .choices
        .iter()
        .flatten()
        .any(|c| Some(c.name.as_str()) == given.as_str());
    if t == FieldType::SingleSelect && !names_a_choice {
        return Ok(None);
    }
    let probe = Field {
        id: "field".into(),
        table_id: String::new(),
        name: "The default".into(),
        db_name: "field".into(),
        field_type: t,
        options: options.clone(),
        primary: false,
        order: 0.0,
        broken: false,
    };
    Ok(
        match values::parse_value(&probe, &given, "options.defaultValue")? {
            // Blank text is no default.
            Bound::Scalar(None) => None,
            _ => Some(given),
        },
    )
}

/// An IANA zone name's shape; [`check_time_zone`] asks Postgres if it exists.
fn time_zone(given: Option<String>) -> ApiResult<String> {
    let zone = given.map_or_else(|| "UTC".to_owned(), |z| z.trim().to_owned());
    let shaped = !zone.is_empty()
        && zone.len() <= 64
        && zone
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'));
    if !shaped {
        return Err(bad_zone());
    }
    Ok(zone)
}

fn bad_zone() -> ApiError {
    ApiError::invalid_value(
        "options.timeZone",
        "Use a time zone name like Asia/Kolkata or UTC",
    )
}

/// Refuses a date and time field's zone when Postgres doesn't know it.
pub async fn check_time_zone(conn: &mut PgConnection, options: &FieldOptions) -> ApiResult<()> {
    let Some(zone) = &options.time_zone else {
        return Ok(());
    };
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1) OR $1 = 'UTC'",
    )
    .bind(zone)
    .fetch_one(conn)
    .await?;
    if known { Ok(()) } else { Err(bad_zone()) }
}

fn decimals(given: Option<u8>, default: u8) -> ApiResult<u8> {
    let d = given.unwrap_or(default);
    if d > 8 {
        return Err(ApiError::invalid_value(
            "options.decimals",
            "Use 0 to 8 decimals",
        ));
    }
    Ok(d)
}

fn currency(given: Option<String>) -> ApiResult<String> {
    let code = given
        .unwrap_or_else(|| "INR".to_owned())
        .trim()
        .to_ascii_uppercase();
    if code.len() != 3 || !code.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(ApiError::invalid_value(
            "options.currency",
            "Use a three-letter currency code, like USD",
        ));
    }
    Ok(code)
}

/// Trims names, rejects empty or duplicate ones, and gives new choices IDs.
fn normalize_choices(choices: Vec<Choice>) -> ApiResult<Vec<Choice>> {
    if choices.len() > MAX_CHOICES {
        return Err(ApiError::invalid_value(
            "options.choices",
            "A select can have at most 200 options",
        ));
    }
    let mut names = HashSet::new();
    let mut seen_ids = HashSet::new();
    choices
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let path = format!("options.choices[{i}].name");
            let name = c.name.trim().to_owned();
            if name.is_empty() {
                return Err(ApiError::invalid_value(
                    &path,
                    "Enter a name for this option",
                ));
            }
            if name.chars().count() > 100 {
                return Err(ApiError::invalid_value(&path, "Use at most 100 characters"));
            }
            if !names.insert(name.clone()) {
                return Err(ApiError::invalid_value(
                    &path,
                    "Two options have the same name",
                ));
            }
            let id =
                c.id.filter(|id| !id.is_empty() && seen_ids.insert(id.clone()))
                    .unwrap_or_else(|| ids::new_id("cho", 6));
            Ok(Choice {
                id: Some(id),
                name,
                color: c.color,
            })
        })
        .collect()
}

/// What happens to stored values when a single select's choices change:
/// renamed choices map old name → new name, deleted ones → None. A deleted
/// choice whose name lives on in another choice keeps its rows.
pub fn choice_changes(old: &[Choice], new: &[Choice]) -> Vec<(String, Option<String>)> {
    old.iter()
        .filter_map(|o| {
            let kept = new.iter().find(|n| o.id.is_some() && n.id == o.id);
            match kept {
                Some(n) if n.name == o.name => None,
                Some(n) => Some((o.name.clone(), Some(n.name.clone()))),
                None if new.iter().any(|n| n.name == o.name) => None,
                None => Some((o.name.clone(), None)),
            }
        })
        .collect()
}

/// Rewrites stored select values in one statement, so swapped names don't
/// collide. In a multi select, a rename onto a name the record already has
/// merges the two, and a record left with no options is empty.
pub async fn apply_choice_changes(
    conn: &mut PgConnection,
    table: &TableMeta,
    field_type: FieldType,
    column: &str,
    changes: &[(String, Option<String>)],
) -> sqlx::Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let (old, new): (Vec<String>, Vec<Option<String>>) = changes.iter().cloned().unzip();
    let c = ident(column);
    let sql = if field_type == FieldType::MultiSelect {
        format!(
            "UPDATE {} AS t SET {c} = (
               SELECT array_agg(s.v ORDER BY s.n) FROM (
                 SELECT CASE WHEN m.o IS NULL THEN e.v ELSE m.n END AS v, min(e.n) AS n
                 FROM unnest(t.{c}) WITH ORDINALITY AS e(v, n)
                 LEFT JOIN unnest($1::text[], $2::text[]) AS m(o, n) ON m.o = e.v
                 GROUP BY 1
               ) s WHERE s.v IS NOT NULL
             ) WHERE t.{c} && $1",
            table.qualified()
        )
    } else {
        format!(
            "UPDATE {} AS t SET {c} = (
               SELECT m.n FROM unnest($1::text[], $2::text[]) AS m(o, n) WHERE m.o = t.{c}
             ) WHERE t.{c} = ANY($1)",
            table.qualified()
        )
    };
    sqlx::query(AssertSqlSafe(sql))
        .bind(&old)
        .bind(&new)
        .execute(conn)
        .await?;
    Ok(())
}

/// Links to many records keep their values in a junction table, not a column.
pub fn is_junction(field: &Field) -> bool {
    field.field_type == FieldType::Link && !field.options.is_single_link()
}

/// The table a link points at: share-locked, so it can't be deleted until
/// this transaction ends, and in the same project.
pub async fn link_target(
    conn: &mut PgConnection,
    table: &TableMeta,
    options: &FieldOptions,
) -> ApiResult<TableMeta> {
    let id = options.link_table_id.as_deref().unwrap_or_default();
    if id == table.id {
        return Ok(table.clone());
    }
    let target = match lock_table(conn, id, Lock::Share).await {
        Err(err) if err.code == "not_found" => {
            return Err(ApiError::invalid_value(
                "options.linkTableId",
                "That table no longer exists",
            ));
        }
        other => other?,
    };
    if target.project_id != table.project_id {
        return Err(ApiError::invalid_value(
            "options.linkTableId",
            "Link to a table in the same project",
        ));
    }
    Ok(target)
}

/// The junction table for a link from `table` to many records of `target`.
pub async fn create_junction(
    conn: &mut PgConnection,
    table: &TableMeta,
    name: &str,
    target: &TableMeta,
) -> sqlx::Result<()> {
    let j = table.relation(name);
    exec(
        conn,
        format!(
            "CREATE TABLE {j} (
               _from  text NOT NULL REFERENCES {from}(_id) ON DELETE CASCADE,
               _to    text NOT NULL REFERENCES {to}(_id) ON DELETE CASCADE,
               _order double precision NOT NULL,
               PRIMARY KEY (_from, _to)
             )",
            from = table.qualified(),
            to = target.qualified()
        ),
    )
    .await?;
    exec(conn, format!("CREATE INDEX ON {j} (_to)")).await?;
    crate::events::triggers::install(conn, &j, &table.id, true).await
}

/// Creates the column (or junction table) for a new field and returns its db_name.
async fn create_storage(
    conn: &mut PgConnection,
    table: &TableMeta,
    name: &str,
    field_type: FieldType,
    options: &FieldOptions,
) -> ApiResult<String> {
    let column = naming::unique(
        &naming::slug(name, "field"),
        &column_names(conn, table).await?,
    );
    let target = match field_type {
        FieldType::Link => Some(link_target(conn, table, options).await?),
        _ => None,
    };
    if field_type == FieldType::Link && !options.is_single_link() {
        let mut taken = relation_names(conn, &table.schema).await?;
        taken.extend(column_names(conn, table).await?);
        let junction = naming::unique(&naming::junction(&table.db_name, &column), &taken);
        create_junction(
            conn,
            table,
            &junction,
            target.as_ref().expect("links have a target"),
        )
        .await?;
        return Ok(junction);
    }
    exec(
        conn,
        format!(
            "ALTER TABLE {} ADD COLUMN {} {}",
            table.qualified(),
            ident(&column),
            column_def(field_type, target.as_ref())
        ),
    )
    .await?;
    if field_type == FieldType::Link {
        ensure_index(conn, table, &column).await?;
    }
    Ok(column)
}

const NAME_TAKEN: &str = "A field with that name already exists";

/// Adds a field after the others. `options` must already be normalised.
pub async fn add(
    conn: &mut PgConnection,
    table: &TableMeta,
    name: &str,
    field_type: FieldType,
    options: FieldOptions,
) -> ApiResult<Field> {
    let db_name = create_storage(conn, table, name, field_type, &options).await?;
    let order: f64 = sqlx::query_scalar(
        "SELECT coalesce(max(\"order\"), 0) + 1 FROM tabula.fields WHERE table_id = $1",
    )
    .bind(&table.id)
    .fetch_one(&mut *conn)
    .await?;
    let id = ids::fresh!("fld", |id| {
        let res = sqlx::query(
            "INSERT INTO tabula.fields (id, table_id, name, db_name, type, options, \"order\")
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(&table.id)
        .bind(name)
        .bind(&db_name)
        .bind(field_type.as_str())
        .bind(sqlx::types::Json(&options))
        .bind(order)
        .execute(&mut *conn)
        .await?;
        Ok::<bool, sqlx::Error>(res.rows_affected() == 1)
    })
    .map_err(name_taken_on("fields_name_key", NAME_TAKEN))?;
    Ok(meta::field(&mut *conn, &id).await?.expect("just inserted"))
}

/// Renames the field and its column. Junction tables keep their names.
pub async fn rename(
    conn: &mut PgConnection,
    table: &TableMeta,
    field: &mut Field,
    name: &str,
) -> ApiResult<()> {
    if !is_junction(field) {
        let mut taken = column_names(conn, table).await?;
        taken.remove(&field.db_name);
        let column = naming::unique(&naming::slug(name, "field"), &taken);
        if column != field.db_name {
            exec(
                conn,
                format!(
                    "ALTER TABLE {} RENAME COLUMN {} TO {}",
                    table.qualified(),
                    ident(&field.db_name),
                    ident(&column)
                ),
            )
            .await?;
            field.db_name = column;
        }
    }
    sqlx::query("UPDATE tabula.fields SET name = $2, db_name = $3 WHERE id = $1")
        .bind(&field.id)
        .bind(name)
        .bind(&field.db_name)
        .execute(&mut *conn)
        .await
        .map_err(name_taken_on("fields_name_key", NAME_TAKEN))?;
    field.name = name.to_owned();
    Ok(())
}

pub async fn set_primary(
    conn: &mut PgConnection,
    table: &TableMeta,
    field: &Field,
) -> ApiResult<()> {
    if !field.field_type.can_be_primary() {
        return Err(ApiError::invalid_value(
            "primary",
            "The primary field must be text, number, date, email, phone or URL",
        ));
    }
    // Two statements: the one-primary index is checked row by row.
    sqlx::query("UPDATE tabula.fields SET is_primary = false WHERE table_id = $1 AND is_primary")
        .bind(&table.id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("UPDATE tabula.fields SET is_primary = true WHERE id = $1")
        .bind(&field.id)
        .execute(&mut *conn)
        .await?;
    ensure_index(conn, table, &field.db_name).await?;
    Ok(())
}

/// Creates a single-column index on `column` unless one exists.
pub async fn ensure_index(
    conn: &mut PgConnection,
    table: &TableMeta,
    column: &str,
) -> sqlx::Result<()> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM pg_index i
           JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0]
           WHERE i.indrelid = to_regclass($1) AND i.indnatts = 1 AND a.attname = $2)",
    )
    .bind(table.qualified())
    .bind(column)
    .fetch_one(&mut *conn)
    .await?;
    if !exists {
        exec(
            conn,
            format!("CREATE INDEX ON {} ({})", table.qualified(), ident(column)),
        )
        .await?;
    }
    Ok(())
}

/// Drops the field's column (or junction table), its metadata, and its place in views and app grants.
pub async fn delete(conn: &mut PgConnection, table: &TableMeta, field: &Field) -> ApiResult<()> {
    let sql = if is_junction(field) {
        format!("DROP TABLE IF EXISTS {}", table.relation(&field.db_name))
    } else {
        format!(
            "ALTER TABLE {} DROP COLUMN IF EXISTS {}",
            table.qualified(),
            ident(&field.db_name)
        )
    };
    exec(conn, sql).await?;
    sqlx::query("DELETE FROM tabula.fields WHERE id = $1")
        .bind(&field.id)
        .execute(&mut *conn)
        .await?;
    meta::forget_field_in_views(conn, &table.id, &field.id).await?;
    sqlx::query(
        "UPDATE tabula.app_grants SET fields = array_remove(fields, $1) WHERE table_id = $2",
    )
    .bind(&field.id)
    .bind(&table.id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::TagColor;

    fn choice(id: &str, name: &str) -> Choice {
        Choice {
            id: Some(id.to_owned()),
            name: name.to_owned(),
            color: TagColor::Blue,
        }
    }

    fn change(old: &str, new: Option<&str>) -> (String, Option<String>) {
        (old.to_owned(), new.map(str::to_owned))
    }

    #[test]
    fn unchanged_choices_change_nothing() {
        let old = [choice("a", "Todo"), choice("b", "Done")];
        assert!(choice_changes(&old, &old).is_empty());
    }

    #[test]
    fn renames_map_old_names_to_new() {
        let old = [choice("a", "Todo"), choice("b", "Done")];
        let new = [choice("a", "To do"), choice("b", "Done")];
        assert_eq!(choice_changes(&old, &new), [change("Todo", Some("To do"))]);
    }

    #[test]
    fn swapped_names_map_both_ways() {
        let old = [choice("a", "Low"), choice("b", "High")];
        let new = [choice("a", "High"), choice("b", "Low")];
        assert_eq!(
            choice_changes(&old, &new),
            [change("Low", Some("High")), change("High", Some("Low"))]
        );
    }

    #[test]
    fn deleted_choices_clear_their_values() {
        let old = [choice("a", "Todo"), choice("b", "Done")];
        let new = [choice("a", "Todo")];
        assert_eq!(choice_changes(&old, &new), [change("Done", None)]);
    }

    #[test]
    fn a_deleted_choice_whose_name_lives_on_keeps_its_rows() {
        let old = [choice("a", "Todo")];
        let new = [Choice {
            id: None,
            name: "Todo".into(),
            color: TagColor::Red,
        }];
        assert!(choice_changes(&old, &new).is_empty());
    }

    #[test]
    fn new_choices_change_nothing() {
        let old = [choice("a", "Todo")];
        let new = [choice("a", "Todo"), choice("c", "Blocked")];
        assert!(choice_changes(&old, &new).is_empty());
    }

    fn with_default(names: &[(&str, &str)], default: &str) -> FieldOptions {
        FieldOptions {
            choices: Some(names.iter().map(|(id, name)| choice(id, name)).collect()),
            default_value: Some(Value::String(default.to_owned())),
            ..Default::default()
        }
    }

    fn name_of(options: &FieldOptions) -> Option<&str> {
        options.default_value.as_ref().and_then(Value::as_str)
    }

    #[test]
    fn a_renamed_choice_takes_its_default_along() {
        let new = with_default(&[("a", "To do"), ("b", "Done")], "Draft");
        let options = follow_default(new, Some("a"));
        assert_eq!(name_of(&options), Some("To do"));
    }

    #[test]
    fn a_deleted_choice_takes_its_default_with_it() {
        let new = with_default(&[("b", "Done")], "Draft");
        assert_eq!(follow_default(new, Some("a")).default_value, None);
    }

    #[test]
    fn a_deleted_choice_does_not_pass_its_default_to_a_choice_that_takes_its_name() {
        let new = with_default(&[("b", "Draft")], "Draft");
        assert_eq!(follow_default(new, Some("a")).default_value, None);
    }

    #[test]
    fn a_default_with_no_choice_id_keeps_its_name() {
        let new = with_default(&[("b", "Draft")], "Draft");
        assert_eq!(name_of(&follow_default(new, None)), Some("Draft"));
        // A field that stopped being a single select keeps what was typed.
        let text = FieldOptions {
            default_value: Some(Value::String("Draft".into())),
            ..Default::default()
        };
        assert_eq!(name_of(&follow_default(text, None)), Some("Draft"));
    }
}
