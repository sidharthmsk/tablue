//! The prompt for an AI to write or change an app, and the app's
//! `tabula.d.ts` (apps spec §5). Both are built from data the handler loads,
//! so the dialog and MCP get the same text. Neither holds a secret.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde_json::Value;

use crate::meta::{Field, FieldType};

use super::{GrantLevel, Lang};

pub struct PromptTable {
    pub id: String,
    pub name: String,
    /// Set for the workspace's Home app, whose table names can repeat.
    pub project: Option<String>,
    pub level: GrantLevel,
    /// The granted fields, primary first.
    pub fields: Vec<Field>,
}

pub struct Current {
    pub version: i32,
    pub lang: Lang,
    pub source: String,
}

/// A table the workspace has, for the Home app's "grant more" list.
pub struct WorkspaceTable {
    pub project: String,
    pub id: String,
    pub name: String,
}

pub struct PromptInput {
    pub name: String,
    /// None for the workspace's Home app.
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub tables: Vec<PromptTable>,
    /// Every table the app can see by ID, for naming link targets.
    pub table_names: BTreeMap<String, String>,
    /// Every table in the workspace when this is the Home app.
    pub workspace_tables: Option<Vec<WorkspaceTable>>,
    pub task: String,
    /// Change mode: the code to change.
    pub current: Option<Current>,
    /// Up to 5 records per granted table, as the record API returns them.
    pub samples: Option<BTreeMap<String, Vec<Value>>>,
}

pub fn file_name(lang: Lang) -> &'static str {
    match lang {
        Lang::Ts => "app.ts",
        Lang::Tsx => "app.tsx",
        Lang::Js => "app.js",
    }
}

/// "single select: Draft, Sent, Paid", "link to tbl_K3pd9W (Clients), one record".
fn describe(f: &Field, table_names: &BTreeMap<String, String>) -> String {
    let o = &f.options;
    let mut s = match f.field_type {
        FieldType::Text => "single line text".to_owned(),
        FieldType::LongText => "long text".to_owned(),
        FieldType::Number => format!("number, {} decimals", o.decimals.unwrap_or(0)),
        FieldType::Currency => format!(
            "currency, {}, {} decimals",
            o.currency.as_deref().unwrap_or("INR"),
            o.decimals.unwrap_or(2)
        ),
        FieldType::SingleSelect => {
            let names: Vec<&str> = o
                .choices
                .iter()
                .flatten()
                .map(|c| c.name.as_str())
                .collect();
            format!("single select: {}", names.join(", "))
        }
        FieldType::MultiSelect => {
            let names: Vec<&str> = o_choices(f).collect();
            format!("multi select: {}", names.join(", "))
        }
        FieldType::Date => "date, YYYY-MM-DD".to_owned(),
        FieldType::DateTime => format!(
            "date and time, ISO 8601 in UTC like 2025-09-01T09:30:00Z; shown in {}",
            o.time_zone.as_deref().unwrap_or("UTC")
        ),
        FieldType::Checkbox => "checkbox".to_owned(),
        FieldType::Link => {
            let target = o.link_table_id.as_deref().unwrap_or("");
            let name = table_names
                .get(target)
                .map(|n| format!(" ({n})"))
                .unwrap_or_default();
            let count = if o.is_single_link() {
                "one record"
            } else {
                "many records"
            };
            format!("link to {target}{name}, {count}")
        }
        FieldType::User => "user (a user ID)".to_owned(),
        FieldType::Email => "email".to_owned(),
        FieldType::Phone => "phone".to_owned(),
        FieldType::Url => "url".to_owned(),
        FieldType::Attachment => "attachment: files uploaded in Tablue".to_owned(),
    };
    if f.primary {
        s.push_str(", primary");
    }
    s
}

/// The TypeScript type of a field's value, as the record API sends it.
fn value_type(f: &Field) -> String {
    match f.field_type {
        FieldType::Number | FieldType::Currency => "number | null".to_owned(),
        FieldType::Checkbox => "boolean".to_owned(),
        FieldType::Link => "RecordId[] | null".to_owned(),
        FieldType::Attachment => "Attachment[] | null".to_owned(),
        FieldType::SingleSelect => {
            let mut s: String = o_choices(f)
                .map(|c| format!("{} | ", ts_string(c)))
                .collect();
            s.push_str("null");
            s
        }
        FieldType::MultiSelect => {
            let names: Vec<String> = o_choices(f).map(ts_string).collect();
            if names.is_empty() {
                "string[] | null".to_owned()
            } else {
                format!("({})[] | null", names.join(" | "))
            }
        }
        _ => "string | null".to_owned(),
    }
}

fn o_choices(f: &Field) -> impl Iterator<Item = &str> {
    f.options.choices.iter().flatten().map(|c| c.name.as_str())
}

fn ts_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

/// A JSDoc line can't hold `*/`.
fn doc(s: &str) -> String {
    s.replace("*/", "* /")
}

fn fields_type(t: &PromptTable) -> String {
    format!("Fields_{}", t.id)
}

/// The `@tabula/ui` module's types, kept beside the SDK's in `tabula.d.ts`.
const UI_DTS: &str = include_str!("ui.d.ts");

pub fn dts(input: &PromptInput) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "// tabula.d.ts for {}, generated by Tablue for this app's access.\n\
         // Ask Tablue for a new copy after changing the app's access.",
        input.name
    );
    out.push_str(
        r#"declare module 'tablue' {
  export type RecordId = string;
  export type Value = string | number | boolean | string[] | null;
  export type Operand = Value | { [op: string]: Value };
  /** `{ fld_x: value }`, `{ fld_x: { op: value } }`, `{ and: [...] }` or `{ or: [...] }`. */
  export type Where = { and: Where[] } | { or: Where[] } | { [fieldId: string]: Operand };
  export interface Sort<F> { field: keyof F & string; dir: 'asc' | 'desc' }
  export interface TableRecord<F> { id: RecordId; fields: Partial<F> }
  /** When and by whom a record was made, for a record's footer. */
  export interface RecordMeta { createdAt: string; createdBy: string | null; updatedAt: string }
  /** The primary value of every linked record, by ID. */
  export type Titles = Record<RecordId, string | null>;
  export interface AppFieldChoice { name: string; color: string }
  /** A granted field, with just what the app needs to find and use it. */
  export interface AppField {
    id: string;
    name: string;
    type: string;
    primary: boolean;
    /** Single select choices, in order. */
    choices?: AppFieldChoice[];
    /** Number and currency: digits after the decimal point. */
    decimals?: number;
    /** Currency: an ISO 4217 code. */
    currency?: string;
    /** Link: the table it points at, and whether it holds one record. */
    linkTableId?: string;
    single?: boolean;
  }
  /** A workspace member. A user field's value is one of their IDs. */
  export interface AppMember { id: string; name: string; initials: string; color: string; active: boolean }
  export interface Query<F> {
    where?: Where;
    sort?: Sort<F>[];
    search?: string;
    /** Field IDs to return; all granted fields when omitted. */
    fields?: (keyof F & string)[];
    /** 1 to 500; 100 when omitted. */
    limit?: number;
    /** From the previous page. */
    cursor?: string;
  }
  export interface Page<F> { records: TableRecord<F>[]; total: number; cursor: string | null; titles: Titles }
  export type AggFn = 'count' | 'sum' | 'avg' | 'min' | 'max' | 'empty' | 'filled';
  export interface Group { value: Value; count: number }
  /** One file in an attachment field. */
  export interface Attachment { id: string; name: string; size: number; type: string }

  export interface ReadHandle<F> {
    /** The granted table's name. */
    readonly name: string;
    /** 'write' when create, update and remove work. */
    readonly level: 'read' | 'write';
    /** The granted fields, in the table's field order. */
    readonly fields: AppField[];
    /** A granted field by its name (case-insensitive) or ID. */
    field(nameOrId: string): AppField | undefined;
    list(query?: Query<F>): Promise<Page<F>>;
    get(recordId: RecordId): Promise<{ record: TableRecord<F>; titles: Titles; meta: RecordMeta }>;
    groups(query: { field: keyof F & string; where?: Where; search?: string }): Promise<Group[]>;
    /** One value per item, in order. */
    aggregate(query: { items: { field: keyof F & string; fn: AggFn }[]; where?: Where; search?: string }): Promise<(number | string | null)[]>;
    /** Called after any change to the table, debounced. Returns an unsubscribe function. */
    onChange(fn: () => void): () => void;
  }
  export interface WriteHandle<F> extends ReadHandle<F> {
    create(fields: Partial<F>): Promise<TableRecord<F>>;
    create(fields: Partial<F>[]): Promise<TableRecord<F>[]>;
    update(recordId: RecordId, fields: Partial<F>): Promise<TableRecord<F>>;
    updateMany(updates: { id: RecordId; fields: Partial<F> }[]): Promise<TableRecord<F>[]>;
    remove(recordIds: RecordId | RecordId[]): Promise<void>;
    /**
     * Stores a file for an attachment field and returns it. Put it in the field with create or
     * update: `{ fld_x: [...(old ?? []), file] }`. Get the file from an `<input type="file">`.
     */
    upload(fieldId: keyof F & string, file: Blob, name?: string): Promise<Attachment>;
  }
"#,
    );
    for t in &input.tables {
        let level = match t.level {
            GrantLevel::Write => "read and write",
            GrantLevel::Read => "read only",
        };
        let _ = writeln!(out, "\n  /** {} ({level}) */", doc(&t.name));
        let _ = writeln!(out, "  export interface {} {{", fields_type(t));
        for f in &t.fields {
            let _ = writeln!(
                out,
                "    /** {}: {} */\n    {}: {};",
                doc(&f.name),
                doc(&describe(f, &input.table_names)),
                f.id,
                value_type(f)
            );
        }
        out.push_str("  }\n");
    }
    out.push_str("\n  export interface Tables {\n");
    for t in &input.tables {
        let handle = match t.level {
            GrantLevel::Write => "WriteHandle",
            GrantLevel::Read => "ReadHandle",
        };
        let _ = writeln!(out, "    {}: {handle}<{}>;", t.id, fields_type(t));
    }
    out.push_str("  }\n");
    out.push_str(
        r#"  export type TableId = keyof Tables;

  /** One granted table, narrowed to the fields the app may use. */
  export interface AppTableSchema {
    id: TableId;
    name: string;
    level: 'read' | 'write';
    /** The granted fields, in the table's field order. Always includes the primary. */
    fields: AppField[];
  }

  /** What SDK calls reject with: the server's error code, message and the path it's about. */
  export interface TabulaError extends Error { name: 'TabulaError'; code: string; path?: string }

  export interface Tabula {
    /** The granted tables' schemas, in grant order. */
    readonly tables: AppTableSchema[];
    /** A granted table. Any other ID throws a TabulaError with code 'app_forbidden'. */
    table<T extends TableId>(tableId: T): Tables[T];
    /** Opens the record's panel over the app. */
    openRecord(tableId: TableId, recordId: RecordId): void;
    toast(text: string): void;
    /** Opens a web, mailto or tel link in a new tab; call it from a click. Plain <a href> can't leave the frame. */
    openUrl(url: string): void;
    readonly theme: 'light' | 'dark';
    onThemeChange(fn: (theme: 'light' | 'dark') => void): () => void;
    readonly user: { id: string; name: string; email: string };
    /** Everyone in the workspace, for user fields. */
    readonly users: readonly AppMember[];
    /** True on Home, where the frame grows to fit the app; false on its own page. */
    readonly fit: boolean;
    readonly app: { id: string; version: number };
  }

  /** The default export. Return a function to clean up when the app unloads. */
  export type Mount = (root: HTMLElement, tabula: Tabula) => void | (() => void) | Promise<void | (() => void)>;
}
"#,
    );
    out.push('\n');
    out.push_str(UI_DTS);
    out
}

/// Rows padded into columns, two spaces apart.
fn columns(rows: &[Vec<String>], indent: &str) -> String {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..n)
        .map(|i| {
            rows.iter()
                .filter_map(|r| r.get(i))
                .map(|c| c.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut out = String::new();
    for r in rows {
        let mut line = indent.to_owned();
        for (i, c) in r.iter().enumerate() {
            line.push_str(c);
            if i + 1 < r.len() {
                line.push_str(&" ".repeat(widths[i] - c.chars().count() + 2));
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// A short example using the first granted table.
fn example(input: &PromptInput) -> String {
    let Some(t) = input.tables.first() else {
        return "// This app has no tables yet. Grant some in Tablue to read records.\n".to_owned();
    };
    let var = "table";
    let mut out = format!("const {var} = tabula.table('{}'); // {}\n", t.id, t.name);
    let filter = t
        .fields
        .iter()
        .find(|f| f.field_type == FieldType::SingleSelect && o_choices(f).next().is_some());
    let sort = t.fields.iter().find(|f| {
        matches!(
            f.field_type,
            FieldType::Date | FieldType::DateTime | FieldType::Number | FieldType::Currency
        )
    });
    let mut query = Vec::new();
    if let Some(f) = filter {
        query.push(format!(
            "  where: {{ {}: {} }},",
            f.id,
            ts_string(o_choices(f).next().unwrap_or(""))
        ));
    }
    if let Some(f) = sort {
        query.push(format!("  sort: [{{ field: '{}', dir: 'asc' }}],", f.id));
    }
    if query.is_empty() {
        let _ = writeln!(out, "const {{ records, titles }} = await {var}.list();");
    } else {
        let _ = writeln!(
            out,
            "const {{ records, titles }} = await {var}.list({{\n{}\n}});",
            query.join("\n")
        );
    }
    if let Some(p) = t.fields.first() {
        let _ = writeln!(
            out,
            "// records[0] = {{ id: 'rec_…', fields: {{ {}: …, … }} }}",
            p.id
        );
    }
    if t.level == GrantLevel::Write
        && let Some(f) = filter
    {
        let last = o_choices(f).last().unwrap_or("");
        let _ = writeln!(
            out,
            "await {var}.update(records[0].id, {{ {}: {} }});",
            f.id,
            ts_string(last)
        );
    }
    let _ = writeln!(
        out,
        "{var}.onChange(render);            // re-run after any edit"
    );
    let _ = writeln!(out, "tabula.openRecord('{}', records[0].id);", t.id);
    out.push_str("tabula.toast('Saved');\n");
    out
}

const UI: &str = "\
Tokens: --tb-bg, --tb-bg-subtle, --tb-bg-muted, --tb-bg-hover, --tb-text, --tb-text-2, --tb-text-3,
--tb-line, --tb-line-soft, --tb-accent, --tb-accent-soft, --tb-accent-ink, --tb-chart-1 … --tb-chart-4,
--tb-tag-<color> and --tb-tag-<color>-fg (gray, blue, green, orange, purple, red, yellow),
--tb-space-1 … --tb-space-8 (4 to 40 px), --tb-radius-sm, --tb-radius, --tb-radius-md, --tb-radius-lg.

Classes:
- Type: tb-title, tb-heading, tb-label, tb-meta, tb-mono, tb-num (tabular numbers)
- Buttons: tb-btn, with tb-btn--primary, tb-btn--ghost, tb-btn--danger, tb-btn--sm
- Inputs: tb-input; a labelled field is <label class=\"tb-field\"><span class=\"tb-field__label\">…</span><input class=\"tb-input\"></label>
- tb-segmented: a row of <button aria-pressed=\"true|false\">
- tb-tag, with tb-tag--gray | blue | green | orange | purple | red | yellow
- tb-stat with tb-stat__label and tb-stat__value
- tb-table (a plain <table>), tb-list with tb-list__row
";

const UI_GUIDE: &str = "\
Build the interface from `@tabula/ui`, Tablue's own components, so the app looks and behaves like \
the rest of the workspace in every theme. Their types are at the end of `tabula.d.ts` above. In a \
.js app, use them through `createElement` from `react`.

- Wrap the app in one `Page` with a `title`, and its main action in `actions`. Group with \
`Section`, `Card`, `Stack`, `Row` and `Grid`; don't set your own margins and font sizes.
- Forms: `Field` around `FieldInput`, which picks the right control for a record field: a \
`Select` for single select and user fields, a `MultiSelect` for multiple select, `DateInput`, \
`Checkbox`, a number box, a Markdown \
editor for long text and a `RecordPicker` for links. For values that aren't fields, use `Input`, \
`TextArea`, `Select`, `MultiSelect`, `DateInput` or `Checkbox`. Never use `<select>` or `<input type=\"date\">`: \
they show the browser's controls, not Tablue's. `choiceOptions(field)` gives a select's \
choices in their colors, `userOptions()` the workspace's people.
- Records: `Table` (with `sortable` columns and `onSort` for clickable headers), or `List` with \
`ListItem`, showing each value with `FieldValue`, which formats every field type. Put \
`SearchInput` and `Segmented` filters in a `Toolbar` above. Show `EmptyState` when there are \
none and `Loading` while they load. Open a record with `tabula.openRecord`.
- Totals: `Stat` in a `Grid`; `ProgressBar` and `Badge` for progress and counts; `Avatar` for a person.
- Actions: `Button` (one `variant=\"primary\"` per screen), `IconButton`, `MenuButton`, and \
`Dialog` for a form. Don't use `<form onSubmit>`: the frame's sandbox blocks submission, so \
handle Enter and the button's click yourself. Ask before deleting with `await confirm({ title, danger: true })`, never \
`window.confirm`, and report a finished action with `toast`. Links leave the frame only through \
`tabula.openUrl` from a click; `FieldValue` does that for email, phone and url fields.
- Colors only from `var(--tb-*)` tokens, never fixed ones, so light and dark both work. \
The page's `data-theme` is light, white, dark or black.

```tsx
<Page title=\"Invoices\" actions={<Button variant=\"primary\" icon=\"plus\" onClick={add}>New invoice</Button>}>
  <Toolbar>
    <SearchInput value={search} onChange={setSearch} />
    <Segmented label=\"Status\" value={status} options={['All', 'Draft', 'Paid']} onChange={setStatus} />
  </Toolbar>
  <Card padded={false}>
    <Table rows={records} rowKey={(r) => r.id} columns={columns} onRowClick={open}
      empty={<EmptyState title=\"No invoices yet\">Add the first with New invoice.</EmptyState>} />
  </Card>
</Page>
```

For anything the components don't cover, the stylesheet has these tokens and classes:

";

pub fn prompt(input: &PromptInput) -> String {
    let file = input
        .current
        .as_ref()
        .map_or("app.tsx", |c| file_name(c.lang));
    let mut out = String::new();
    let _ = writeln!(out, "# {}, a Tablue app\n", input.name);
    let _ = writeln!(
        out,
        "Write `{file}`: one {} module. Tablue runs it in a sandboxed page with its UI stylesheet \
         and an SDK client limited to the data below.\n",
        if file.ends_with(".js") {
            "JavaScript"
        } else {
            "TypeScript"
        }
    );
    let _ = writeln!(
        out,
        "- The default export is `mount(root, tabula)`. `root` is an empty element filling the page; \
         `tabula` is the SDK client. Return a function to clean up, if you need one.\n\
         - React 19 is available from `react`, `react/jsx-runtime` and \
         `react-dom/client` (JSX works in .tsx). Tablue's own components are in `@tabula/ui` (see UI below). \
         The tiptap editor is available from `@tiptap/core`, \
         `@tiptap/react`, `@tiptap/starter-kit`, `@tiptap/extension-list` and `@tiptap/markdown`. \
         There is nothing else: no npm packages and no CDNs.\n\
         - There is no network. `fetch`, `XMLHttpRequest`, `WebSocket` and remote images don't work; \
         all data comes through `tabula`.\n\
         - `eval` and `new Function` don't work.\n"
    );
    if file.ends_with(".js") {
        out.push_str("```js\n");
        out.push_str(
            "/** @param {HTMLElement} root @param {import('tablue').Tabula} tabula */\n\
             export default function mount(root, tabula) {\n\
             \x20 root.innerHTML = '<h1 class=\"tb-title\">Hello</h1>';\n\
             }\n",
        );
    } else {
        out.push_str("```tsx\n");
        out.push_str(
            "import { createRoot } from 'react-dom/client';\n\
             import { Page } from '@tabula/ui';\n\
             import type { Tabula } from 'tablue'; // types only, from tabula.d.ts below\n\n\
             export default function mount(root: HTMLElement, tabula: Tabula) {\n\
             \x20 const r = createRoot(root);\n\
             \x20 r.render(<App tabula={tabula} />);\n\
             \x20 return () => r.unmount();\n\
             }\n\n\
             function App({ tabula }: { tabula: Tabula }) {\n\
             \x20 return <Page title=\"Hello\">…</Page>;\n\
             }\n",
        );
    }
    out.push_str("```\n\n");

    match (&input.project_id, &input.project_name) {
        (Some(project_id), Some(project_name)) => {
            let _ = writeln!(out, "## Project\n\n{project_id}  {project_name}\n");
        }
        _ => out.push_str(
            "## Where it runs\n\nThis is the workspace's Home app. It renders at full width at the \
             top of Home, under the search box, and its frame grows to fit its content (up to \
             2400 px). Keep it compact: a dashboard someone glances at when they land. It also \
             opens full screen at its own page. `tabula.fit` is true on Home: don't size anything \
             to the viewport (`100vh`, `height: 100%`) then.\n\n",
        ),
    }

    out.push_str(
        "## Access\n\nThe server enforces this. Any other table or field returns 403.\n\n",
    );
    if input.tables.is_empty() {
        out.push_str("No tables.\n");
    } else {
        let rows: Vec<Vec<String>> = input
            .tables
            .iter()
            .map(|t| {
                let mut row = vec![t.id.clone(), t.name.clone()];
                if input.project_id.is_none() {
                    row.push(t.project.clone().unwrap_or_default());
                }
                row.push(match t.level {
                    GrantLevel::Write => "read, write".to_owned(),
                    GrantLevel::Read => "read".to_owned(),
                });
                row.push(format!(
                    "{} field{}",
                    t.fields.len(),
                    if t.fields.len() == 1 { "" } else { "s" }
                ));
                row
            })
            .collect();
        if input.project_id.is_none() {
            let mut head = vec!["Table".to_owned(), "Name".to_owned(), "Project".to_owned()];
            head.push("Access".to_owned());
            head.push("Fields".to_owned());
            let mut all = vec![head];
            all.extend(rows);
            out.push_str(&columns(&all, ""));
        } else {
            out.push_str(&columns(&rows, ""));
        }
    }
    out.push('\n');

    if let Some(tables) = &input.workspace_tables {
        out.push_str(
            "## Tables in the workspace\n\nEvery table, by project. Edit app grants more; the app \
             can't use one until it is granted.\n\n",
        );
        let mut project = "";
        for t in tables {
            if t.project != project {
                if !project.is_empty() {
                    out.push('\n');
                }
                let _ = writeln!(out, "{}", t.project);
                project = &t.project;
            }
            let _ = writeln!(out, "  {}  {}", t.id, t.name);
        }
        out.push('\n');
    }

    if !input.tables.is_empty() {
        out.push_str("## Fields\n\n");
        for t in &input.tables {
            let _ = writeln!(out, "{}  {}", t.name, t.id);
            let rows: Vec<Vec<String>> = t
                .fields
                .iter()
                .map(|f| {
                    vec![
                        f.id.clone(),
                        f.name.clone(),
                        describe(f, &input.table_names),
                    ]
                })
                .collect();
            out.push_str(&columns(&rows, "  "));
        }
        out.push('\n');
    }

    out.push_str("## SDK\n\n");
    out.push_str(
        "Every method returns a promise and rejects with a `TabulaError` (`code`, `message`, `path`). \
         The types, generated for this app's access:\n\n",
    );
    out.push_str("```ts\n");
    out.push_str(&dts(input));
    out.push_str("```\n\nFor example:\n\n```ts\n");
    out.push_str(&example(input));
    out.push_str("```\n\n");

    out.push_str("## Values\n\n");
    out.push_str(
        "Values must have the right JSON type; nothing is converted. Text, email, phone and url are \
         strings. Numbers and currency are numbers. Checkboxes are true or false. Dates are \
         \"YYYY-MM-DD\" strings. Dates with times are ISO 8601 strings, read back in UTC like \
         \"2025-09-01T09:30:00Z\". Single selects are the option's name. Users are user IDs. Links are \
         arrays of record IDs, even for one record; `titles` in each response has their primary \
         values. Attachments are lists of files: add one with `upload`, then write the list. Empty values are null.\n\n\
         Filters: `{ fld_x: value }` is equality; operators are `{ fld_x: { op: value } }` with \
         is, isNot, contains, gt, gte, lt, lte, before, after, in (a list), has (a linked record ID) \
         and empty (true or false). Combine with `{ and: [...] }` and `{ or: [...] }`.\n\n",
    );

    out.push_str("## UI\n\n");
    out.push_str(UI_GUIDE);
    out.push_str(UI);
    out.push('\n');
    out.push_str(
        "Rich text, when the app needs a document:\n\
         ```ts\n\
         const editor = useEditor({ extensions: [StarterKit, Markdown], content, contentType: 'markdown' });\n\
         editor.getMarkdown(); // save this string; hand it back as `content`\n\
         ```\n\n",
    );

    out.push_str("## Rules\n\n");
    out.push_str(
        "- Refer to tables and fields by ID, never by name: names change.\n\
         - Only use the tables and fields listed under Access.\n\
         - Handle empty values and empty tables.\n\n",
    );

    if let Some(samples) = &input.samples {
        out.push_str("## Sample records\n\nReal records, so you can see the data's shape.\n\n");
        for t in &input.tables {
            let rows = samples.get(&t.id).map(Vec::as_slice).unwrap_or_default();
            let _ = writeln!(out, "{}  {}", t.name, t.id);
            out.push_str("```json\n");
            if rows.is_empty() {
                out.push_str("[]\n");
            }
            for r in rows {
                out.push_str(&serde_json::to_string(r).unwrap_or_default());
                out.push('\n');
            }
            out.push_str("```\n");
        }
        out.push('\n');
    }

    match &input.current {
        None => {
            out.push_str("## Task\n\n");
            out.push_str(input.task.trim());
            out.push('\n');
        }
        Some(c) => {
            out.push_str("## What should change\n\n");
            out.push_str(input.task.trim());
            out.push_str("\n\n");
            let _ = writeln!(out, "## Current code (v{})\n", c.version);
            let fence = if c.source.contains("```") {
                "````"
            } else {
                "```"
            };
            let _ = writeln!(out, "{fence}{}\n{}", c.lang.as_str(), c.source.trim_end());
            let _ = writeln!(out, "{fence}\n");
            let _ = writeln!(out, "Return the complete updated `{}`.", file_name(c.lang));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        color::TagColor,
        meta::{Choice, FieldOptions},
    };
    use serde_json::json;

    fn field(id: &str, name: &str, t: FieldType, options: FieldOptions, primary: bool) -> Field {
        Field {
            id: id.into(),
            table_id: String::new(),
            name: name.into(),
            db_name: String::new(),
            field_type: t,
            options,
            primary,
            order: 0.0,
            broken: false,
        }
    }

    fn choice(name: &str) -> Choice {
        Choice {
            id: None,
            name: name.into(),
            color: TagColor::Gray,
        }
    }

    fn input(current: bool, samples: bool) -> PromptInput {
        let plain = FieldOptions::default;
        let invoices = PromptTable {
            id: "tbl_8sKd2L".into(),
            name: "Invoices".into(),
            project: None,
            level: GrantLevel::Write,
            fields: vec![
                field("fld_a1Xk9p", "Invoice", FieldType::Text, plain(), true),
                field(
                    "fld_b7Lq2m",
                    "Client",
                    FieldType::Link,
                    FieldOptions {
                        link_table_id: Some("tbl_K3pd9W".into()),
                        single: Some(true),
                        ..plain()
                    },
                    false,
                ),
                field(
                    "fld_c3Wn8r",
                    "Status",
                    FieldType::SingleSelect,
                    FieldOptions {
                        choices: Some(["Draft", "Sent", "Paid", "Overdue"].map(choice).to_vec()),
                        ..plain()
                    },
                    false,
                ),
                field(
                    "fld_d5Ht4v",
                    "Amount",
                    FieldType::Currency,
                    FieldOptions {
                        currency: Some("INR".into()),
                        decimals: Some(0),
                        ..plain()
                    },
                    false,
                ),
                field("fld_f9Pd3k", "Due", FieldType::Date, plain(), false),
                field("fld_k2Qp7z", "Sent", FieldType::Checkbox, plain(), false),
                field("fld_g4Mb7t", "Owner", FieldType::User, plain(), false),
            ],
        };
        let clients = PromptTable {
            id: "tbl_K3pd9W".into(),
            name: "Clients".into(),
            project: None,
            level: GrantLevel::Read,
            fields: vec![
                field("fld_h8Rc1w", "Name", FieldType::Text, plain(), true),
                field("fld_j6Vf5n", "Email", FieldType::Email, plain(), false),
            ],
        };
        PromptInput {
            name: "Cash flow".into(),
            project_id: Some("prj_4Tq9Wm".into()),
            project_name: Some("Studio ops".into()),
            tables: vec![invoices, clients],
            table_names: [
                ("tbl_8sKd2L".into(), "Invoices".into()),
                ("tbl_K3pd9W".into(), "Clients".into()),
            ]
            .into(),
            workspace_tables: None,
            task: "Show collected, awaiting and overdue totals for Invoices.".into(),
            current: current.then(|| Current {
                version: 3,
                lang: Lang::Tsx,
                source: "export default function mount(root) {\n  root.textContent = 'hi';\n}\n"
                    .into(),
            }),
            samples: samples.then(|| {
                [(
                    "tbl_8sKd2L".into(),
                    vec![json!({ "id": "rec_1", "fields": { "fld_a1Xk9p": "INV-1043", "fld_c3Wn8r": "Paid" } })],
                )]
                .into()
            }),
        }
    }

    #[test]
    fn new_app_prompt() {
        insta::assert_snapshot!(prompt(&input(false, false)));
    }

    #[test]
    fn change_prompt_with_samples() {
        insta::assert_snapshot!(prompt(&input(true, true)));
    }

    #[test]
    fn workspace_prompt() {
        let mut i = input(false, false);
        i.name = "Home".into();
        i.project_id = None;
        i.project_name = None;
        for t in &mut i.tables {
            t.project = Some(if t.id == "tbl_8sKd2L" {
                "Studio ops".into()
            } else {
                "Clients".into()
            });
        }
        i.workspace_tables = Some(vec![
            WorkspaceTable {
                project: "Studio ops".into(),
                id: "tbl_8sKd2L".into(),
                name: "Invoices".into(),
            },
            WorkspaceTable {
                project: "Clients".into(),
                id: "tbl_K3pd9W".into(),
                name: "Clients".into(),
            },
        ]);
        insta::assert_snapshot!(prompt(&i));
    }

    #[test]
    fn declarations() {
        insta::assert_snapshot!(dts(&input(false, false)));
    }

    #[test]
    fn no_tables() {
        let mut i = input(false, false);
        i.tables.clear();
        let p = prompt(&i);
        assert!(p.contains("No tables."));
        assert!(dts(&i).contains("export interface Tables {\n  }"));
    }
}
