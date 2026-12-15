//! Changing a field's type, or a link between one record and many.
//!
//! Each conversion is one SQL expression from the old value to the new one,
//! NULL where the old value doesn't convert. The dry run counts non-empty old
//! values that end up empty. Applying uses `ALTER COLUMN … TYPE … USING` when
//! it can, and a staging column when the expression needs a subquery (user
//! names, link titles, user lookups), which Postgres doesn't allow in USING.

use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    color::TagColor,
    ddl::{TableMeta, column_names, exec, field, ident, relation_names},
    error::{ApiError, ApiResult},
    ids,
    meta::{self, Choice, Field, FieldOptions, FieldType},
    naming,
};

/// Email, phone and URL values, in Postgres regex syntax.
pub const EMAIL: &str = "^[^[:space:]@]+@[^[:space:]@]+$";
pub const PHONE: &str = "^[+(]?[0-9][0-9 ().-]{0,38}[0-9]$";
pub const URL: &str = "^(https?://)?[^[:space:]/]+[.][^[:space:]]+$";

const TRUE_WORDS: &str = "'true', 'yes', 'y', '1', 'checked', 'x'";
const FALSE_WORDS: &str = "'false', 'no', 'n', '0', 'unchecked'";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    Number,
    Date,
    DateTime,
    Checkbox,
    User,
    LinkOne,
    LinkMany,
    /// A multi select's text[] of option names.
    Tags,
}

fn kind(t: FieldType, options: &FieldOptions) -> Kind {
    match t {
        FieldType::Number | FieldType::Currency => Kind::Number,
        FieldType::Date => Kind::Date,
        FieldType::DateTime => Kind::DateTime,
        FieldType::Checkbox => Kind::Checkbox,
        FieldType::User => Kind::User,
        FieldType::MultiSelect => Kind::Tags,
        FieldType::Link if options.is_single_link() => Kind::LinkOne,
        FieldType::Link => Kind::LinkMany,
        _ => Kind::Text,
    }
}

/// Where a linked record's title comes from.
struct Link {
    target: String,
    junction: String,
    title: Field,
}

/// SQL for reading the old value inside a statement over the user table.
struct Source {
    kind: Kind,
    column: String,
    /// The row alias, `t` in statements that have subqueries; none in `USING`.
    alias: Option<&'static str>,
    link: Option<Link>,
    /// The old field's time zone, as a SQL literal.
    zone: String,
    /// The new field's time zone, for conversions into date and time.
    to_zone: String,
    /// A single select, whose whole value is one option name.
    select: bool,
}

impl Source {
    async fn load(
        conn: &mut PgConnection,
        table: &TableMeta,
        f: &Field,
        to: &FieldOptions,
    ) -> ApiResult<Self> {
        let kind = kind(f.field_type, &f.options);
        let link = if matches!(kind, Kind::LinkOne | Kind::LinkMany) {
            let target = field::link_target(conn, table, &f.options).await?;
            let title = meta::fields_of(&mut *conn, &target.id)
                .await?
                .into_iter()
                .find(|t| t.primary)
                .ok_or_else(ApiError::internal)?;
            Some(Link {
                target: target.qualified(),
                junction: table.relation(&f.db_name),
                title,
            })
        } else {
            None
        };
        Ok(Self {
            kind,
            column: f.db_name.clone(),
            alias: Some("t"),
            link,
            zone: f.options.zone_sql(),
            to_zone: to.zone_sql(),
            select: f.field_type == FieldType::SingleSelect,
        })
    }

    fn col(&self) -> String {
        match self.alias {
            Some(a) => format!("{a}.{}", ident(&self.column)),
            None => ident(&self.column),
        }
    }

    fn link(&self) -> &Link {
        self.link.as_ref().expect("link sources carry their target")
    }

    fn needs_subquery(&self) -> bool {
        matches!(self.kind, Kind::User | Kind::LinkOne | Kind::LinkMany)
    }

    /// The old value as text, NULL when empty.
    fn text(&self) -> String {
        let col = self.col();
        match self.kind {
            Kind::Text => format!("NULLIF({col}, '')"),
            Kind::Number => format!("trim_scale({col})::text"),
            Kind::Date => format!("to_char({col}, 'YYYY-MM-DD')"),
            Kind::DateTime => format!(
                "to_char({col} AT TIME ZONE {}, 'YYYY-MM-DD HH24:MI')",
                self.zone
            ),
            Kind::Checkbox => format!("CASE WHEN {col} THEN 'true' ELSE 'false' END"),
            Kind::Tags => format!("NULLIF(array_to_string({col}, ', '), '')"),
            Kind::User => format!("(SELECT u.name FROM tabula.users u WHERE u.id = {col})"),
            Kind::LinkOne => {
                let l = self.link();
                format!(
                    "(SELECT {} FROM {} x WHERE x._id = {col})",
                    title_text(&l.title),
                    l.target
                )
            }
            Kind::LinkMany => {
                let l = self.link();
                format!(
                    "(SELECT string_agg({}, ', ' ORDER BY j._order, j._to)
                      FROM {} j JOIN {} x ON x._id = j._to WHERE j._from = t._id)",
                    title_text(&l.title),
                    l.junction,
                    l.target
                )
            }
        }
    }

    /// True where the old value isn't empty. Unchecked counts as empty.
    fn non_empty(&self) -> String {
        let col = self.col();
        match self.kind {
            Kind::Text => format!("({col} <> '')"),
            Kind::Checkbox => col,
            Kind::Tags => format!("(coalesce(cardinality({col}), 0) > 0)"),
            Kind::LinkMany => format!(
                "EXISTS (SELECT 1 FROM {} j WHERE j._from = t._id)",
                self.link().junction
            ),
            _ => format!("({col} IS NOT NULL)"),
        }
    }
}

/// A linked record's title as text: its table's primary field, aliased `x`.
fn title_text(primary: &Field) -> String {
    Source {
        kind: kind(primary.field_type, &primary.options),
        column: primary.db_name.clone(),
        alias: Some("x"),
        link: None,
        zone: primary.options.zone_sql(),
        to_zone: primary.options.zone_sql(),
        select: false,
    }
    .text()
}

fn matching(text: &str, pattern: &str) -> String {
    format!("CASE WHEN btrim({text}) ~ '{pattern}' THEN btrim({text}) END")
}

/// A user by ID, email or name, ignoring case for the last two.
fn user_lookup(text: &str) -> String {
    let v = format!("btrim({text})");
    format!(
        "(SELECT u.id FROM tabula.users u
          WHERE u.id = {v} OR lower(u.email) = lower({v}) OR lower(u.name) = lower({v})
          ORDER BY u.id = {v} DESC, lower(u.email) = lower({v}) DESC, u.created_at, u.id
          LIMIT 1)"
    )
}

/// The new value for `to`, NULL where the old one doesn't convert.
fn expr(src: &Source, to: FieldType) -> String {
    use FieldType as T;
    let col = src.col();
    let text = src.text();
    match (to, src.kind) {
        (T::Text | T::LongText, Kind::Text) => col,
        (T::Text | T::LongText, _) => text,
        (T::SingleSelect, Kind::Tags) => format!("{col}[1]"),
        (T::SingleSelect, _) => format!("NULLIF(btrim({text}), '')"),
        (T::MultiSelect, Kind::Tags) => col,
        (T::MultiSelect, _) if src.select => {
            format!("CASE WHEN btrim({col}) <> '' THEN ARRAY[btrim({col})] END")
        }
        // Comma-separated names, trimmed, each kept once in the order it first appears.
        (T::MultiSelect, _) => format!(
            "(SELECT array_agg(s.v ORDER BY s.n) FROM (
               SELECT btrim(e.v) AS v, min(e.n) AS n
               FROM unnest(string_to_array({text}, ',')) WITH ORDINALITY AS e(v, n)
               WHERE btrim(e.v) <> '' GROUP BY 1) s)"
        ),
        (T::Email, _) => matching(&text, EMAIL),
        (T::Phone, _) => matching(&text, PHONE),
        (T::Url, _) => matching(&text, URL),
        (T::Number | T::Currency, Kind::Number) => col,
        (T::Number | T::Currency, Kind::Checkbox) => format!("CASE WHEN {col} THEN 1 ELSE 0 END"),
        (T::Number | T::Currency, Kind::Date | Kind::DateTime) => "NULL::numeric".to_owned(),
        (T::Number | T::Currency, _) => format!("tabula.to_numeric_or_null({text})"),
        (T::Date, Kind::Date) => col,
        // The day it is in the old field's zone.
        (T::Date, Kind::DateTime) => format!("({col} AT TIME ZONE {})::date", src.zone),
        (T::Date, Kind::Number | Kind::Checkbox) => "NULL::date".to_owned(),
        (T::Date, _) => format!("tabula.to_date_or_null({text})"),
        (T::DateTime, Kind::DateTime) => col,
        // Midnight in the new field's zone.
        (T::DateTime, Kind::Date) => format!("({col}::timestamp AT TIME ZONE {})", src.to_zone),
        (T::DateTime, Kind::Number | Kind::Checkbox) => "NULL::timestamptz".to_owned(),
        (T::DateTime, _) => format!("tabula.to_timestamptz_or_null({text}, {})", src.to_zone),
        (T::Checkbox, Kind::Checkbox) => col,
        (T::Checkbox, Kind::Number) => format!("({col} <> 0)"),
        (T::Checkbox, Kind::Text) => format!(
            "CASE WHEN lower(btrim({text})) IN ({TRUE_WORDS}) THEN true
                  WHEN lower(btrim({text})) IN ({FALSE_WORDS}) THEN false END"
        ),
        (T::Checkbox, _) => format!("({text} IS NOT NULL)"),
        (T::User, Kind::User) => col,
        (T::User, _) => user_lookup(&text),
        (T::Link, _) => unreachable!("check() refuses conversions into links"),
        (T::Attachment, _) => unreachable!("check() refuses conversions into attachments"),
    }
}

/// What gets written: checkboxes are never NULL.
fn stored(src: &Source, to: FieldType) -> String {
    let e = expr(src, to);
    if to == FieldType::Checkbox {
        format!("coalesce({e}, false)")
    } else {
        e
    }
}

/// True where the written value is empty.
fn ends_empty(src: &Source, to: FieldType) -> String {
    if to == FieldType::Checkbox {
        format!("NOT {}", stored(src, to))
    } else {
        format!("({}) IS NULL", expr(src, to))
    }
}

/// Refuses changes Tabula doesn't support.
pub fn check(f: &Field, to: FieldType, options: &FieldOptions) -> ApiResult<()> {
    if (to == FieldType::Attachment) != (f.field_type == FieldType::Attachment) {
        return Err(ApiError::invalid_value(
            "type",
            "Attachment fields can't change type, and other fields can't become attachments. Add a new field instead.",
        ));
    }
    if to == FieldType::Link && f.field_type != FieldType::Link {
        return Err(ApiError::invalid_value(
            "type",
            "Fields can't be converted into links. Add a link field instead.",
        ));
    }
    if to == FieldType::Link && options.link_table_id != f.options.link_table_id {
        return Err(ApiError::invalid_value(
            "options.linkTableId",
            "A link can't change tables. Add a new link field instead.",
        ));
    }
    if f.primary && !to.can_be_primary() {
        return Err(ApiError::invalid_value(
            "type",
            "The primary field must be text, number, date, email, phone or URL",
        ));
    }
    Ok(())
}

/// How many non-empty values the change would leave empty.
pub async fn preview(
    conn: &mut PgConnection,
    table: &TableMeta,
    f: &Field,
    to: FieldType,
    options: &FieldOptions,
) -> ApiResult<u32> {
    let q = table.qualified();
    let count: i64 = if f.field_type != to {
        let src = Source::load(conn, table, f, options).await?;
        sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT count(*) FROM {q} t WHERE {} AND {}",
            src.non_empty(),
            ends_empty(&src, to)
        )))
        .fetch_one(&mut *conn)
        .await?
    } else if matches!(to, FieldType::SingleSelect | FieldType::MultiSelect) {
        let deleted: Vec<String> = field::choice_changes(
            f.options.choices.as_deref().unwrap_or_default(),
            options.choices.as_deref().unwrap_or_default(),
        )
        .into_iter()
        .filter_map(|(old, new)| new.is_none().then_some(old))
        .collect();
        let test = if to == FieldType::MultiSelect {
            "&&"
        } else {
            "= ANY"
        };
        sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT count(*) FROM {q} WHERE {} {test}($1)",
            ident(&f.db_name)
        )))
        .bind(&deleted)
        .fetch_one(&mut *conn)
        .await?
    } else if to == FieldType::Link && field::is_junction(f) && options.is_single_link() {
        sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT count(*) FROM (SELECT 1 FROM {} GROUP BY _from HAVING count(*) > 1) s",
            table.relation(&f.db_name)
        )))
        .fetch_one(&mut *conn)
        .await?
    } else {
        0
    };
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Applies the change and saves the field's type, options and db_name.
/// `options` must already be normalised for `to`.
pub async fn apply(
    conn: &mut PgConnection,
    table: &TableMeta,
    f: &mut Field,
    to: FieldType,
    mut options: FieldOptions,
) -> ApiResult<()> {
    if f.field_type == to {
        if matches!(to, FieldType::SingleSelect | FieldType::MultiSelect) {
            let changes = field::choice_changes(
                f.options.choices.as_deref().unwrap_or_default(),
                options.choices.as_deref().unwrap_or_default(),
            );
            field::apply_choice_changes(conn, table, to, &f.db_name, &changes).await?;
        } else if to == FieldType::Link && f.options.is_single_link() != options.is_single_link() {
            f.db_name = relink(conn, table, f, options.is_single_link()).await?;
        }
    } else {
        if matches!(to, FieldType::SingleSelect | FieldType::MultiSelect) {
            let given = options.choices.take().unwrap_or_default();
            options.choices = Some(merge_choices(conn, table, f, to, given).await?);
        }
        f.db_name = change_type(conn, table, f, to, &options).await?;
    }
    sqlx::query("UPDATE tabula.fields SET type = $2, options = $3, db_name = $4 WHERE id = $1")
        .bind(&f.id)
        .bind(to.as_str())
        .bind(sqlx::types::Json(&options))
        .bind(&f.db_name)
        .execute(&mut *conn)
        .await?;
    f.field_type = to;
    f.options = options;
    Ok(())
}

/// Rewrites the column for a new type. Returns the db_name it ends up with.
async fn change_type(
    conn: &mut PgConnection,
    table: &TableMeta,
    f: &Field,
    to: FieldType,
    options: &FieldOptions,
) -> ApiResult<String> {
    let q = table.qualified();
    let mut src = Source::load(conn, table, f, options).await?;

    if src.needs_subquery() || matches!(to, FieldType::User | FieldType::MultiSelect) {
        // USING can't hold subqueries: fill a new column, then swap it in.
        let staging = ident("_tabula_new");
        exec(
            conn,
            format!(
                "ALTER TABLE {q} ADD COLUMN {staging} {}",
                field::column_def(to, None)
            ),
        )
        .await?;
        exec(
            conn,
            format!("UPDATE {q} AS t SET {staging} = {}", stored(&src, to)),
        )
        .await?;
        let name = if src.kind == Kind::LinkMany {
            exec(conn, format!("DROP TABLE {}", table.relation(&f.db_name))).await?;
            naming::unique(
                &naming::slug(&f.name, "field"),
                &column_names(conn, table).await?,
            )
        } else {
            exec(
                conn,
                format!("ALTER TABLE {q} DROP COLUMN {}", ident(&f.db_name)),
            )
            .await?;
            f.db_name.clone()
        };
        exec(
            conn,
            format!(
                "ALTER TABLE {q} RENAME COLUMN {staging} TO {}",
                ident(&name)
            ),
        )
        .await?;
        return Ok(name);
    }

    src.alias = None;
    let c = ident(&f.db_name);
    let value = stored(&src, to);
    let mut steps = Vec::new();
    if f.field_type == FieldType::Checkbox {
        steps.push(format!("ALTER COLUMN {c} DROP DEFAULT"));
        steps.push(format!("ALTER COLUMN {c} DROP NOT NULL"));
    }
    if value != src.col() || field::base_type(f.field_type) != field::base_type(to) {
        steps.push(format!(
            "ALTER COLUMN {c} TYPE {} USING {value}",
            field::base_type(to)
        ));
    }
    if to == FieldType::Checkbox {
        steps.push(format!("ALTER COLUMN {c} SET DEFAULT false"));
        steps.push(format!("ALTER COLUMN {c} SET NOT NULL"));
    }
    if !steps.is_empty() {
        exec(conn, format!("ALTER TABLE {q} {}", steps.join(", "))).await?;
    }
    Ok(f.db_name.clone())
}

/// Choices for a field becoming a select: the ones given, then each other
/// distinct value in the order it first appears.
async fn merge_choices(
    conn: &mut PgConnection,
    table: &TableMeta,
    f: &Field,
    to: FieldType,
    mut choices: Vec<Choice>,
) -> ApiResult<Vec<Choice>> {
    let src = Source::load(conn, table, f, &FieldOptions::default()).await?;
    // First seen wins: by record order, then by place in a record's list.
    let rows = match to {
        FieldType::MultiSelect => format!(
            "SELECT u.v, t._order, u.n FROM {} t, unnest({}) WITH ORDINALITY AS u(v, n)",
            table.qualified(),
            expr(&src, to)
        ),
        _ => format!(
            "SELECT {} AS v, t._order, 1 AS n FROM {} t",
            expr(&src, to),
            table.qualified()
        ),
    };
    let values: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT v FROM (SELECT v, row_number() OVER (ORDER BY _order, n) AS r FROM ({rows}) s) s
         WHERE v IS NOT NULL GROUP BY v ORDER BY min(r) LIMIT {}",
        field::MAX_CHOICES + 1
    )))
    .fetch_all(&mut *conn)
    .await?;
    for name in values {
        if !choices.iter().any(|c| c.name == name) {
            let color = TagColor::PALETTE[choices.len() % TagColor::PALETTE.len()];
            choices.push(Choice {
                id: Some(ids::new_id("cho", 6)),
                name,
                color,
            });
        }
    }
    if choices.len() > field::MAX_CHOICES {
        return Err(ApiError::invalid_value(
            "type",
            "This field has more than 200 different values, too many for a select",
        ));
    }
    Ok(choices)
}

/// Moves a link's values between a column (one record) and a junction table
/// (many). Going to one keeps each record's first link. Returns the new db_name.
async fn relink(
    conn: &mut PgConnection,
    table: &TableMeta,
    f: &Field,
    single: bool,
) -> ApiResult<String> {
    let target = field::link_target(conn, table, &f.options).await?;
    let q = table.qualified();
    if single {
        let column = naming::unique(
            &naming::slug(&f.name, "field"),
            &column_names(conn, table).await?,
        );
        let c = ident(&column);
        let junction = table.relation(&f.db_name);
        exec(
            conn,
            format!(
                "ALTER TABLE {q} ADD COLUMN {c} {}",
                field::column_def(FieldType::Link, Some(&target))
            ),
        )
        .await?;
        exec(
            conn,
            format!(
                "UPDATE {q} AS t SET {c} = (
                   SELECT j._to FROM {junction} j WHERE j._from = t._id ORDER BY j._order, j._to LIMIT 1)
                 WHERE EXISTS (SELECT 1 FROM {junction} j WHERE j._from = t._id)"
            ),
        )
        .await?;
        exec(conn, format!("DROP TABLE {junction}")).await?;
        field::ensure_index(conn, table, &column).await?;
        Ok(column)
    } else {
        let name = naming::unique(
            &naming::junction(&table.db_name, &f.db_name),
            &relation_names(conn, &table.schema).await?,
        );
        field::create_junction(conn, table, &name, &target).await?;
        let c = ident(&f.db_name);
        exec(
            conn,
            format!(
                "INSERT INTO {} (_from, _to, _order) SELECT _id, {c}, 0 FROM {q} WHERE {c} IS NOT NULL",
                table.relation(&name)
            ),
        )
        .await?;
        exec(conn, format!("ALTER TABLE {q} DROP COLUMN {c}")).await?;
        Ok(name)
    }
}
