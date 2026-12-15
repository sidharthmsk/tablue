//! The MCP tools. Each one calls the web API's handler for the same job, so
//! agents get the same checks and errors the app does. Fields go in and come
//! out by name, which agents find easier than IDs; IDs work too.
//!
//! Each call first checks the token's reach (#58): which tables it can see,
//! and at what level. A table outside it gets the same answer as one that
//! doesn't exist, and links into such tables show no titles.
//!
//! App tools (apps spec §6) save as the token, so history shows which agent saved.

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use crate::{
    api::{
        apps::{
            self as app_api, By, CheckAppRequest, CreateAppRequest, PromptRequest,
            SaveVersionRequest,
        },
        fields::{self as field_api, CreateFieldRequest, UpdateFieldRequest},
        json::ApiJson,
        projects::{self, CreateProjectRequest},
        records::{self, ClientTag},
        search::{self, SearchRequest},
        tables, workspace,
    },
    apps::{self as app, GrantLevel, Lang, TableGrant, store},
    auth::{
        api_token::{Scope, TokenUser},
        schema_access::Actor,
        session::CurrentUser,
        token_access::{self, CallOutcome, TokenLevel},
    },
    color::TagColor,
    error::{ApiError, ApiResult},
    meta::{Choice, Field, FieldOptions, FieldType, TableSchema},
    query::{
        builtin::{Builtin, TOKEN_PREFIX},
        filter::{builtin_ops, ops_for},
        records::{QueryRequest, TableRecord},
    },
    records::{
        CreateRecordsRequest, DeleteRecordsRequest, RecordInput, RecordUpdate, RecordsResponse,
        UpdateRecordsRequest,
    },
    state::AppState,
};

const DEFAULT_LIMIT: u32 = 50;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Access {
    Read,
    Write,
    Delete,
}

struct Tool {
    name: &'static str,
    access: Access,
    description: &'static str,
    schema: fn() -> Value,
}

const VALUES: &str = "Values by type: text, longText, email, phone, url: a string. number, \
currency: a number. checkbox: true or false. date: \"YYYY-MM-DD\". dateTime: ISO 8601 like \"2025-09-01T09:30:00Z\" (read back in UTC); without an offset, as \"2025-09-01T15:00\", it is in the field's timeZone. singleSelect: the option's name. \
multiSelect: a list of option names. user: a user ID from list_tables. link: a list of row IDs from the linked table. attachment: read as a list of {id, name, size, type}; \
write a list of file IDs it already holds (files are uploaded in the app). null empties a field.";

const TOOLS: &[Tool] = &[
    Tool {
        name: "list_tables",
        access: Access::Read,
        description: "List every project and its tables, with their IDs, and the people who can be put in user fields.",
        schema: || json!({ "type": "object", "properties": {} }),
    },
    Tool {
        name: "get_table_schema",
        access: Access::Read,
        description: "A table's fields: name, ID, type, options (such as a select's choices or the table a link points to) and the filter operators each allows. Also its views.",
        schema: || {
            json!({
                "type": "object",
                "properties": { "table_id": { "type": "string" } },
                "required": ["table_id"],
            })
        },
    },
    Tool {
        name: "query_rows",
        access: Access::Read,
        description: "Rows of one table, filtered, searched and sorted, a page at a time. \
`where` is a condition `{\"Field\": value}` or `{\"Field\": {\"op\": value}}`, or `{\"and\": [...]}` / `{\"or\": [...]}` of them. \
Operators: is, isNot, contains, empty (true/false), gt, gte, lt, lte, before, after, onOrBefore, onOrAfter (dates; before and after leave out the day given, onOrBefore and onOrAfter include it), \
in (a list of up to 1,000 values, for text, email, phone, url, single select and user fields; text matches ignore case, and an empty list matches no rows), has (a row ID, for links), \
hasAny, hasAll and hasNone (a list of option names, for a multi select's tags: at least one of them, every one of them, or none of them), \
get_table_schema lists which each field allows. `{\"id\": \"rec_…\"}` or `{\"id\": {\"in\": [...]}}` matches row IDs. \
Link fields come back as row IDs; `titles` names each linked row. \
Built-in fields: `@createdAt` (when a row was made) and `@createdBy` (who made it) aren't columns of the table. \
Their names start with @ so they never clash with a field of the table, such as one called \"Created at\" or \"createdAt\"; \
a field whose own name is exactly \"@createdAt\" or \"@createdBy\" has to be named by its ID, and comes back under its ID. \
Name them in `fields` to get them back (they're left out when `fields` is omitted), use them in `where`, and sort on `@createdAt`. \
`@createdAt` comes back as a UTC time like \"2025-01-31T09:30:00.000000Z\" and takes is, before, after, onOrBefore, onOrAfter \
with a date (\"2025-01-31\", a whole UTC day) or a time with its zone (\"2025-01-31T09:30:00Z\"). \
`@createdBy` comes back as a user ID (rows made through an access token show its owner; rows from forms or psql show null) \
and takes is, isNot, in, empty with a user ID, \"me\" (the person who owns this token: rows they made in Tablue or through any of their tokens) \
or \"this token\" (only rows made through the access token making this call). \
Rows this token made since a time: `{\"and\": [{\"@createdBy\": \"this token\"}, {\"@createdAt\": {\"after\": \"2025-01-31T09:30:00Z\"}}]}`.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "where": { "type": "object", "description": "A filter, as described above." },
                    "search": { "type": "string", "description": "Text to look for in any field." },
                    "sort": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "field": { "type": "string", "description": "A field's name or ID, or @createdAt." },
                                "dir": { "type": "string", "enum": ["asc", "desc"] },
                            },
                            "required": ["field", "dir"],
                        },
                    },
                    "fields": { "type": "array", "items": { "type": "string" }, "description": "Field names or IDs to return, plus @createdAt and @createdBy if wanted; every field, without the built-ins, when omitted." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "50 when omitted." },
                    "cursor": { "type": "string", "description": "From the previous page, to get the next." },
                },
                "required": ["table_id"],
            })
        },
    },
    Tool {
        name: "get_row",
        access: Access::Read,
        description: "One row with every field, who made it and when.",
        schema: || {
            json!({
                "type": "object",
                "properties": { "table_id": { "type": "string" }, "row_id": { "type": "string" } },
                "required": ["table_id", "row_id"],
            })
        },
    },
    Tool {
        name: "search_rows",
        access: Access::Read,
        description: "Search rows across every table, plus field and option names. Needs record search turned on in Settings; otherwise use query_rows with `search`.",
        schema: || {
            json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"],
            })
        },
    },
    Tool {
        name: "create_rows",
        access: Access::Write,
        description: "Add up to 1,000 rows to a table, at the end. Each row maps field names to values; fields left out stay empty. Returns the new rows.\n\n\
To avoid adding the same row twice, pass `key`: the name of a field whose value identifies a row, such as an ID from another system. \
Each row whose key value is already in the table is then not added again. With `on_conflict` \"skip\" (the default) the existing row is left as it is; \
with \"update\" the fields sent are written to it, as update_rows would (fields not sent keep their values). \
The key must be a text, email, phone or url field with no default value; other types are refused. Values match exactly: case and spaces count. \
Rows with no key value, or an empty one, are always added. Two rows in one call with the same key value are refused, and nothing is saved. \
Calls with the same key run one at a time, so even calls made at the same moment never add a key value twice. A skipped row's other values are not checked or saved. If the table already holds a value more than once (say, typed in by hand), the first such row in table order is the match.\n\n\
With `key`, the reply lists every row in the order sent: `{\"id\", \"result\": \"created\" | \"skipped\" | \"updated\", \"fields\"}`, the fields as now saved, \
plus `created`, `skipped` and `updated` counts.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "rows": { "type": "array", "items": { "type": "object", "description": VALUES } },
                    "key": { "type": "string", "description": "A text, email, phone or url field (name or ID) to match existing rows on." },
                    "on_conflict": {
                        "type": "string",
                        "enum": ["skip", "update"],
                        "description": "What to do when a row's key value is already in the table. Needs `key`; \"skip\" when omitted.",
                    },
                },
                "required": ["table_id", "rows"],
            })
        },
    },
    Tool {
        name: "update_rows",
        access: Access::Write,
        description: "Change up to 1,000 rows. Only the fields sent change. Returns the rows as saved.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "rows": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "fields": { "type": "object", "description": VALUES },
                            },
                            "required": ["id", "fields"],
                        },
                    },
                },
                "required": ["table_id", "rows"],
            })
        },
    },
    Tool {
        name: "delete_rows",
        access: Access::Delete,
        description: "Delete up to 1,000 rows. This can't be undone.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "row_ids": { "type": "array", "items": { "type": "string" } },
                },
                "required": ["table_id", "row_ids"],
            })
        },
    },
    Tool {
        name: "create_project",
        access: Access::Write,
        description: "Create a project, the folder tables live in. A token restricted to some projects or tables gets write on the project it creates; it needs write somewhere to create one. Returns the project's ID.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "color": color_schema(),
                },
                "required": ["name"],
            })
        },
    },
    Tool {
        name: "create_table",
        access: Access::Write,
        description: "Create a table in a project, empty: no rows, and a primary text field called Name (rename it with rename_field). Pass `fields` to add more in the same step; if any field is invalid, nothing is created. Returns the table's schema, as get_table_schema does.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "name": { "type": "string" },
                    "fields": fields_schema(),
                },
                "required": ["project_id", "name"],
            })
        },
    },
    Tool {
        name: "create_fields",
        access: Access::Write,
        description: "Add up to 100 fields (columns) to a table, after the others, all or nothing. Returns the new fields.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "fields": fields_schema(),
                },
                "required": ["table_id", "fields"],
            })
        },
    },
    Tool {
        name: "rename_field",
        access: Access::Write,
        description: "Rename a field. Its type, options and values stay as they are; update_field changes those.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "field": { "type": "string", "description": "The field's current name or ID." },
                    "name": { "type": "string", "description": "The new name." },
                },
                "required": ["table_id", "field", "name"],
            })
        },
    },
    Tool {
        name: "update_field",
        access: Access::Write,
        description: "Change a field that exists: its name, a select's options, its default, a number or currency field's decimals and currency, a link's one-or-many, or its type. Send only what should change. \
Options: `change_choices` and `remove_choices` name options as they are now; `add_choices` puts new ones at the end; `choice_order` lists options (by their names after the change) to put first, in that order, and the rest follow as they were. \
Rows using a renamed option keep it under its new name; in a multi select a rename onto a name a row already has merges the two. New options can be used straight away. \
Removing an option that rows use EMPTIES it in those rows (in a multi select, only that tag goes), as it does in Tablue; changing the type empties values that don't convert. The reply's `cleared` says how many values were emptied; pass `dry_run` first to get that count without changing anything. \
A type can change between text, longText, number, currency, date, checkbox, singleSelect, multiSelect, email, phone, url and user; nothing can become a link, a link can't change tables, and the primary field must stay text, number, date, email, phone or url. \
Changing the type drops the default unless you send one; becoming a select turns the field's existing values into options (for a multi select, text is split at commas). \
It can't change which field is primary. Returns the field as get_table_schema shows it, plus `cleared`.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "field": { "type": "string", "description": "The field's current name or ID." },
                    "name": { "type": "string", "description": "A new name." },
                    "type": {
                        "type": "string",
                        "enum": ["text", "longText", "number", "currency", "date", "checkbox", "singleSelect", "multiSelect", "email", "phone", "url", "user"],
                        "description": "A new type. Values that don't convert are emptied.",
                    },
                    "add_choices": {
                        "type": "array",
                        "description": "singleSelect and multiSelect: options to add at the end. Each a name, or {\"name\", \"color\"}.",
                        "items": {
                            "anyOf": [
                                { "type": "string" },
                                { "type": "object", "properties": { "name": { "type": "string" }, "color": color_schema() }, "required": ["name"] },
                            ],
                        },
                    },
                    "change_choices": {
                        "type": "array",
                        "description": "singleSelect and multiSelect: options to rename or recolour. Rows using one follow it to its new name.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "option": { "type": "string", "description": "The option's current name." },
                                "name": { "type": "string", "description": "Its new name." },
                                "color": color_schema(),
                            },
                            "required": ["option"],
                        },
                    },
                    "remove_choices": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "singleSelect and multiSelect: names of options to remove. Rows using one lose it; a single select is emptied.",
                    },
                    "choice_order": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "singleSelect and multiSelect: option names to put first, in this order; the others follow in their current order.",
                    },
                    "decimals": { "type": "integer", "minimum": 0, "maximum": 8, "description": "number and currency: digits after the point." },
                    "currency": { "type": "string", "description": "currency: an ISO 4217 code such as \"INR\" or \"USD\"." },
                    "single": { "type": "boolean", "description": "link: true for one row, false for many. Going to one keeps each row's first link." },
                    "default": { "description": "What a new row starts with when it doesn't set the field, as for create_fields; for a singleSelect, an option's name (after this change). null clears it. Links and user fields have none." },
                    "dry_run": { "type": "boolean", "description": "true: change nothing, only report `cleared`, how many values the change would empty." },
                },
                "required": ["table_id", "field"],
            })
        },
    },
    Tool {
        name: "delete_field",
        access: Access::Delete,
        description: "Delete a field (column) and every value in it. This can't be undone. The primary field can't be deleted. Views and apps stop using it. Needs a token that may delete in this table, and MCP_ALLOW_DELETE on the server.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "field": { "type": "string", "description": "The field's name or ID." },
                },
                "required": ["table_id", "field"],
            })
        },
    },
    Tool {
        name: "rename_table",
        access: Access::Write,
        description: "Rename a table. Its fields, rows and views stay as they are.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "table_id": { "type": "string" },
                    "name": { "type": "string", "description": "The new name." },
                },
                "required": ["table_id", "name"],
            })
        },
    },
    Tool {
        name: "delete_table",
        access: Access::Delete,
        description: "Delete a table with all its rows, fields and views. This can't be undone. Link fields in other tables that point at it are deleted too, so the token must also be able to delete in those tables; the reply lists them. Needs a token that may delete in this table, and MCP_ALLOW_DELETE on the server.",
        schema: || {
            json!({
                "type": "object",
                "properties": { "table_id": { "type": "string" } },
                "required": ["table_id"],
            })
        },
    },
    Tool {
        name: "list_apps",
        access: Access::Read,
        description: "List apps, in every project or one: ID, name, description, project, current version, and the tables and fields each may use. The workspace's Home app has no project and may use tables from any project; a `project_id` filter leaves it out.",
        schema: || {
            json!({
                "type": "object",
                "properties": { "project_id": { "type": "string" } },
            })
        },
    },
    Tool {
        name: "get_app",
        access: Access::Read,
        description: "One app: its current source, language, version, access and check report, its tabula.d.ts, and the prompt for changing it. Pass `task` to put what should change in the prompt. Follow the prompt, then save with update_app.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "app_id": { "type": "string" },
                    "task": { "type": "string", "description": "What should change." },
                },
                "required": ["app_id"],
            })
        },
    },
    Tool {
        name: "new_app_prompt",
        access: Access::Read,
        description: "The prompt and tabula.d.ts for writing a new app: the SDK, the granted tables and fields, and the rules an app must follow. Find table and field names with list_tables and get_table_schema first. Grant only what the app needs. Pass `home: true` instead of `project_id` for the workspace's Home app, which may use tables from any project.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "home": { "type": "boolean", "description": "The workspace's Home app. Exactly one of project_id and home is required." },
                    "access": access_schema(),
                    "task": { "type": "string", "description": "What the app should do." },
                    "name": { "type": "string" },
                },
                "required": ["access", "task"],
            })
        },
    },
    Tool {
        name: "check_app",
        access: Access::Read,
        description: "Check an app's code without saving it: errors (which block saving) and warnings, each with its line. Pass `app_id` to check against an app's access, or `project_id` and `access` for a new one, or `home: true` and `access` for the workspace's Home app.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string" },
                    "lang": lang_schema(),
                    "app_id": { "type": "string" },
                    "project_id": { "type": "string" },
                    "home": { "type": "boolean", "description": "The workspace's Home app. Exactly one of app_id, project_id and home identifies it." },
                    "access": access_schema(),
                },
                "required": ["source"],
            })
        },
    },
    Tool {
        name: "list_versions",
        access: Access::Read,
        description: "An app's versions, newest first: who saved each, when, whether through the UI or MCP (and which token), and what it was restored from.",
        schema: || {
            json!({
                "type": "object",
                "properties": { "app_id": { "type": "string" } },
                "required": ["app_id"],
            })
        },
    },
    Tool {
        name: "create_app",
        access: Access::Write,
        description: "Check the code and create an app as v1, with the access given. Access can't be changed over MCP after this, so grant what the app needs now. Pass `home: true` instead of `project_id` for the workspace's Home app; it may use tables from any project, and there can be only one. Fails with the check report if there are errors.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "home": { "type": "boolean", "description": "Create the workspace's Home app. Exactly one of project_id and home is required." },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "access": access_schema(),
                    "source": { "type": "string" },
                    "lang": lang_schema(),
                },
                "required": ["name", "access", "source"],
            })
        },
    },
    Tool {
        name: "update_app",
        access: Access::Write,
        description: "Check the code and save it as the app's next version. `base_version` is the version your change started from; if someone saved since, this fails and you should get_app again. Fails with the check report if there are errors, saving nothing.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "app_id": { "type": "string" },
                    "source": { "type": "string" },
                    "lang": lang_schema(),
                    "base_version": { "type": "integer" },
                },
                "required": ["app_id", "source", "base_version"],
            })
        },
    },
    Tool {
        name: "restore_version",
        access: Access::Write,
        description: "Save an old version's code as the app's next version. `base_version` is the current version, as for update_app.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "app_id": { "type": "string" },
                    "version": { "type": "integer" },
                    "base_version": { "type": "integer" },
                },
                "required": ["app_id", "version", "base_version"],
            })
        },
    },
];

const MAX_NEW_FIELDS: usize = 100;

fn color_schema() -> Value {
    json!({ "type": "string", "enum": ["gray", "blue", "green", "orange", "purple", "red", "yellow"] })
}

fn fields_schema() -> Value {
    json!({
        "type": "array",
        "maxItems": MAX_NEW_FIELDS,
        "items": {
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "type": {
                    "type": "string",
                    "enum": ["text", "longText", "number", "currency", "date", "dateTime", "checkbox", "singleSelect", "multiSelect", "email", "phone", "url", "user", "link", "attachment"],
                },
                "currency": { "type": "string", "description": "currency: an ISO 4217 code such as \"INR\" or \"USD\". INR when omitted." },
                "decimals": { "type": "integer", "minimum": 0, "maximum": 8, "description": "number and currency: digits after the point. 0 for number and 2 for currency when omitted." },
                "choices": {
                    "type": "array",
                    "description": "singleSelect and multiSelect: the options, in order. Each a name, or {\"name\", \"color\"}.",
                    "items": {
                        "anyOf": [
                            { "type": "string" },
                            { "type": "object", "properties": { "name": { "type": "string" }, "color": color_schema() }, "required": ["name"] },
                        ],
                    },
                },
                "time_zone": { "type": "string", "description": "dateTime: the IANA time zone its times are shown and entered in, such as \"Asia/Kolkata\". UTC when omitted." },
                "link_table_id": { "type": "string", "description": "link: the table it points at, in the same project." },
                "single": { "type": "boolean", "description": "link: true for one row, false (the default) for many." },
                "default": { "description": "What a new row starts with when it doesn't set the field: text, longText, date (YYYY-MM-DD), dateTime (ISO 8601; without an offset in the field's time zone), email, phone and url take a string; number and currency a number; singleSelect an option name; checkbox true or false. Links, user and multiSelect fields have none." },
            },
            "required": ["name", "type"],
        },
    })
}

fn access_schema() -> Value {
    json!({
        "type": "object",
        "description": "By table name or ID: `{\"level\": \"read\" | \"write\", \"fields\": [names or IDs]}`. Leave out `fields` to grant every field. The primary field is always granted. Tables left out can't be used.",
        "additionalProperties": {
            "type": "object",
            "properties": {
                "level": { "type": "string", "enum": ["read", "write"] },
                "fields": { "type": "array", "items": { "type": "string" } },
            },
            "required": ["level"],
        },
    })
}

fn lang_schema() -> Value {
    json!({ "type": "string", "enum": ["ts", "tsx", "js"], "description": "tsx when omitted." })
}

const DELETE_OFF: &str = "Deleting rows, fields and tables over MCP is off on this server. An admin can turn it on with MCP_ALLOW_DELETE=1.";

const CANT_DELETE_ROWS: &str = "This access token can't delete rows in this table.";

/// The delete grant covers these too, with their own refusal.
fn check_schema_delete(reach: &Reach, table_id: &str) -> Result<(), String> {
    reach.check(table_id, Access::Delete).map_err(|why| {
        if why == CANT_DELETE_ROWS {
            "This access token can't delete fields or tables here: it needs the delete grant on this table.".to_owned()
        } else {
            why
        }
    })
}

const APP_TOOLS: &[&str] = &[
    "list_apps",
    "get_app",
    "new_app_prompt",
    "check_app",
    "list_versions",
    "create_app",
    "update_app",
    "restore_version",
];

const APPS_RESTRICTED: &str =
    "App tools need an access token for the whole workspace, not one scoped to projects or tables.";

/// Why the caller can't use a tool at all, if they can't. A restricted
/// token's tools are checked per table instead, except the delete switch.
/// App tools don't know about reach, so restricted tokens don't get them.
fn refusal(state: &AppState, caller: &TokenUser, tool: &Tool) -> Option<&'static str> {
    if caller.rules.restricted() && APP_TOOLS.contains(&tool.name) {
        return Some(APPS_RESTRICTED);
    }
    match tool.access {
        Access::Read => None,
        _ if !caller.rules.restricted() && caller.scope == Scope::Read => {
            Some("This access token is read-only.")
        }
        Access::Delete if !state.mcp_allow_delete => Some(DELETE_OFF),
        _ => None,
    }
}

fn needs(access: Access) -> TokenLevel {
    match access {
        Access::Read => TokenLevel::Read,
        Access::Write => TokenLevel::Write,
        Access::Delete => TokenLevel::Delete,
    }
}

/// Every table the token can see, with its level, worked out once per call.
pub struct Reach {
    /// The granted level, before the server's delete switch.
    tables: HashMap<String, TokenLevel>,
    delete_enabled: bool,
    /// Projects to list: those with a visible table, or granted themselves.
    projects: HashSet<String>,
}

impl Reach {
    pub async fn load(state: &AppState, caller: &TokenUser) -> ApiResult<Reach> {
        let mut tables = HashMap::new();
        let mut projects = HashSet::new();
        for (table, project) in token_access::all_tables(&state.pool).await? {
            if caller.rules.project_level(&project) > TokenLevel::None {
                projects.insert(project.clone());
            }
            let level = caller.rules.level(&project, &table);
            if level > TokenLevel::None {
                projects.insert(project);
                tables.insert(table, level);
            }
        }
        if !caller.rules.restricted() {
            let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM tabula.projects")
                .fetch_all(&state.pool)
                .await?;
            projects.extend(ids);
        }
        Ok(Reach {
            tables,
            delete_enabled: state.mcp_allow_delete,
            projects,
        })
    }

    /// The level on a table, after the delete switch.
    pub fn level(&self, table_id: &str) -> TokenLevel {
        match self.tables.get(table_id).copied() {
            Some(TokenLevel::Delete) if !self.delete_enabled => TokenLevel::Write,
            Some(level) => level,
            None => TokenLevel::None,
        }
    }

    fn sees(&self, table_id: &str) -> bool {
        self.level(table_id) >= TokenLevel::Read
    }

    /// The best level on any table, for the tool list.
    fn best(&self) -> TokenLevel {
        self.tables
            .keys()
            .map(|t| self.level(t))
            .max()
            .unwrap_or(TokenLevel::None)
    }

    /// Why the token can't use `table_id` this way, if it can't. Hidden and
    /// missing tables get the same answer, so a denied table's existence doesn't show.
    fn check(&self, table_id: &str, access: Access) -> Result<(), String> {
        let level = self.level(table_id);
        if level == TokenLevel::None {
            return Err(format!(
                "No table '{table_id}' is available to this access token. Call list_tables for the tables it can use."
            ));
        }
        if level >= needs(access) {
            return Ok(());
        }
        Err(match access {
            Access::Write => "This access token can only read this table.".to_owned(),
            Access::Delete if self.tables.get(table_id) == Some(&TokenLevel::Delete) => {
                DELETE_OFF.to_owned()
            }
            _ => CANT_DELETE_ROWS.to_owned(),
        })
    }
}

/// The tools this caller may use.
pub fn list(state: &AppState, caller: &TokenUser, reach: &Reach) -> Vec<Value> {
    TOOLS
        .iter()
        .filter(|t| refusal(state, caller, t).is_none())
        .filter(|t| {
            !caller.rules.restricted() || t.name == "list_tables" || reach.best() >= needs(t.access)
        })
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": (t.schema)(),
                "annotations": {
                    "readOnlyHint": t.access == Access::Read,
                    "destructiveHint": t.access == Access::Delete,
                },
            })
        })
        .collect()
}

/// Runs a tool: None when there's no such tool, else its result or the
/// message to show the agent.
pub async fn call(
    state: &AppState,
    caller: &TokenUser,
    reach: &Reach,
    name: &str,
    args: Value,
) -> Option<Result<Value, String>> {
    let tool = TOOLS.iter().find(|t| t.name == name)?;
    let table_id = args["table_id"].as_str().map(str::to_owned);
    let allowed = match refusal(state, caller, tool) {
        Some(why) => Err(why.to_owned()),
        None if tool.name == "create_project" && !caller.rules.writes_anywhere() => Err(
            "This access token can't create projects: it can't write to any project or table."
                .to_owned(),
        ),
        None if tool.name == "create_table" => match args["project_id"].as_str() {
            Some(project) => check_project(caller, project),
            None => Ok(()),
        },
        None if matches!(tool.name, "delete_field" | "delete_table") => match &table_id {
            Some(table) => check_schema_delete(reach, table),
            None => Ok(()),
        },
        None => match &table_id {
            Some(table) => reach.check(table, tool.access),
            None if args.get("table_id").is_some() => Err("table_id must be a string".to_owned()),
            None => Ok(()),
        },
    };
    let res = match allowed {
        Err(why) => Err((CallOutcome::Denied, why)),
        Ok(()) => run_tool(state, caller, reach, name, args)
            .await
            .map_err(|err| {
                let mut message = match err.path {
                    Some(path) => format!("{} (at {path})", err.message),
                    None => err.message,
                };
                // A failed check's report, so the agent sees every error.
                if let Some(details) = err.details {
                    message = format!("{message}\n{details}");
                }
                (CallOutcome::Error, message)
            }),
    };
    let outcome = res.as_ref().map_or_else(|(o, _)| *o, |_| CallOutcome::Ok);
    // The activity list is a convenience: a failure to note a call doesn't fail it.
    if let Ok(mut conn) = state.pool.acquire().await
        && let Err(err) = token_access::record_call(
            &mut conn,
            &caller.token_id,
            name,
            table_id.as_deref(),
            outcome,
        )
        .await
    {
        tracing::warn!(error = %err, "noting an MCP call failed");
    }
    Some(res.map_err(|(_, message)| message))
}

/// Why the token can't add tables to `project_id`, if it can't. Hidden and
/// missing projects get the same answer.
fn check_project(caller: &TokenUser, project_id: &str) -> Result<(), String> {
    match caller.rules.project_level(project_id) {
        TokenLevel::None => Err(format!(
            "No project '{project_id}' is available to this access token. Call list_tables for the projects it can use."
        )),
        TokenLevel::Read => Err("This access token can only read this project.".to_owned()),
        TokenLevel::Write | TokenLevel::Delete => Ok(()),
    }
}

async fn run_tool(
    state: &AppState,
    caller: &TokenUser,
    reach: &Reach,
    name: &str,
    args: Value,
) -> ApiResult<Value> {
    let state = state.clone();
    let me = CurrentUser(caller.user.clone());
    match name {
        "list_tables" => list_tables(state, me, reach).await,
        "get_table_schema" => run(args, |a| get_table_schema(state, me, reach, a)).await,
        "query_rows" => run(args, |a| query_rows(state, caller, reach, a)).await,
        "get_row" => run(args, |a| get_row(state, me, reach, a)).await,
        "search_rows" => run(args, |a| search_rows(state, me, reach, a)).await,
        "create_rows" => run(args, |a| create_rows(state, me, reach, a)).await,
        "update_rows" => run(args, |a| update_rows(state, me, reach, a)).await,
        "delete_rows" => run(args, |a| delete_rows(state, me, a)).await,
        "create_project" => run(args, |a| create_project(state, caller, a)).await,
        "create_table" => run(args, |a| create_table(state, caller, reach, a)).await,
        "create_fields" => run(args, |a| create_fields(state, caller, reach, a)).await,
        "rename_field" => run(args, |a| rename_field(state, caller, reach, a)).await,
        "update_field" => run(args, |a| update_field(state, caller, reach, a)).await,
        "delete_field" => run(args, |a| delete_field(state, caller, a)).await,
        "rename_table" => run(args, |a| rename_table(state, caller, a)).await,
        "delete_table" => run(args, |a| delete_table(state, caller, reach, a)).await,
        "list_apps" => run(args, |a| list_apps(state, a)).await,
        "get_app" => run(args, |a| get_app(state, me, a)).await,
        "new_app_prompt" => run(args, |a| new_app_prompt(state, me, a)).await,
        "check_app" => run(args, |a| check_app(state, me, a)).await,
        "list_versions" => run(args, |a| list_versions(state, me, a)).await,
        "create_app" => run(args, |a| create_app(state, caller, a)).await,
        "update_app" => run(args, |a| update_app(state, caller, a)).await,
        "restore_version" => run(args, |a| restore_version(state, caller, a)).await,
        _ => unreachable!("every tool in TOOLS is handled"),
    }
}

async fn run<A: DeserializeOwned, F: Future<Output = ApiResult<Value>>>(
    args: Value,
    f: impl FnOnce(A) -> F,
) -> ApiResult<Value> {
    let args = serde_json::from_value(args)
        .map_err(|err| ApiError::invalid_request(format!("Invalid arguments: {err}")))?;
    f(args).await
}

/// A field by ID, or else by name in any case.
fn find<'a>(fields: &'a [Field], key: &str) -> Option<&'a Field> {
    fields
        .iter()
        .find(|f| f.id == key)
        .or_else(|| fields.iter().find(|f| f.name.eq_ignore_ascii_case(key)))
}

/// The field ID for a name; unknown keys pass through for the API to report.
fn field_id(fields: &[Field], key: &str) -> String {
    find(fields, key).map_or_else(|| key.to_owned(), |f| f.id.clone())
}

fn ids_for_values(fields: &[Field], values: Map<String, Value>) -> BTreeMap<String, Value> {
    values
        .into_iter()
        .map(|(k, v)| (field_id(fields, &k), v))
        .collect()
}

/// A key of `where`, `fields` or `sort` as the API takes it: a built-in's
/// `@` name, which wins over a field of the same name, else a field ID.
fn query_key(fields: &[Field], key: &str) -> String {
    match Builtin::parse(key) {
        Some(b) => b.name().to_owned(),
        None => field_id(fields, key),
    }
}

/// What a `@createdBy` filter calls the token making the call.
const THIS_TOKEN: &str = "this token";

/// A `where` with field names swapped for IDs. `id` stays the row ID, and
/// "this token" in a `@createdBy` condition becomes the calling token's ID.
fn ids_for_where(fields: &[Field], token_id: &str, filter: Value) -> ApiResult<Value> {
    let Value::Object(obj) = filter else {
        return Ok(filter);
    };
    obj.into_iter()
        .map(|(k, v)| {
            Ok(match (k.as_str(), v) {
                ("and" | "or", Value::Array(items)) => (
                    k,
                    Value::Array(
                        items
                            .into_iter()
                            .map(|i| ids_for_where(fields, token_id, i))
                            .collect::<ApiResult<_>>()?,
                    ),
                ),
                ("id", v) => (k, v),
                (_, v) => {
                    let key = query_key(fields, &k);
                    let v = if key == Builtin::CreatedBy.name() {
                        creator_value(v, token_id, &format!("where.{k}"))?
                    } else {
                        v
                    };
                    (key, v)
                }
            })
        })
        .collect::<ApiResult<Map<_, _>>>()
        .map(Value::Object)
}

/// A `@createdBy` operand with "this token" swapped for the token's ID. Other
/// tokens can't be named: which rows they made isn't this token's to know.
fn creator_value(v: Value, token_id: &str, path: &str) -> ApiResult<Value> {
    Ok(match v {
        Value::String(s) if s.eq_ignore_ascii_case(THIS_TOKEN) => token_id.into(),
        Value::String(s) if s.starts_with(TOKEN_PREFIX) => {
            return Err(ApiError::invalid_query(
                path,
                "@createdBy takes a user ID, \"me\" or \"this token\"; other access tokens can't be named",
            ));
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|i| creator_value(i, token_id, path))
                .collect::<ApiResult<_>>()?,
        ),
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(op, x)| Ok((op, creator_value(x, token_id, path)?)))
                .collect::<ApiResult<_>>()?,
        ),
        v => v,
    })
}

/// Link fields into tables the token can't see.
fn hidden_links<'a>(fields: &'a [Field], reach: &Reach) -> Vec<&'a Field> {
    fields
        .iter()
        .filter(|f| {
            f.options
                .link_table_id
                .as_deref()
                .is_some_and(|t| !reach.sees(t))
        })
        .collect()
}

fn linked_ids(value: &Value) -> Vec<&str> {
    match value {
        Value::String(id) => vec![id],
        Value::Array(ids) => ids.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Drops the titles of records in tables the token can't see: links show
/// their row IDs, which are this table's data, but not what's in the other table.
fn hide_titles(
    fields: &[Field],
    reach: &Reach,
    records: &[TableRecord],
    titles: &mut BTreeMap<String, Option<String>>,
) {
    let hidden: HashSet<&str> = hidden_links(fields, reach)
        .iter()
        .map(|f| f.id.as_str())
        .collect();
    if hidden.is_empty() {
        return;
    }
    let mut keep = HashSet::new();
    let mut drop = HashSet::new();
    for r in records {
        for (field, value) in &r.fields {
            let into = if hidden.contains(field.as_str()) {
                &mut drop
            } else {
                &mut keep
            };
            into.extend(linked_ids(value).into_iter().map(str::to_owned));
        }
    }
    titles.retain(|id, _| !drop.contains(id) || keep.contains(id));
}

/// Refuses values for links into tables the token can't see: setting one
/// would show whether a row exists there.
fn check_link_writes<'a>(
    fields: &[Field],
    reach: &Reach,
    keys: impl IntoIterator<Item = &'a String>,
) -> ApiResult<()> {
    let hidden = hidden_links(fields, reach);
    for key in keys {
        if let Some(f) = hidden.iter().find(|f| f.id == *key) {
            return Err(ApiError::invalid_value(
                &f.name,
                format!(
                    "{} links to a table this access token can't see, so it can't set it",
                    f.name
                ),
            ));
        }
    }
    Ok(())
}

fn named_row(fields: &[Field], record: TableRecord) -> Value {
    let values: Map<String, Value> = record
        .fields
        .into_iter()
        .map(|(id, v)| {
            // A field named like a built-in comes back under its ID, so the two can't collide.
            let name = fields
                .iter()
                .find(|f| f.id == id && Builtin::parse(&f.name).is_none())
                .map_or(id, |f| f.name.clone());
            (name, v)
        })
        .collect();
    json!({ "id": record.id, "fields": values })
}

fn named_rows(fields: &[Field], res: RecordsResponse) -> Value {
    let rows: Vec<Value> = res
        .records
        .into_iter()
        .map(|r| named_row(fields, r))
        .collect();
    json!({ "rows": rows, "titles": res.titles })
}

async fn fields_of(state: &AppState, table_id: &str) -> ApiResult<Vec<Field>> {
    let mut conn = state.pool.acquire().await?;
    Ok(crate::query::Schema::load(&mut conn, table_id)
        .await?
        .fields)
}

async fn list_tables(state: AppState, me: CurrentUser, reach: &Reach) -> ApiResult<Value> {
    let Json(ws) = workspace::get(State(state), me).await?;
    let projects: Vec<Value> = ws
        .projects
        .iter()
        .filter(|p| reach.projects.contains(&p.id))
        .map(|p| {
            let tables: Vec<Value> = ws
                .tables
                .iter()
                .filter(|t| t.project_id == p.id && reach.sees(&t.id))
                .map(|t| json!({ "id": t.id, "name": t.name, "access": reach.level(&t.id) }))
                .collect();
            json!({ "id": p.id, "name": p.name, "tables": tables })
        })
        .collect();
    let users: Vec<Value> = ws
        .users
        .iter()
        .map(|u| json!({ "id": u.id, "name": u.name, "email": u.email, "active": u.active }))
        .collect();
    Ok(json!({ "projects": projects, "users": users }))
}

#[derive(Deserialize)]
struct TableArgs {
    table_id: String,
}

async fn get_table_schema(
    state: AppState,
    me: CurrentUser,
    reach: &Reach,
    a: TableArgs,
) -> ApiResult<Value> {
    let access = reach.level(&a.table_id);
    let Json(schema) = tables::get(State(state), me, Path(a.table_id)).await?;
    let mut out = schema_json(&schema, reach);
    out["access"] = json!(access);
    out["builtIns"] = builtins_json();
    Ok(out)
}

/// The built-in fields query_rows offers on every table.
fn builtins_json() -> Value {
    Builtin::ALL
        .iter()
        .map(|&b| {
            let (kind, note) = match b {
                Builtin::CreatedAt => (
                    "dateTime",
                    "When the row was made, as a UTC time. Filter with a date (a whole UTC day) or a time with its zone. Sortable.",
                ),
                Builtin::CreatedBy => (
                    "user",
                    "Who made the row: a user ID (a token's rows show its owner), null for forms and psql. Filter with a user ID, \"me\" or \"this token\".",
                ),
            };
            json!({ "name": b.name(), "type": kind, "operators": builtin_ops(b), "note": note })
        })
        .collect()
}

/// A table's schema as agents read it.
fn schema_json(schema: &TableSchema, reach: &Reach) -> Value {
    let fields: Vec<Value> = schema
        .fields
        .iter()
        .filter(|f| !f.broken)
        .map(|f| field_json(f, reach))
        .collect();
    let views: Vec<Value> = schema
        .views
        .iter()
        .map(|v| json!({ "id": v.id, "name": v.name, "type": v.view_type }))
        .collect();
    json!({
        "table": { "id": schema.table.id, "name": schema.table.name, "projectId": schema.table.project_id },
        "fields": fields,
        "views": views,
    })
}

fn field_json(f: &Field, reach: &Reach) -> Value {
    let mut out = json!({
        "id": f.id,
        "name": f.name,
        "type": f.field_type,
        "primary": f.primary,
        "operators": ops_for(Some(f.field_type)),
    });
    let o = &f.options;
    if let Some(choices) = &o.choices {
        out["choices"] = choices.iter().map(|c| c.name.clone()).collect();
    }
    if let Some(table) = &o.link_table_id {
        if reach.sees(table) {
            out["linkTableId"] = table.clone().into();
        } else {
            out["linkTableId"] = Value::Null;
            out["note"] = "Links to a table this access token can't see: it can't set this field, and linked rows show no titles.".into();
        }
        out["single"] = o.is_single_link().into();
    }
    if let Some(currency) = &o.currency {
        out["currency"] = currency.clone().into();
    }
    if let Some(decimals) = o.decimals {
        out["decimals"] = decimals.into();
    }
    if let Some(zone) = &o.time_zone {
        out["timeZone"] = zone.clone().into();
    }
    if let Some(default) = &o.default_value {
        out["default"] = default.clone();
    }
    out
}

#[derive(Deserialize)]
struct QueryArgs {
    table_id: String,
    #[serde(default, rename = "where")]
    filter: Option<Value>,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    sort: Option<Vec<SortArg>>,
    #[serde(default)]
    fields: Option<Vec<String>>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Deserialize)]
struct SortArg {
    field: String,
    dir: Value,
}

async fn query_rows(
    state: AppState,
    caller: &TokenUser,
    reach: &Reach,
    a: QueryArgs,
) -> ApiResult<Value> {
    let me = CurrentUser(caller.user.clone());
    let fields = fields_of(&state, &a.table_id).await?;
    let sort = a
        .sort
        .map(|items| {
            let items: Vec<Value> = items
                .into_iter()
                .map(|s| json!({ "field": query_key(&fields, &s.field), "dir": s.dir }))
                .collect();
            serde_json::from_value(items.into())
        })
        .transpose()
        .map_err(|err| ApiError::invalid_request(format!("Invalid sort: {err}")).at("sort"))?;
    let req = QueryRequest {
        filter: a
            .filter
            .map(|w| ids_for_where(&fields, &caller.token_id, w))
            .transpose()?,
        sort,
        search: a.search,
        fields: a
            .fields
            .map(|keys| keys.iter().map(|k| query_key(&fields, k)).collect()),
        limit: Some(a.limit.unwrap_or(DEFAULT_LIMIT)),
        offset: None,
        cursor: a.cursor,
    };
    let Json(mut res) =
        records::query(State(state), me.into(), Path(a.table_id), ApiJson(req)).await?;
    hide_titles(&fields, reach, &res.records, &mut res.titles);
    let rows: Vec<Value> = res
        .records
        .into_iter()
        .map(|r| named_row(&fields, r))
        .collect();
    Ok(json!({ "rows": rows, "total": res.total, "titles": res.titles, "cursor": res.cursor }))
}

#[derive(Deserialize)]
struct RowArgs {
    table_id: String,
    row_id: String,
}

async fn get_row(state: AppState, me: CurrentUser, reach: &Reach, a: RowArgs) -> ApiResult<Value> {
    let fields = fields_of(&state, &a.table_id).await?;
    let Json(mut detail) =
        records::get(State(state), me.into(), Path((a.table_id, a.row_id))).await?;
    hide_titles(&fields, reach, &detail.records, &mut detail.titles);
    let Some(record) = detail.records.into_iter().next() else {
        return Err(ApiError::not_found("No such row"));
    };
    let mut row = named_row(&fields, record);
    row["titles"] = json!(detail.titles);
    row["createdAt"] = detail.meta.created_at.into();
    row["createdBy"] = detail.meta.created_by.into();
    row["updatedAt"] = detail.meta.updated_at.into();
    Ok(row)
}

#[derive(Deserialize)]
struct SearchArgs {
    query: String,
}

async fn search_rows(
    state: AppState,
    me: CurrentUser,
    reach: &Reach,
    a: SearchArgs,
) -> ApiResult<Value> {
    let Json(res) = search::search(State(state), me, ApiJson(SearchRequest { q: a.query })).await?;
    let rows: Vec<Value> = res
        .records
        .iter()
        .filter(|h| reach.sees(&h.table_id))
        .map(|h| {
            let cells: Map<String, Value> =
                h.cells.iter().map(|c| (c.name.clone(), c.text.clone().into())).collect();
            json!({ "tableId": h.table_id, "rowId": h.record_id, "title": h.title, "matches": cells })
        })
        .collect();
    let fields: Vec<Value> = res
        .fields
        .iter()
        .filter(|f| reach.sees(&f.table_id))
        .map(|f| json!({ "tableId": f.table_id, "fieldId": f.field_id, "name": f.name }))
        .collect();
    let options: Vec<Value> = res
        .options
        .iter()
        .filter(|o| reach.sees(&o.table_id))
        .map(|o| json!({ "tableId": o.table_id, "field": o.field_name, "option": o.name }))
        .collect();
    Ok(json!({ "rows": rows, "fields": fields, "options": options }))
}

#[derive(Deserialize)]
struct CreateArgs {
    table_id: String,
    rows: Vec<Map<String, Value>>,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    on_conflict: Option<OnConflict>,
}

/// What `create_rows` does with a row whose key value is already in the table (#140).
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum OnConflict {
    Skip,
    Update,
}

async fn create_rows(
    state: AppState,
    me: CurrentUser,
    reach: &Reach,
    a: CreateArgs,
) -> ApiResult<Value> {
    let fields = fields_of(&state, &a.table_id).await?;
    let key = match (&a.key, a.on_conflict) {
        (None, None) => None,
        (None, Some(_)) => {
            return Err(ApiError::invalid_request(
                "on_conflict needs key: the field to match existing rows on",
            )
            .at("on_conflict"));
        }
        (Some(key), on) => Some((
            key_field(&fields, key)?.id.clone(),
            on.unwrap_or(OnConflict::Skip),
        )),
    };
    let records: Vec<RecordInput> = a
        .rows
        .into_iter()
        .map(|values| RecordInput {
            fields: ids_for_values(&fields, values),
        })
        .collect();
    check_link_writes(&fields, reach, records.iter().flat_map(|r| r.fields.keys()))?;
    if let Some((key, on)) = key {
        return create_keyed(state, me, reach, &fields, &a.table_id, records, &key, on).await;
    }
    let req = CreateRecordsRequest {
        records,
        before: None,
        after: None,
    };
    let Json(mut res) = records::create(
        State(state),
        me.into(),
        ClientTag(None),
        Path(a.table_id),
        ApiJson(req),
    )
    .await?;
    hide_titles(&fields, reach, &res.records, &mut res.titles);
    Ok(named_rows(&fields, res))
}

/// The field `create_rows` matches existing rows on. Only single-line text
/// types: their values are identifiers compared exactly. A default would give
/// every row sent without a key the same value, so a field with one is refused.
fn key_field<'a>(fields: &'a [Field], key: &str) -> ApiResult<&'a Field> {
    let f = find(fields, key).filter(|f| !f.broken).ok_or_else(|| {
        ApiError::invalid_request(format!("This table has no field '{key}' to use as key"))
            .at("key")
    })?;
    let refuse = |why: String| Err(ApiError::invalid_request(why).at("key"));
    if !matches!(
        f.field_type,
        FieldType::Text | FieldType::Email | FieldType::Phone | FieldType::Url
    ) {
        return refuse(format!(
            "{} is a {} field. A key must be a text, email, phone or url field.",
            f.name,
            json!(f.field_type).as_str().unwrap_or("different")
        ));
    }
    if f.options.default_value.is_some() {
        return refuse(format!(
            "{} has a default value, so it can't be a key: rows sent without one would all get the same value.",
            f.name
        ));
    }
    Ok(f)
}

/// An error about `records[j]` of a sub-request, pointed at `records[at[j]]` of the call.
fn renumber(mut err: ApiError, at: &[usize]) -> ApiError {
    if let Some(path) = &err.path
        && let Some(rest) = path.strip_prefix("records[")
        && let Some((j, rest)) = rest.split_once(']')
        && let Some(i) = j.parse::<usize>().ok().and_then(|j| at.get(j))
    {
        err.path = Some(format!("records[{i}]{rest}"));
    }
    err
}

/// `create_rows` with `key` (#140): rows whose key value is already in the
/// table are skipped or update that row; the rest are created. The match and
/// the writes share one transaction, and a transaction-scoped advisory lock on
/// (table, key field) runs keyed calls on the same key one at a time. Under
/// read committed each statement sees what was committed before it, so the
/// lookup after the lock sees every row an earlier keyed call added.
#[allow(clippy::too_many_arguments)]
async fn create_keyed(
    state: AppState,
    me: CurrentUser,
    reach: &Reach,
    fields: &[Field],
    table_id: &str,
    records: Vec<RecordInput>,
    key: &str,
    on: OnConflict,
) -> ApiResult<Value> {
    use crate::records::{self as writes, RecordUpdate, values};

    if records.len() > writes::MAX_RECORDS {
        return Err(ApiError::too_large("Send at most 1,000 records at a time"));
    }
    let caller: crate::auth::app_session::RecordCaller = me.into();
    let (mut tx, schema) =
        crate::api::records::begin_caller_write(&state, &caller, table_id, None).await?;
    // A call queued behind a large one may wait longer than the usual 3s.
    sqlx::query("SET LOCAL lock_timeout = '30s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("tabula.create_rows.key:{table_id}:{key}"))
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL lock_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    // Checked again under the table lock, in case it changed since.
    let key_field = key_field(&schema.fields, key)?;

    let mut keys = Vec::with_capacity(records.len());
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (i, r) in records.iter().enumerate() {
        let path = format!("records[{i}].fields.{key}");
        let value = match r.fields.get(key) {
            Some(v) => match values::parse_value(key_field, v, &path)? {
                values::Bound::Scalar(s) => s,
                _ => None,
            },
            None => None,
        };
        if let Some(v) = &value
            && let Some(first) = seen.insert(v.clone(), i)
        {
            return Err(ApiError::invalid_value(
                &path,
                format!(
                    "Rows {first} and {i} both have {} \"{v}\". Send each key value once; nothing was saved.",
                    key_field.name
                ),
            ));
        }
        keys.push(value);
    }

    // The first matching row in table order, by key value.
    let existing: HashMap<String, String> = if seen.is_empty() {
        HashMap::new()
    } else {
        let col = crate::ddl::ident(&key_field.db_name);
        sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(format!(
            "SELECT DISTINCT ON ({col}) {col}, _id FROM {} WHERE {col} = ANY($1) ORDER BY {col}, _order, _id",
            schema.table.qualified()
        )))
        .bind(seen.into_keys().collect::<Vec<_>>())
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect()
    };

    let n = records.len();
    let mut ids = vec![String::new(); n];
    let mut results = Vec::with_capacity(n);
    let (mut creates, mut create_at) = (Vec::new(), Vec::new());
    let (mut updates, mut update_at) = (Vec::new(), Vec::new());
    for (i, (r, value)) in records.into_iter().zip(&keys).enumerate() {
        match value.as_ref().and_then(|v| existing.get(v)) {
            None => {
                creates.push(r);
                create_at.push(i);
                results.push("created");
            }
            Some(id) => {
                ids[i] = id.clone();
                if on == OnConflict::Update {
                    updates.push(RecordUpdate {
                        id: id.clone(),
                        fields: r.fields,
                    });
                    update_at.push(i);
                    results.push("updated");
                } else {
                    results.push("skipped");
                }
            }
        }
    }
    if !creates.is_empty() {
        let req = CreateRecordsRequest {
            records: creates,
            before: None,
            after: None,
        };
        let new = writes::create(&mut tx, &schema, &req, Some(&caller.user.id))
            .await
            .map_err(|e| renumber(e, &create_at))?;
        for (i, id) in create_at.iter().zip(new) {
            ids[*i] = id;
        }
    }
    if !updates.is_empty() {
        let req = UpdateRecordsRequest { records: updates };
        writes::update(&mut tx, &schema, &req)
            .await
            .map_err(|e| renumber(e, &update_at))?;
    }
    let res = writes::read(&mut tx, &schema, &ids).await?;
    tx.commit().await?;
    state.events.totals.forget_table(table_id);

    let RecordsResponse {
        records: saved,
        mut titles,
    } = res;
    hide_titles(fields, reach, &saved, &mut titles);
    let mut by_id: HashMap<String, Value> = saved
        .into_iter()
        .map(|r| (r.id.clone(), named_row(fields, r)["fields"].take()))
        .collect();
    let count = |which: &str| results.iter().filter(|r| **r == which).count();
    let (created, skipped, updated) = (count("created"), count("skipped"), count("updated"));
    let rows: Vec<Value> = ids
        .into_iter()
        .zip(results)
        .map(|(id, result)| {
            let fields = by_id.remove(&id).unwrap_or(Value::Null);
            json!({ "id": id, "result": result, "fields": fields })
        })
        .collect();
    Ok(json!({
        "rows": rows,
        "titles": titles,
        "created": created,
        "skipped": skipped,
        "updated": updated,
    }))
}

#[derive(Deserialize)]
struct UpdateArgs {
    table_id: String,
    rows: Vec<UpdateRow>,
}

#[derive(Deserialize)]
struct UpdateRow {
    id: String,
    fields: Map<String, Value>,
}

async fn update_rows(
    state: AppState,
    me: CurrentUser,
    reach: &Reach,
    a: UpdateArgs,
) -> ApiResult<Value> {
    let fields = fields_of(&state, &a.table_id).await?;
    let records: Vec<RecordUpdate> = a
        .rows
        .into_iter()
        .map(|r| RecordUpdate {
            id: r.id,
            fields: ids_for_values(&fields, r.fields),
        })
        .collect();
    check_link_writes(&fields, reach, records.iter().flat_map(|r| r.fields.keys()))?;
    let req = UpdateRecordsRequest { records };
    let Json(mut res) = records::update(
        State(state),
        me.into(),
        ClientTag(None),
        Path(a.table_id),
        ApiJson(req),
    )
    .await?;
    hide_titles(&fields, reach, &res.records, &mut res.titles);
    Ok(named_rows(&fields, res))
}

#[derive(Deserialize)]
struct DeleteArgs {
    table_id: String,
    row_ids: Vec<String>,
}

async fn delete_rows(state: AppState, me: CurrentUser, a: DeleteArgs) -> ApiResult<Value> {
    let count = a.row_ids.len();
    let req = DeleteRecordsRequest { ids: a.row_ids };
    records::delete(State(state), me.into(), Path(a.table_id), ApiJson(req)).await?;
    Ok(json!({ "deleted": count }))
}

#[derive(Deserialize)]
struct CreateProjectArgs {
    name: String,
    #[serde(default)]
    color: Option<TagColor>,
}

async fn create_project(
    state: AppState,
    caller: &TokenUser,
    a: CreateProjectArgs,
) -> ApiResult<Value> {
    let req = CreateProjectRequest {
        name: a.name,
        color: a.color,
    };
    let project = projects::create_as(&state, Actor::Token(caller), req).await?;
    let mut out = json!({ "id": project.id, "name": project.name, "color": project.color });
    if caller.rules.restricted() {
        out["note"] = "This access token now has write on this project.".into();
    }
    Ok(out)
}

/// A new field as agents describe it: options flat beside name and type.
#[derive(Deserialize)]
struct FieldArg {
    name: String,
    #[serde(rename = "type")]
    field_type: String,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    decimals: Option<u8>,
    #[serde(default)]
    choices: Option<Vec<ChoiceArg>>,
    #[serde(default)]
    link_table_id: Option<String>,
    #[serde(default)]
    single: Option<bool>,
    #[serde(default)]
    time_zone: Option<String>,
    #[serde(default, rename = "default")]
    default: Option<Value>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ChoiceArg {
    Name(String),
    Full {
        name: String,
        #[serde(default)]
        color: Option<TagColor>,
    },
}

/// A type by its name, forgiving case, spaces, `_` and `-`: `single_select`
/// and `Single select` are both `singleSelect`.
fn parse_type(given: &str) -> Option<FieldType> {
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase()
    };
    let key = squash(given);
    FieldType::ALL
        .into_iter()
        .find(|t| squash(t.as_str()) == key)
}

fn field_request(i: usize, a: FieldArg) -> ApiResult<CreateFieldRequest> {
    let field_type = parse_type(&a.field_type).ok_or_else(|| {
        let names: Vec<&str> = FieldType::ALL.iter().map(|t| t.as_str()).collect();
        ApiError::invalid_value(
            &format!("fields[{i}].type"),
            format!(
                "No field type '{}'. Use one of: {}",
                a.field_type,
                names.join(", ")
            ),
        )
    })?;
    let choices = a.choices.map(|choices| {
        choices
            .into_iter()
            .enumerate()
            .map(|(n, c)| {
                let auto = TagColor::PALETTE[n % TagColor::PALETTE.len()];
                let (name, color) = match c {
                    ChoiceArg::Name(name) => (name, auto),
                    ChoiceArg::Full { name, color } => (name, color.unwrap_or(auto)),
                };
                Choice {
                    id: None,
                    name,
                    color,
                }
            })
            .collect()
    });
    Ok(CreateFieldRequest {
        name: a.name,
        field_type,
        options: Some(FieldOptions {
            choices,
            currency: a.currency,
            decimals: a.decimals,
            link_table_id: a.link_table_id,
            single: a.single,
            time_zone: a.time_zone,
            default_value: a.default,
        }),
    })
}

fn field_requests(args: Vec<FieldArg>) -> ApiResult<Vec<CreateFieldRequest>> {
    if args.len() > MAX_NEW_FIELDS {
        return Err(ApiError::invalid_value(
            "fields",
            format!("Add at most {MAX_NEW_FIELDS} fields at a time"),
        ));
    }
    args.into_iter()
        .enumerate()
        .map(|(i, a)| field_request(i, a))
        .collect()
}

/// Refuses links into tables the token can't see, with the same answer as a
/// missing table. The API checks this too; this says it in MCP's words.
fn check_link_targets(reqs: &[CreateFieldRequest], reach: &Reach) -> ApiResult<()> {
    for (i, req) in reqs.iter().enumerate() {
        let target = req
            .options
            .as_ref()
            .and_then(|o| o.link_table_id.as_deref());
        if let Some(t) = target
            && !reach.sees(t)
        {
            return Err(ApiError::invalid_value(
                &format!("fields[{i}].link_table_id"),
                format!("No table '{t}' is available to this access token to link to"),
            ));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct CreateTableArgs {
    project_id: String,
    name: String,
    #[serde(default)]
    fields: Vec<FieldArg>,
}

async fn create_table(
    state: AppState,
    caller: &TokenUser,
    reach: &Reach,
    a: CreateTableArgs,
) -> ApiResult<Value> {
    let reqs = field_requests(a.fields)?;
    check_link_targets(&reqs, reach)?;
    let schema = tables::create_as(
        &state,
        Actor::Token(caller),
        &a.project_id,
        &a.name,
        false,
        reqs,
    )
    .await?;
    Ok(schema_json(&schema, reach))
}

#[derive(Deserialize)]
struct CreateFieldsArgs {
    table_id: String,
    fields: Vec<FieldArg>,
}

async fn create_fields(
    state: AppState,
    caller: &TokenUser,
    reach: &Reach,
    a: CreateFieldsArgs,
) -> ApiResult<Value> {
    let reqs = field_requests(a.fields)?;
    if reqs.is_empty() {
        return Err(ApiError::invalid_value("fields", "Send at least one field"));
    }
    check_link_targets(&reqs, reach)?;
    let mut tx = crate::ddl::begin(&state.pool).await?;
    let fields =
        field_api::add_fields(&mut tx, Actor::Token(caller), &a.table_id, reqs, true).await?;
    tx.commit().await?;
    state.events.totals.forget_table(&a.table_id);
    let out: Vec<Value> = fields.iter().map(|f| field_json(f, reach)).collect();
    Ok(json!({ "fields": out }))
}

#[derive(Deserialize)]
struct RenameFieldArgs {
    table_id: String,
    field: String,
    name: String,
}

async fn rename_field(
    state: AppState,
    caller: &TokenUser,
    reach: &Reach,
    a: RenameFieldArgs,
) -> ApiResult<Value> {
    let fields = fields_of(&state, &a.table_id).await?;
    let Some(f) = find(&fields, &a.field) else {
        return Err(ApiError::invalid_value(
            "field",
            format!(
                "No field '{}' in this table. Call get_table_schema for its fields.",
                a.field
            ),
        ));
    };
    let field = field_api::rename_as(&state, Actor::Token(caller), &f.id, &a.name).await?;
    Ok(field_json(&field, reach))
}

/// A field by name or ID, or the error that sends the agent to get_table_schema.
fn field_named<'a>(fields: &'a [Field], key: &str) -> ApiResult<&'a Field> {
    find(fields, key).ok_or_else(|| {
        ApiError::invalid_value(
            "field",
            format!("No field '{key}' in this table. Call get_table_schema for its fields."),
        )
    })
}

/// Tells a present `null` apart from a missing key.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateFieldArgs {
    table_id: String,
    field: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "type")]
    field_type: Option<String>,
    #[serde(default)]
    add_choices: Vec<ChoiceArg>,
    #[serde(default)]
    change_choices: Vec<ChoiceChangeArg>,
    #[serde(default)]
    remove_choices: Vec<String>,
    #[serde(default)]
    choice_order: Option<Vec<String>>,
    #[serde(default)]
    decimals: Option<u8>,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    single: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    default: Option<Value>,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceChangeArg {
    option: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    color: Option<TagColor>,
}

/// The index of an option by name, exact first and then in any case.
fn choice_at(choices: &[Choice], name: &str, path: &str) -> ApiResult<usize> {
    choices
        .iter()
        .position(|c| c.name == name.trim())
        .or_else(|| {
            choices
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(name.trim()))
        })
        .ok_or_else(|| {
            let names: Vec<&str> = choices.iter().map(|c| c.name.as_str()).collect();
            ApiError::invalid_value(
                path,
                format!(
                    "No option '{name}'. The options are: {}",
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                ),
            )
        })
}

/// A single select's options after the agent's edits: changes and removals by
/// the current names, then additions, then the order.
fn edit_choices(mut choices: Vec<Choice>, a: &mut UpdateFieldArgs) -> ApiResult<Vec<Choice>> {
    // By ID, so a rename and a removal can't trip over each other's names.
    let id_at = |choices: &[Choice], name: &str, path: &str| -> ApiResult<Option<String>> {
        Ok(choices[choice_at(choices, name, path)?].id.clone())
    };
    let mut changes = Vec::new();
    for (i, c) in a.change_choices.drain(..).enumerate() {
        changes.push((
            id_at(&choices, &c.option, &format!("change_choices[{i}].option"))?,
            c,
        ));
    }
    let mut removed = Vec::new();
    for (i, name) in a.remove_choices.iter().enumerate() {
        removed.push(id_at(&choices, name, &format!("remove_choices[{i}]"))?);
    }
    for (id, c) in changes {
        let choice = choices
            .iter_mut()
            .find(|x| x.id == id)
            .expect("found above");
        if let Some(name) = c.name {
            choice.name = name;
        }
        if let Some(color) = c.color {
            choice.color = color;
        }
    }
    choices.retain(|c| !removed.contains(&c.id));
    for (i, c) in a.add_choices.drain(..).enumerate() {
        let auto = TagColor::PALETTE[choices.len() % TagColor::PALETTE.len()];
        let (name, color) = match c {
            ChoiceArg::Name(name) => (name, auto),
            ChoiceArg::Full { name, color } => (name, color.unwrap_or(auto)),
        };
        if choices.iter().any(|c| c.name == name.trim()) {
            return Err(ApiError::invalid_value(
                &format!("add_choices[{i}]"),
                format!("There's already an option '{}'", name.trim()),
            ));
        }
        choices.push(Choice {
            id: None,
            name,
            color,
        });
    }
    if let Some(order) = &a.choice_order {
        let mut first = Vec::new();
        for (i, name) in order.iter().enumerate() {
            let at = choice_at(&choices, name, &format!("choice_order[{i}]"))?;
            first.push(choices.remove(at));
        }
        first.append(&mut choices);
        choices = first;
    }
    Ok(choices)
}

async fn update_field(
    state: AppState,
    caller: &TokenUser,
    reach: &Reach,
    mut a: UpdateFieldArgs,
) -> ApiResult<Value> {
    let fields = fields_of(&state, &a.table_id).await?;
    let f = field_named(&fields, &a.field)?;
    let to = a
        .field_type
        .as_deref()
        .map(|t| {
            parse_type(t)
                .ok_or_else(|| ApiError::invalid_value("type", format!("No field type '{t}'")))
        })
        .transpose()?;
    let target = to.unwrap_or(f.field_type);
    let retyped = target != f.field_type;
    if retyped && target == FieldType::Link {
        return Err(ApiError::invalid_value(
            "type",
            "Fields can't be converted into links. Add a link field with create_fields instead.",
        ));
    }
    if retyped && hidden_links(std::slice::from_ref(f), reach).len() == 1 {
        return Err(ApiError::invalid_value(
            "type",
            format!(
                "{} links to a table this access token can't see, so its type can't be changed",
                f.name
            ),
        ));
    }

    let edits_choices = !a.add_choices.is_empty()
        || !a.change_choices.is_empty()
        || !a.remove_choices.is_empty()
        || a.choice_order.is_some();
    let only_for = |given: bool, key: &str, types: &[FieldType], what: &str| {
        if given && !types.contains(&target) {
            Err(ApiError::invalid_value(
                key,
                format!("{key} is only for {what} fields"),
            ))
        } else {
            Ok(())
        }
    };
    only_for(
        edits_choices,
        "add_choices, change_choices, remove_choices and choice_order",
        &[FieldType::SingleSelect, FieldType::MultiSelect],
        "singleSelect and multiSelect",
    )?;
    only_for(
        a.decimals.is_some(),
        "decimals",
        &[FieldType::Number, FieldType::Currency],
        "number and currency",
    )?;
    only_for(
        a.currency.is_some(),
        "currency",
        &[FieldType::Currency],
        "currency",
    )?;
    only_for(a.single.is_some(), "single", &[FieldType::Link], "link")?;
    if retyped && (!a.change_choices.is_empty() || !a.remove_choices.is_empty()) {
        return Err(ApiError::invalid_value(
            "change_choices",
            "A field becoming a select has no options to change or remove yet. List new ones with add_choices; its existing values become options too.",
        ));
    }
    let nothing = a.name.is_none()
        && to.is_none()
        && !edits_choices
        && a.decimals.is_none()
        && a.currency.is_none()
        && a.single.is_none()
        && a.default.is_none();
    if nothing {
        return Err(ApiError::invalid_request(
            "Nothing to change. Send at least one of name, type, add_choices, change_choices, remove_choices, choice_order, decimals, currency, single or default.",
        ));
    }

    let mut options = if retyped {
        FieldOptions::default()
    } else {
        f.options.clone()
    };
    if edits_choices {
        let current = if retyped {
            Vec::new()
        } else {
            f.options.choices.clone().unwrap_or_default()
        };
        options.choices = Some(edit_choices(current, &mut a)?);
    }
    if let Some(d) = a.decimals {
        options.decimals = Some(d);
    }
    if let Some(c) = a.currency.take() {
        options.currency = Some(c);
    }
    if let Some(single) = a.single {
        options.single = Some(single);
    }
    // A select's default follows its option through a rename or removal,
    // unless a new default is sent.
    let mut default_choice_id = None;
    match a.default.take() {
        Some(Value::Null) => options.default_value = None,
        Some(given) => {
            if target == FieldType::SingleSelect {
                let names_one = options
                    .choices
                    .iter()
                    .flatten()
                    .any(|c| Some(c.name.trim()) == given.as_str().map(str::trim));
                if !names_one {
                    return Err(ApiError::invalid_value(
                        "default",
                        format!("A singleSelect's default must be one of its options, not {given}"),
                    ));
                }
            }
            options.default_value = Some(given);
        }
        None if target == FieldType::SingleSelect && !retyped => {
            default_choice_id = f.options.choices.iter().flatten().find_map(|c| {
                (f.options.default_value.as_ref().and_then(Value::as_str) == Some(&c.name))
                    .then(|| c.id.clone())
                    .flatten()
            });
        }
        None => {}
    }

    let req = UpdateFieldRequest {
        name: a.name,
        field_type: to,
        options: Some(options),
        default_choice_id,
        primary: None,
    };
    let change = field_api::update_as(&state, Actor::Token(caller), &f.id, req, a.dry_run).await?;
    let mut out = match change.field {
        Some(field) => field_json(&field, reach),
        None => json!({ "dryRun": true }),
    };
    out["cleared"] = change.cleared.into();
    Ok(out)
}

#[derive(Deserialize)]
struct FieldKeyArgs {
    table_id: String,
    field: String,
}

async fn delete_field(state: AppState, caller: &TokenUser, a: FieldKeyArgs) -> ApiResult<Value> {
    let fields = fields_of(&state, &a.table_id).await?;
    let f = field_named(&fields, &a.field)?;
    let gone = field_api::delete_as(&state, Actor::Token(caller), &f.id).await?;
    Ok(json!({ "deleted": { "id": gone.id, "name": gone.name } }))
}

#[derive(Deserialize)]
struct RenameTableArgs {
    table_id: String,
    name: String,
}

async fn rename_table(state: AppState, caller: &TokenUser, a: RenameTableArgs) -> ApiResult<Value> {
    let table = tables::rename_as(&state, Actor::Token(caller), &a.table_id, &a.name).await?;
    Ok(json!({ "id": table.id, "name": table.name, "projectId": table.project_id }))
}

async fn delete_table(
    state: AppState,
    caller: &TokenUser,
    reach: &Reach,
    a: TableArgs,
) -> ApiResult<Value> {
    // Link fields elsewhere go with the table, so they need the same grant.
    let incoming: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT f.table_id, t.name::text, f.name::text FROM tabula.fields f
         JOIN tabula.tables t ON t.id = f.table_id
         WHERE f.type = 'link' AND f.options->>'linkTableId' = $1 AND f.table_id <> $1
         ORDER BY t.name, f.name",
    )
    .bind(&a.table_id)
    .fetch_all(&state.pool)
    .await?;
    if let Some((_, table, field)) = incoming
        .iter()
        .find(|(t, _, _)| reach.level(t) < TokenLevel::Delete)
    {
        let whose = if incoming.iter().any(|(t, _, _)| !reach.sees(t)) {
            "a table this access token can't see links to it".to_owned()
        } else {
            format!(
                "{table}'s {field} field links to it, and this access token can't delete in {table}"
            )
        };
        return Err(ApiError::invalid_request(format!(
            "This table can't be deleted over MCP: {whose}. Delete it in Tablue instead."
        )));
    }
    let name: Option<String> =
        sqlx::query_scalar("SELECT name::text FROM tabula.tables WHERE id = $1")
            .bind(&a.table_id)
            .fetch_optional(&state.pool)
            .await?;
    tables::delete_as(&state, Actor::Token(caller), &a.table_id).await?;
    let links: Vec<Value> = incoming
        .iter()
        .map(|(id, table, field)| json!({ "tableId": id, "table": table, "field": field }))
        .collect();
    Ok(json!({
        "deleted": { "id": a.table_id, "name": name },
        "deletedLinkFields": links,
    }))
}

#[derive(Deserialize)]
struct GrantArg {
    level: GrantLevel,
    #[serde(default)]
    fields: Option<Vec<String>>,
}

/// Access with table and field names swapped for IDs, and omitted fields
/// meaning all. Unknown keys pass through for `access::resolve` to report.
async fn access_ids(
    state: &AppState,
    project_id: Option<&str>,
    access: BTreeMap<String, GrantArg>,
) -> ApiResult<app::Access> {
    let mut conn = state.pool.acquire().await?;
    let tables: Vec<(String, String)> = match project_id {
        Some(project_id) => {
            sqlx::query_as("SELECT id, name FROM tabula.tables WHERE project_id = $1")
                .bind(project_id)
                .fetch_all(&mut *conn)
                .await?
        }
        // The Home app may use a table from any project.
        None => {
            sqlx::query_as("SELECT id, name FROM tabula.tables ORDER BY \"order\", id")
                .fetch_all(&mut *conn)
                .await?
        }
    };
    let mut out = app::Access::new();
    for (key, grant) in access {
        let table = tables
            .iter()
            .find(|(id, _)| *id == key)
            .or_else(|| {
                tables
                    .iter()
                    .find(|(_, name)| name.eq_ignore_ascii_case(&key))
            })
            .map_or(key, |(id, _)| id.clone());
        let fields: Vec<Field> = crate::meta::fields_of(&mut *conn, &table)
            .await?
            .into_iter()
            .filter(|f| !f.broken)
            .collect();
        let picked = match grant.fields {
            Some(keys) => keys.iter().map(|k| field_id(&fields, k)).collect(),
            None => fields.iter().map(|f| f.id.clone()).collect(),
        };
        out.insert(
            table,
            TableGrant {
                level: grant.level,
                fields: picked,
            },
        );
    }
    Ok(out)
}

/// Grants as agents read them: table and field names alongside IDs.
async fn named_access(state: &AppState, access: &app::Access) -> ApiResult<Value> {
    let mut conn = state.pool.acquire().await?;
    let mut out = Vec::new();
    for (table_id, grant) in access {
        let name: Option<String> =
            sqlx::query_scalar("SELECT name FROM tabula.tables WHERE id = $1")
                .bind(table_id)
                .fetch_optional(&mut *conn)
                .await?;
        let fields = crate::meta::fields_of(&mut *conn, table_id).await?;
        let names: Vec<&str> = grant
            .fields
            .iter()
            .filter_map(|id| fields.iter().find(|f| &f.id == id).map(|f| f.name.as_str()))
            .collect();
        out.push(
            json!({ "table": name, "tableId": table_id, "level": grant.level, "fields": names }),
        );
    }
    Ok(out.into())
}

async fn app_json(state: &AppState, app: &store::AppSummary) -> ApiResult<Value> {
    let access = store::grants(&state.pool, &app.id).await?;
    Ok(json!({
        "id": app.id,
        "name": app.name,
        "description": app.description,
        "projectId": app.project_id,
        "version": app.current_version,
        "access": named_access(state, &access).await?,
    }))
}

#[derive(Deserialize)]
struct ListAppsArgs {
    #[serde(default)]
    project_id: Option<String>,
}

async fn list_apps(state: AppState, a: ListAppsArgs) -> ApiResult<Value> {
    let mut apps = Vec::new();
    for app in store::summaries(&state.pool).await? {
        // The Home app has no project, so a project filter leaves it out.
        if a.project_id
            .as_deref()
            .is_none_or(|p| app.project_id.as_deref() == Some(p))
        {
            apps.push(app_json(&state, &app).await?);
        }
    }
    Ok(json!({ "apps": apps }))
}

#[derive(Deserialize)]
struct GetAppArgs {
    app_id: String,
    #[serde(default)]
    task: String,
}

async fn get_app(state: AppState, me: CurrentUser, a: GetAppArgs) -> ApiResult<Value> {
    let detail = {
        let mut conn = state.pool.acquire().await?;
        app_api::detail(&mut conn, &a.app_id, None).await?
    };
    let prompt = app_api::build_prompt(
        &state,
        &me.0.id,
        PromptRequest {
            project_id: None,
            app_id: Some(a.app_id),
            home: None,
            access: None,
            name: None,
            task: a.task,
            samples: None,
        },
    )
    .await?;
    let mut out = app_json(&state, &detail.app).await?;
    out["source"] = detail.source.into();
    out["lang"] = json!(detail.lang);
    out["report"] = json!(detail.report);
    out["dts"] = prompt.dts.into();
    out["prompt"] = prompt.prompt.into();
    Ok(out)
}

#[derive(Deserialize)]
struct NewPromptArgs {
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    home: bool,
    access: BTreeMap<String, GrantArg>,
    #[serde(default)]
    task: String,
    #[serde(default)]
    name: Option<String>,
}

async fn new_app_prompt(state: AppState, me: CurrentUser, a: NewPromptArgs) -> ApiResult<Value> {
    let project_id = one_scope(a.project_id, a.home)?;
    let access = access_ids(&state, project_id.as_deref(), a.access).await?;
    let res = app_api::build_prompt(
        &state,
        &me.0.id,
        PromptRequest {
            project_id,
            app_id: None,
            home: Some(a.home),
            access: Some(access),
            name: a.name,
            task: a.task,
            samples: None,
        },
    )
    .await?;
    Ok(json!({ "prompt": res.prompt, "dts": res.dts }))
}

/// `project_id` or `home: true`, never both and never neither.
fn one_scope(project_id: Option<String>, home: bool) -> ApiResult<Option<String>> {
    match (project_id, home) {
        (Some(project_id), false) => Ok(Some(project_id)),
        (None, true) => Ok(None),
        _ => Err(ApiError::invalid_request(
            "Send exactly one of project_id, or home: true",
        )),
    }
}

#[derive(Deserialize)]
struct CheckArgs {
    source: String,
    #[serde(default = "tsx")]
    lang: Lang,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    home: bool,
    #[serde(default)]
    access: Option<BTreeMap<String, GrantArg>>,
}

fn tsx() -> Lang {
    Lang::Tsx
}

async fn check_app(state: AppState, me: CurrentUser, a: CheckArgs) -> ApiResult<Value> {
    let access = match (&a.project_id, a.home, a.access) {
        (Some(project_id), false, Some(access)) => {
            Some(access_ids(&state, Some(project_id), access).await?)
        }
        (None, true, Some(access)) => Some(access_ids(&state, None, access).await?),
        _ => None,
    };
    let req = CheckAppRequest {
        source: a.source,
        lang: a.lang,
        app_id: a.app_id,
        project_id: a.project_id,
        home: Some(a.home),
        access,
    };
    let Json(report) = app_api::check_app(State(state), me, ApiJson(req)).await?;
    Ok(json!(report))
}

#[derive(Deserialize)]
struct AppArgs {
    app_id: String,
}

async fn list_versions(state: AppState, me: CurrentUser, a: AppArgs) -> ApiResult<Value> {
    let Json(versions) = app_api::versions(State(state), me, Path(a.app_id)).await?;
    Ok(json!({ "versions": versions }))
}

fn by(caller: &TokenUser) -> By<'_> {
    By {
        user_id: &caller.user.id,
        token_name: Some(&caller.name),
    }
}

#[derive(Deserialize)]
struct CreateAppArgs {
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    home: bool,
    name: String,
    #[serde(default)]
    description: Option<String>,
    access: BTreeMap<String, GrantArg>,
    source: String,
    #[serde(default = "tsx")]
    lang: Lang,
}

async fn create_app(state: AppState, caller: &TokenUser, a: CreateAppArgs) -> ApiResult<Value> {
    let project_id = one_scope(a.project_id, a.home)?;
    let access = access_ids(&state, project_id.as_deref(), a.access).await?;
    let req = CreateAppRequest {
        name: a.name,
        description: a.description,
        access,
        source: a.source,
        lang: a.lang,
        icon: None,
    };
    let detail = app_api::create_app(&state.pool, by(caller), project_id.as_deref(), req).await?;
    Ok(json!({
        "app": app_json(&state, &detail.app).await?,
        "version": detail.app.current_version,
        "report": detail.report,
    }))
}

#[derive(Deserialize)]
struct UpdateAppArgs {
    app_id: String,
    source: String,
    #[serde(default = "tsx")]
    lang: Lang,
    base_version: i32,
}

async fn update_app(state: AppState, caller: &TokenUser, a: UpdateAppArgs) -> ApiResult<Value> {
    let req = SaveVersionRequest {
        source: a.source,
        lang: a.lang,
        base_version: a.base_version,
    };
    let detail = app_api::save_version_by(&state.pool, by(caller), &a.app_id, req).await?;
    Ok(json!({ "version": detail.app.current_version, "report": detail.report }))
}

#[derive(Deserialize)]
struct RestoreArgs {
    app_id: String,
    version: i32,
    base_version: i32,
}

async fn restore_version(state: AppState, caller: &TokenUser, a: RestoreArgs) -> ApiResult<Value> {
    let detail = app_api::restore_by(
        &state.pool,
        by(caller),
        &a.app_id,
        a.version,
        a.base_version,
    )
    .await?;
    Ok(json!({ "version": detail.app.current_version, "restoredFrom": a.version }))
}
