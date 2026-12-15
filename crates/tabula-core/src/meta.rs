//! Metadata for projects, tables, fields and views, stored in the `tabula` schema.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection, PgExecutor, types::Json};
use ts_rs::TS;

use crate::{
    color::TagColor,
    ddl::field::is_junction,
    error::{ApiError, ApiResult},
    icon::ItemIcon,
    query::{
        self,
        columns::check_sortable,
        filter::{self, Where},
    },
};

#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[sqlx(try_from = "String")]
    pub color: TagColor,
    pub order: f64,
    /// A 3×3 glyph; null shows the project's default preset.
    #[sqlx(json(nullable))]
    pub icon: Option<ItemIcon>,
}

/// What every project select reads, in `Project`'s shape.
pub const PROJECT_COLUMNS: &str = "id, name, color, \"order\", icon";

#[derive(Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Table {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub order: f64,
    /// A 3×3 glyph shown next to the name; null shows the default table glyph.
    #[sqlx(json(nullable))]
    pub icon: Option<ItemIcon>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FieldType {
    Text,
    LongText,
    Number,
    Currency,
    SingleSelect,
    MultiSelect,
    Date,
    DateTime,
    Checkbox,
    Link,
    User,
    Email,
    Phone,
    Url,
    /// Files: a jsonb array of `tabula.files` ids.
    Attachment,
}

impl FieldType {
    pub const ALL: [FieldType; 15] = [
        Self::Text,
        Self::LongText,
        Self::Number,
        Self::Currency,
        Self::SingleSelect,
        Self::MultiSelect,
        Self::Date,
        Self::DateTime,
        Self::Checkbox,
        Self::Link,
        Self::User,
        Self::Email,
        Self::Phone,
        Self::Url,
        Self::Attachment,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::LongText => "longText",
            Self::Number => "number",
            Self::Currency => "currency",
            Self::SingleSelect => "singleSelect",
            Self::MultiSelect => "multiSelect",
            Self::Date => "date",
            Self::DateTime => "dateTime",
            Self::Checkbox => "checkbox",
            Self::Link => "link",
            Self::User => "user",
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Url => "url",
            Self::Attachment => "attachment",
        }
    }

    /// Types a record's title can come from.
    pub fn can_be_primary(self) -> bool {
        matches!(
            self,
            Self::Text
                | Self::Number
                | Self::Date
                | Self::DateTime
                | Self::Email
                | Self::Phone
                | Self::Url
        )
    }

    /// A date, or a date and time: what a calendar can place records by.
    pub fn is_date(self) -> bool {
        matches!(self, Self::Date | Self::DateTime)
    }
}

impl From<String> for FieldType {
    fn from(s: String) -> Self {
        // A CHECK constraint keeps other values out, so the fallback never applies.
        Self::ALL
            .into_iter()
            .find(|t| t.as_str() == s)
            .unwrap_or(Self::Text)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Choice {
    /// Assigned by the server. Omit it for new choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
    pub name: String,
    pub color: TagColor,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FieldOptions {
    /// Single and multi select: the choices, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub choices: Option<Vec<Choice>>,
    /// Currency: an ISO 4217 code such as "USD".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub currency: Option<String>,
    /// Number and currency: digits after the decimal point, 0 to 8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub decimals: Option<u8>,
    /// Link: the table it points at, in the same project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub link_table_id: Option<String>,
    /// Link: true for one record, false for many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub single: Option<bool>,
    /// Date and time: the IANA time zone its times are entered and shown in,
    /// such as "Asia/Kolkata". UTC when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub time_zone: Option<String>,
    /// A new record starts with this value when it doesn't set the field: a
    /// string, for dates a `YYYY-MM-DD` one and for single selects a choice's
    /// name, or a number, or a checkbox's true or false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "string | number | boolean")]
    pub default_value: Option<Value>,
}

impl FieldOptions {
    /// A date and time field's zone, as a SQL string literal. Zone names are
    /// checked against Postgres when saved and hold no quotes.
    pub fn zone_sql(&self) -> String {
        format!(
            "'{}'",
            self.time_zone.as_deref().unwrap_or("UTC").replace('\'', "")
        )
    }

    pub fn is_single_link(&self) -> bool {
        self.single == Some(true)
    }
}

#[derive(Clone, Debug, Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Field {
    pub id: String,
    pub table_id: String,
    pub name: String,
    /// The column, or for links to many records the junction table.
    #[serde(skip)]
    #[ts(skip)]
    pub db_name: String,
    #[sqlx(rename = "type")]
    #[sqlx(try_from = "String")]
    #[serde(rename = "type")]
    pub field_type: FieldType,
    #[sqlx(json)]
    pub options: FieldOptions,
    #[sqlx(rename = "is_primary")]
    pub primary: bool,
    pub order: f64,
    /// Its column is missing from Postgres; it can only be deleted.
    pub broken: bool,
}

pub const FIELD_COLUMNS: &str =
    "id, table_id, name, db_name, type, options, is_primary, \"order\", broken";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ViewType {
    Grid,
    Kanban,
    Form,
    Gallery,
    Calendar,
    List,
}

impl ViewType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Kanban => "kanban",
            Self::Form => "form",
            Self::Gallery => "gallery",
            Self::Calendar => "calendar",
            Self::List => "list",
        }
    }
}

impl From<String> for ViewType {
    fn from(s: String) -> Self {
        match s.as_str() {
            "kanban" => Self::Kanban,
            "form" => Self::Form,
            "gallery" => Self::Gallery,
            "calendar" => Self::Calendar,
            "list" => Self::List,
            _ => Self::Grid,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RowHeight {
    #[default]
    Short,
    Medium,
    Tall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub fn sql(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SortItem {
    pub field: String,
    pub dir: SortDir,
}

/// A footer total.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum AggFn {
    Count,
    Sum,
    Avg,
    Min,
    Max,
    Empty,
    Filled,
}

impl AggFn {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Sum => "sum",
            Self::Avg => "avg",
            Self::Min => "min",
            Self::Max => "max",
            Self::Empty => "empty",
            Self::Filled => "filled",
        }
    }

    /// Sums and averages need numbers; min and max also take dates.
    pub fn allowed(self, f: &Field) -> bool {
        match self {
            Self::Count | Self::Empty | Self::Filled => true,
            Self::Sum | Self::Avg => {
                matches!(f.field_type, FieldType::Number | FieldType::Currency)
            }
            Self::Min | Self::Max => matches!(
                f.field_type,
                FieldType::Number | FieldType::Currency | FieldType::Date | FieldType::DateTime
            ),
        }
    }
}

/// View settings, saved for everyone. Every key has a default, so settings
/// added later don't break rows stored earlier.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ViewConfig {
    /// Field IDs hidden in this view.
    pub hidden: Vec<String>,
    /// Column widths in pixels, by field ID.
    pub widths: BTreeMap<String, u32>,
    pub row_height: RowHeight,
    /// Only matching records show. Checked by `query::filter::parse`.
    #[ts(as = "Option<Where>")]
    pub filter: Option<Value>,
    pub sort: Vec<SortItem>,
    /// The field the grid groups records by.
    pub group: Option<String>,
    /// Footer totals, by field ID.
    pub footer: BTreeMap<String, AggFn>,
    /// Kanban: the single select the board stacks by. List: the single select
    /// that splits it into sections.
    pub stack: Option<String>,
    /// Kanban and list: fields shown on cards or rows, in order, after the primary value.
    pub card_fields: Vec<String>,
    /// Kanban: choice IDs of hidden columns. Unknown IDs are ignored.
    pub hidden_stacks: Vec<String>,
    /// Kanban: tick a checkbox when a card moves into a column.
    pub automations: Vec<Automation>,
    /// Kanban and calendar: show records with no stack value or no date in a side panel.
    pub unassigned: bool,
    /// Gallery: a URL or attachment field whose image fills each card.
    pub cover: Option<String>,
    /// Calendar: the date field that places records on days.
    pub date_field: Option<String>,
    /// Form: the questions and texts. Null outside form views.
    pub form: Option<FormConfig>,
}

/// One kanban automation: moving a card into a column ticks a checkbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Automation {
    /// The choice ID of the column that triggers it. An unknown choice never fires.
    pub column: String,
    /// The checkbox field to tick.
    pub tick: String,
}

/// A form view's layout, edited in place on the form itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct FormConfig {
    /// Null shows the view's name.
    pub title: Option<String>,
    pub description: Option<String>,
    /// The questions, in order.
    pub fields: Vec<FormField>,
    /// Null shows "Submit".
    pub submit_label: Option<String>,
    /// Null shows "Thanks, your response was recorded."
    pub thanks: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FormField {
    pub field: String,
    /// Null shows the field's name.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub help: Option<String>,
    #[serde(default)]
    pub required: bool,
}

/// Longest form title, label, help text or button label, in characters.
const FORM_TEXT_MAX: usize = 500;
/// Longest form description or thanks message.
const FORM_LONG_TEXT_MAX: usize = 5_000;

/// Fields a form with a public link can't ask: answering them would show
/// the workspace's people or records to anyone with the link.
pub fn private_on_forms(f: &Field) -> bool {
    matches!(
        f.field_type,
        FieldType::User | FieldType::Link | FieldType::Attachment
    )
}

impl FormConfig {
    /// A new form: every working field in field order, none required.
    pub fn new(fields: &[Field]) -> FormConfig {
        FormConfig {
            fields: fields
                .iter()
                .filter(|f| !f.broken)
                .map(|f| FormField {
                    field: f.id.clone(),
                    label: None,
                    help: None,
                    required: false,
                })
                .collect(),
            ..FormConfig::default()
        }
    }

    fn validate(&self, fields: &[Field]) -> ApiResult<()> {
        let short = [
            ("config.form.title", &self.title),
            ("config.form.submitLabel", &self.submit_label),
        ];
        for (path, text) in short {
            check_length(path, text.as_deref(), FORM_TEXT_MAX)?;
        }
        check_length(
            "config.form.description",
            self.description.as_deref(),
            FORM_LONG_TEXT_MAX,
        )?;
        check_length(
            "config.form.thanks",
            self.thanks.as_deref(),
            FORM_LONG_TEXT_MAX,
        )?;
        for (i, q) in self.fields.iter().enumerate() {
            let path = format!("config.form.fields[{i}]");
            let Some(f) = fields.iter().find(|f| f.id == q.field) else {
                return Err(ApiError::field_not_found().at(format!("{path}.field")));
            };
            if f.broken {
                return Err(ApiError::invalid_value(
                    &format!("{path}.field"),
                    format!("{} is broken and can't be on a form", f.name),
                ));
            }
            if self.fields[..i].iter().any(|o| o.field == q.field) {
                return Err(ApiError::invalid_value(
                    &format!("{path}.field"),
                    "A field is on a form only once",
                ));
            }
            check_length(&format!("{path}.label"), q.label.as_deref(), FORM_TEXT_MAX)?;
            check_length(
                &format!("{path}.help"),
                q.help.as_deref(),
                FORM_LONG_TEXT_MAX,
            )?;
        }
        Ok(())
    }

    /// The first question a public link can't ask.
    pub fn private_field<'a>(&self, fields: &'a [Field]) -> Option<&'a Field> {
        self.fields
            .iter()
            .filter_map(|q| fields.iter().find(|f| f.id == q.field))
            .find(|f| private_on_forms(f))
    }
}

fn check_length(path: &str, text: Option<&str>, max: usize) -> ApiResult<()> {
    if text.is_some_and(|t| t.chars().count() > max) {
        return Err(ApiError::invalid_value(
            path,
            format!("Keep this under {max} characters"),
        ));
    }
    Ok(())
}

impl ViewConfig {
    /// Checks every field the config names, and that each setting fits its field.
    pub fn validate(&self, fields: &[Field]) -> ApiResult<()> {
        let known = |id: &str| fields.iter().any(|f| f.id == id);
        for (i, id) in self.hidden.iter().enumerate() {
            if !known(id) {
                return Err(ApiError::field_not_found().at(format!("config.hidden[{i}]")));
            }
        }
        for (id, width) in &self.widths {
            let path = format!("config.widths.{id}");
            if !known(id) {
                return Err(ApiError::field_not_found().at(path));
            }
            if !(40..=1000).contains(width) {
                return Err(ApiError::invalid_value(
                    &path,
                    "Column widths are 40 to 1000 pixels",
                ));
            }
        }
        if let Some(w) = &self.filter {
            filter::parse(w, fields, "config.filter")?;
        }
        for (i, s) in self.sort.iter().enumerate() {
            let path = format!("config.sort[{i}].field");
            check_sortable(query::resolve(fields, &s.field, &path)?, &path)?;
        }
        if let Some(id) = &self.group {
            check_sortable(query::resolve(fields, id, "config.group")?, "config.group")?;
        }
        for (id, func) in &self.footer {
            let path = format!("config.footer.{id}");
            let f = query::resolve(fields, id, &path)?;
            if !func.allowed(f) {
                return Err(ApiError::invalid_value(
                    &path,
                    format!("{} can't total with '{}'", f.name, func.as_str()),
                ));
            }
        }
        if let Some(id) = &self.stack {
            let f = query::resolve(fields, id, "config.stack")?;
            if f.field_type != FieldType::SingleSelect {
                return Err(ApiError::invalid_value(
                    "config.stack",
                    format!("{} isn't a single select", f.name),
                ));
            }
        }
        for (i, id) in self.card_fields.iter().enumerate() {
            let path = format!("config.cardFields[{i}]");
            if !known(id) {
                return Err(ApiError::field_not_found().at(path));
            }
            if self.card_fields[..i].contains(id) {
                return Err(ApiError::invalid_value(
                    &path,
                    "A field shows on cards only once",
                ));
            }
        }
        if let Some(id) = &self.cover {
            let f = query::resolve(fields, id, "config.cover")?;
            if !matches!(f.field_type, FieldType::Url | FieldType::Attachment) {
                return Err(ApiError::invalid_value(
                    "config.cover",
                    format!("{} isn't a URL or attachment field", f.name),
                ));
            }
        }
        if let Some(id) = &self.date_field {
            let f = query::resolve(fields, id, "config.dateField")?;
            if !f.field_type.is_date() {
                return Err(ApiError::invalid_value(
                    "config.dateField",
                    format!("{} isn't a date field", f.name),
                ));
            }
        }
        for (i, rule) in self.automations.iter().enumerate() {
            let path = format!("config.automations[{i}].tick");
            let f = query::resolve(fields, &rule.tick, &path)?;
            if f.field_type != FieldType::Checkbox {
                return Err(ApiError::invalid_value(
                    &path,
                    format!("{} isn't a checkbox", f.name),
                ));
            }
        }
        if let Some(form) = &self.form {
            form.validate(fields)?;
        }
        Ok(())
    }

    /// Drops a deleted field everywhere. Returns whether anything changed.
    pub fn forget_field(&mut self, field_id: &str) -> bool {
        let before = self.clone();
        self.hidden.retain(|id| id != field_id);
        self.widths.remove(field_id);
        self.filter = self
            .filter
            .take()
            .and_then(|w| filter::without_field(&w, field_id));
        self.sort.retain(|s| s.field != field_id);
        if self.group.as_deref() == Some(field_id) {
            self.group = None;
        }
        self.footer.remove(field_id);
        if self.stack.as_deref() == Some(field_id) {
            self.stack = None;
            // A board's automations name its columns, so they go with the stack.
            self.automations.clear();
        }
        self.automations.retain(|a| a.tick != field_id);
        self.card_fields.retain(|id| id != field_id);
        if self.cover.as_deref() == Some(field_id) {
            self.cover = None;
        }
        if self.date_field.as_deref() == Some(field_id) {
            self.date_field = None;
        }
        if let Some(form) = &mut self.form {
            form.fields.retain(|q| q.field != field_id);
        }
        *self != before
    }

    /// After `field` changed type: drops its filter conditions, and its sort,
    /// group and total if the new type can't use them. `public` is whether the
    /// view is a form with a public link, which can't ask user or link fields.
    pub fn retype_field(&mut self, field: &Field, public: bool) -> bool {
        let before = self.clone();
        self.filter = self
            .filter
            .take()
            .and_then(|w| filter::without_field(&w, &field.id));
        if is_junction(field) {
            self.sort.retain(|s| s.field != field.id);
            if self.group.as_deref() == Some(field.id.as_str()) {
                self.group = None;
            }
        }
        if self
            .footer
            .get(&field.id)
            .is_some_and(|func| !func.allowed(field))
        {
            self.footer.remove(&field.id);
        }
        if self.stack.as_deref() == Some(field.id.as_str())
            && field.field_type != FieldType::SingleSelect
        {
            self.stack = None;
            self.automations.clear();
        }
        if field.field_type != FieldType::Checkbox {
            self.automations.retain(|a| a.tick != field.id);
        }
        if self.cover.as_deref() == Some(field.id.as_str()) && field.field_type != FieldType::Url {
            self.cover = None;
        }
        if self.date_field.as_deref() == Some(field.id.as_str()) && !field.field_type.is_date() {
            self.date_field = None;
        }
        if let Some(form) = &mut self.form
            && public
            && private_on_forms(field)
        {
            form.fields.retain(|q| q.field != field.id);
        }
        *self != before
    }

    /// A new view's settings for its type.
    pub fn for_new(view_type: ViewType, fields: &[Field]) -> ViewConfig {
        match view_type {
            ViewType::Grid => ViewConfig::default(),
            ViewType::Kanban => ViewConfig::kanban(fields),
            ViewType::Gallery => ViewConfig::gallery(fields),
            ViewType::Calendar => ViewConfig::calendar(fields),
            ViewType::List => ViewConfig::list(fields),
            ViewType::Form => ViewConfig {
                form: Some(FormConfig::new(fields)),
                ..ViewConfig::default()
            },
        }
    }

    /// A new gallery: the first four non-primary fields on its cards, with
    /// the first URL or attachment field as the cover.
    pub fn gallery(fields: &[Field]) -> ViewConfig {
        let usable = || fields.iter().filter(|f| !f.broken);
        let cover = usable()
            .find(|f| matches!(f.field_type, FieldType::Url | FieldType::Attachment))
            .map(|f| f.id.clone());
        let card_fields = usable()
            .filter(|f| !f.primary && Some(&f.id) != cover.as_ref())
            .take(4)
            .map(|f| f.id.clone())
            .collect();
        ViewConfig {
            cover,
            card_fields,
            ..ViewConfig::default()
        }
    }

    /// A new calendar: records placed by the first date field.
    pub fn calendar(fields: &[Field]) -> ViewConfig {
        let date_field = fields
            .iter()
            .find(|f| !f.broken && f.field_type.is_date())
            .map(|f| f.id.clone());
        ViewConfig {
            date_field,
            ..ViewConfig::default()
        }
    }

    /// A new list: the first three non-primary fields on its rows.
    pub fn list(fields: &[Field]) -> ViewConfig {
        let card_fields = fields
            .iter()
            .filter(|f| !f.broken && !f.primary)
            .take(3)
            .map(|f| f.id.clone())
            .collect();
        ViewConfig {
            card_fields,
            ..ViewConfig::default()
        }
    }

    /// A new kanban view's settings: stacked by the first single select, with
    /// the first two other non-primary fields on its cards.
    pub fn kanban(fields: &[Field]) -> ViewConfig {
        let usable = || fields.iter().filter(|f| !f.broken);
        let stack = usable()
            .find(|f| f.field_type == FieldType::SingleSelect)
            .map(|f| f.id.clone());
        let card_fields = usable()
            .filter(|f| !f.primary && Some(&f.id) != stack.as_ref())
            .take(2)
            .map(|f| f.id.clone())
            .collect();
        ViewConfig {
            stack,
            card_fields,
            ..ViewConfig::default()
        }
    }
}

#[derive(Clone, Debug, Serialize, TS, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct View {
    pub id: String,
    pub table_id: String,
    pub name: String,
    #[sqlx(rename = "type")]
    #[sqlx(try_from = "String")]
    #[serde(rename = "type")]
    pub view_type: ViewType,
    #[sqlx(json)]
    pub config: ViewConfig,
    pub order: f64,
    /// A 3×3 glyph; null shows the view type's glyph.
    #[sqlx(json(nullable))]
    pub icon: Option<ItemIcon>,
}

pub const VIEW_COLUMNS: &str = "id, table_id, name, type, config, \"order\", icon";

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TableSchema {
    pub table: Table,
    pub fields: Vec<Field>,
    pub views: Vec<View>,
}

pub async fn table(conn: impl PgExecutor<'_>, id: &str) -> sqlx::Result<Option<Table>> {
    sqlx::query_as("SELECT id, project_id, name, \"order\", icon FROM tabula.tables WHERE id = $1")
        .bind(id)
        .fetch_optional(conn)
        .await
}

pub async fn field(conn: impl PgExecutor<'_>, id: &str) -> sqlx::Result<Option<Field>> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {FIELD_COLUMNS} FROM tabula.fields WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(conn)
    .await
}

pub async fn fields_of(conn: impl PgExecutor<'_>, table_id: &str) -> sqlx::Result<Vec<Field>> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {FIELD_COLUMNS} FROM tabula.fields WHERE table_id = $1 ORDER BY \"order\", id"
    )))
    .bind(table_id)
    .fetch_all(conn)
    .await
}

pub async fn view(conn: impl PgExecutor<'_>, id: &str) -> sqlx::Result<Option<View>> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {VIEW_COLUMNS} FROM tabula.views WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(conn)
    .await
}

pub async fn views_of(conn: impl PgExecutor<'_>, table_id: &str) -> sqlx::Result<Vec<View>> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {VIEW_COLUMNS} FROM tabula.views WHERE table_id = $1 ORDER BY \"order\", id"
    )))
    .bind(table_id)
    .fetch_all(conn)
    .await
}

pub async fn table_schema(conn: &mut PgConnection, id: &str) -> ApiResult<TableSchema> {
    let table = table(&mut *conn, id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such table"))?;
    Ok(TableSchema {
        table,
        fields: fields_of(&mut *conn, id).await?,
        views: views_of(&mut *conn, id).await?,
    })
}

/// Applies `change` to every view of the table, saving the ones it changed.
pub async fn update_view_configs(
    conn: &mut PgConnection,
    table_id: &str,
    mut change: impl FnMut(&View, &mut ViewConfig) -> bool,
) -> sqlx::Result<()> {
    for view in views_of(&mut *conn, table_id).await? {
        let mut config = view.config.clone();
        if change(&view, &mut config) {
            sqlx::query("UPDATE tabula.views SET config = $2 WHERE id = $1")
                .bind(&view.id)
                .bind(Json(&config))
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}

/// Removes a deleted field from every view of its table.
pub async fn forget_field_in_views(
    conn: &mut PgConnection,
    table_id: &str,
    field_id: &str,
) -> sqlx::Result<()> {
    update_view_configs(conn, table_id, |_, c| c.forget_field(field_id)).await
}

/// IDs of the table's views that have a public form link.
pub async fn public_forms(conn: impl PgExecutor<'_>, table_id: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT l.view_id FROM tabula.form_links l JOIN tabula.views v ON v.id = l.view_id
         WHERE v.table_id = $1",
    )
    .bind(table_id)
    .fetch_all(conn)
    .await
}

/// Deletes everyone's favorites pointing at any of `ids`.
pub async fn forget_favorites(conn: impl PgExecutor<'_>, ids: &[String]) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM tabula.favorites WHERE target_id = ANY($1)")
        .bind(ids)
        .execute(conn)
        .await?;
    Ok(())
}
