//! Upload checks (apps spec §4). What can't work in the sandbox is an
//! error; what probably won't is a warning. The server enforces grants on
//! every request anyway, so these exist to catch an AI's mistakes early.

use std::collections::{BTreeSet, HashMap};

use oxc::{
    allocator::Allocator,
    ast::ast::*,
    ast_visit::{Visit, walk},
    parser::Parser,
    semantic::{Scoping, SemanticBuilder},
    span::SourceType,
};

use super::{Access, CheckReport, GrantLevel, Issue, Lang};

/// Larger sources are refused before parsing.
pub const MAX_SOURCE: usize = 512 * 1024;

/// Everything an app may import. Tablue serves these itself.
pub const IMPORTS: [&str; 9] = [
    "react",
    "react/jsx-runtime",
    "react-dom/client",
    "@tiptap/core",
    "@tiptap/react",
    "@tiptap/starter-kit",
    "@tiptap/extension-list",
    "@tiptap/markdown",
    "@tabula/ui",
];

/// Globals that always fail in the sandbox.
const BLOCKED: [&str; 8] = [
    "fetch",
    "XMLHttpRequest",
    "WebSocket",
    "EventSource",
    "eval",
    "Function",
    "require",
    "importScripts",
];
const NETWORK: [&str; 5] = [
    "fetch",
    "XMLHttpRequest",
    "WebSocket",
    "EventSource",
    "sendBeacon",
];
const GLOBAL_OBJECTS: [&str; 3] = ["window", "globalThis", "self"];
const WRITES: [&str; 5] = ["create", "update", "updateMany", "remove", "upload"];

pub fn source_type(lang: Lang) -> SourceType {
    match lang {
        Lang::Ts => SourceType::ts().with_module(true),
        Lang::Tsx => SourceType::tsx().with_module(true),
        Lang::Js => SourceType::jsx(),
    }
}

/// 1-based line and column of a byte offset, counting columns in characters.
fn position(source: &str, offset: u32) -> (u32, u32) {
    let mut offset = (offset as usize).min(source.len());
    while !source.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &source[..offset];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line as u32, col as u32)
}

fn blocked_message(name: &str) -> String {
    if NETWORK.contains(&name) {
        format!("{name} doesn't work in apps: they have no network. Use the tabula SDK")
    } else if name == "require" || name == "importScripts" {
        format!("{name} doesn't work in apps. Import from react or react-dom/client")
    } else {
        format!("{name} doesn't work in apps")
    }
}

/// `x.table('tbl_…')` → the table ID.
fn table_call<'b>(e: &'b Expression) -> Option<&'b str> {
    let Expression::CallExpression(c) = e else {
        return None;
    };
    let Expression::StaticMemberExpression(m) = &c.callee else {
        return None;
    };
    if m.property.name != "table" {
        return None;
    }
    match c.arguments.first() {
        Some(Argument::StringLiteral(s)) => Some(s.value.as_str()),
        _ => None,
    }
}

struct Checker<'s> {
    scoping: &'s Scoping,
    access: &'s Access,
    errors: Vec<(u32, String)>,
    warnings: Vec<(u32, String)>,
    /// Variables bound to `tabula.table('tbl_…')`, by name.
    handles: HashMap<String, String>,
    /// Every table or field ID the code mentions.
    mentioned: BTreeSet<String>,
    /// The source reads `tabula.tables`, so it finds its grants at runtime.
    uses_tables: bool,
    /// UI warnings already given; each is given once.
    ui_warned: BTreeSet<UiWarning>,
}

/// Places an app drifts from Tablue's look (apps spec §4). Only the first of each is reported.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum UiWarning {
    Select,
    DateInput,
    FixedColor,
    BrowserDialog,
    Form,
}

impl UiWarning {
    fn message(self) -> &'static str {
        match self {
            UiWarning::Select => {
                "Use Select from @tabula/ui instead of <select>, so the dropdown looks like Tablue's"
            }
            UiWarning::DateInput => {
                "Use DateInput from @tabula/ui instead of <input type=\"date\">, so the calendar looks like Tablue's"
            }
            UiWarning::FixedColor => {
                "Use var(--tb-*) colors instead of fixed ones, so the app works in light and dark"
            }
            UiWarning::Form => {
                "A <form> can't submit in an app's sandbox; handle Enter and the button's click instead of onSubmit"
            }
            UiWarning::BrowserDialog => {
                "Use confirm or toast from @tabula/ui instead of the browser's confirm, alert and prompt, which a sandboxed app can't show"
            }
        }
    }
}

/// Blocked in a frame without allow-modals: they return at once and show nothing.
const BROWSER_DIALOGS: [&str; 3] = ["confirm", "alert", "prompt"];

const DATE_TYPES: [&str; 2] = ["date", "datetime-local"];

/// The offset of a fixed hex color in a piece of text: a string that is just
/// one (`'#e5e5e5'`), or one in a CSS declaration (`color: #333`, `border: 1px
/// solid #ddd`). "Order #123" isn't one.
fn hex_color(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(p) = text[i..].find('#') {
        let at = i + p;
        let run = b[at + 1..]
            .iter()
            .take_while(|c| c.is_ascii_hexdigit())
            .count();
        let end = at + 1 + run;
        let bounded =
            end == b.len() || !(b[end].is_ascii_alphanumeric() || b[end] == b'_' || b[end] == b'-');
        if matches!(run, 3 | 4 | 6 | 8) && bounded {
            if at == 0 && end == b.len() {
                return Some(at);
            }
            // The declaration it's in: from the last `;`, `{` or line break.
            let start = text[..at].rfind([';', '{', '\n']).map_or(0, |s| s + 1);
            let decl = text[start..at].trim_start();
            if let Some(colon) = decl.find(':') {
                let name = &decl[..colon];
                if !name.is_empty() && name.bytes().all(|c| c.is_ascii_lowercase() || c == b'-') {
                    return Some(at);
                }
            }
        }
        i = at + 1;
    }
    None
}

/// Literal markup that would show a native select or date picker.
fn native_control(text: &str) -> Option<(usize, UiWarning)> {
    let lower = text.to_ascii_lowercase();
    if let Some(at) = lower.find("<select") {
        return Some((at, UiWarning::Select));
    }
    for t in DATE_TYPES {
        for q in ['"', '\''] {
            if let Some(at) = lower.find(&format!("type={q}{t}{q}")) {
                return Some((at, UiWarning::DateInput));
            }
        }
    }
    None
}

impl Checker<'_> {
    fn is_global(&self, i: &IdentifierReference) -> bool {
        self.scoping
            .get_reference(i.reference_id())
            .symbol_id()
            .is_none()
    }

    fn global_named(&self, e: &Expression, names: &[&str]) -> bool {
        matches!(e, Expression::Identifier(i) if names.contains(&i.name.as_str()) && self.is_global(i))
    }

    fn granted(&self, id: &str) -> bool {
        if id.starts_with("tbl_") {
            self.access.contains_key(id)
        } else {
            self.access
                .values()
                .any(|g| g.fields.iter().any(|f| f == id))
        }
    }

    fn ui_warn(&mut self, at: u32, kind: UiWarning) {
        if self.ui_warned.insert(kind) {
            self.warnings.push((at, kind.message().to_owned()));
        }
    }

    /// Native controls and fixed colors in a string or template that starts at `at`.
    fn scan_ui(&mut self, text: &str, at: u32) {
        if let Some((p, kind)) = native_control(text) {
            self.ui_warn(at + p as u32, kind);
        }
        if let Some(p) = hex_color(text) {
            self.ui_warn(at + p as u32, UiWarning::FixedColor);
        }
    }

    /// Finds `tbl_xxxxxx` and `fld_xxxxxx` in a piece of text that starts at `at`.
    fn scan(&mut self, text: &str, at: u32) {
        let b = text.as_bytes();
        let mut i = 0;
        while i + 4 <= b.len() {
            let starts_id = (b[i..].starts_with(b"tbl_") || b[i..].starts_with(b"fld_"))
                && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'));
            if !starts_id {
                i += 1;
                continue;
            }
            let end = b[i + 4..]
                .iter()
                .position(|c| !c.is_ascii_alphanumeric())
                .map_or(b.len(), |p| i + 4 + p);
            if end - (i + 4) == 6 && (end == b.len() || b[end] != b'_') {
                let id = &text[i..end];
                self.mentioned.insert(id.to_owned());
                if !self.granted(id) {
                    let kind = if id.starts_with("tbl_") {
                        "tables"
                    } else {
                        "fields"
                    };
                    self.errors.push((
                        at + i as u32,
                        format!("{id} isn't one of the {kind} this app can use"),
                    ));
                }
            }
            i = end;
        }
    }
}

impl<'a> Visit<'a> for Checker<'_> {
    /// Types are erased, so nothing in them runs.
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_import_declaration(&mut self, d: &ImportDeclaration<'a>) {
        let type_only = d.import_kind.is_type()
            || d.specifiers.as_ref().is_some_and(|s| {
                !s.is_empty()
                    && s.iter().all(|s| {
                        matches!(s, ImportDeclarationSpecifier::ImportSpecifier(s) if s.import_kind.is_type())
                    })
            });
        if !type_only && !IMPORTS.contains(&d.source.value.as_str()) {
            self.errors.push((
                d.span.start,
                format!(
                    "Apps can only import React, the tiptap editor and @tabula/ui, not '{}'",
                    d.source.value
                ),
            ));
        }
    }

    fn visit_export_all_declaration(&mut self, d: &ExportAllDeclaration<'a>) {
        self.errors.push((
            d.span.start,
            format!(
                "Apps can only import React, the tiptap editor and @tabula/ui, not '{}'",
                d.source.value
            ),
        ));
    }

    fn visit_export_from_declaration(&mut self, d: &ExportFromDeclaration<'a>) {
        self.errors.push((
            d.span.start,
            format!(
                "Apps can only import React, the tiptap editor and @tabula/ui, not '{}'",
                d.source.value
            ),
        ));
    }

    fn visit_import_expression(&mut self, e: &ImportExpression<'a>) {
        self.errors.push((
            e.span.start,
            "Apps can't load code with import()".to_owned(),
        ));
        walk::walk_import_expression(self, e);
    }

    fn visit_identifier_reference(&mut self, i: &IdentifierReference<'a>) {
        if BLOCKED.contains(&i.name.as_str()) && self.is_global(i) {
            self.errors.push((i.span.start, blocked_message(&i.name)));
        }
    }

    fn visit_static_member_expression(&mut self, m: &StaticMemberExpression<'a>) {
        let p = m.property.name.as_str();
        if p == "tables" {
            self.uses_tables = true;
        }
        if (BLOCKED.contains(&p) && self.global_named(&m.object, &GLOBAL_OBJECTS))
            || (p == "sendBeacon" && self.global_named(&m.object, &["navigator"]))
        {
            self.errors.push((m.span.start, blocked_message(p)));
            return;
        }
        walk::walk_static_member_expression(self, m);
    }

    fn visit_variable_declarator(&mut self, d: &VariableDeclarator<'a>) {
        if let (Some(name), Some(init)) = (d.id.get_identifier_name(), &d.init)
            && let Some(table) = table_call(init)
        {
            self.handles.insert(name.to_string(), table.to_owned());
        }
        walk::walk_variable_declarator(self, d);
    }

    fn visit_call_expression(&mut self, c: &CallExpression<'a>) {
        if let Expression::StaticMemberExpression(m) = &c.callee {
            let method = m.property.name.as_str();
            if WRITES.contains(&method) {
                let table = match &m.object {
                    Expression::Identifier(i) => self.handles.get(i.name.as_str()).cloned(),
                    other => table_call(other).map(str::to_owned),
                };
                if let Some(table) = table
                    && self
                        .access
                        .get(&table)
                        .is_some_and(|g| g.level == GrantLevel::Read)
                {
                    self.warnings.push((
                        c.span.start,
                        format!("{table} access is read only, so {method} will fail"),
                    ));
                }
            }
            if method == "open" && self.global_named(&m.object, &GLOBAL_OBJECTS) {
                self.warnings.push((
                    c.span.start,
                    "Apps can't open windows; open a link with tabula.openUrl".to_owned(),
                ));
            }
            if BROWSER_DIALOGS.contains(&method) && self.global_named(&m.object, &GLOBAL_OBJECTS) {
                self.ui_warn(c.span.start, UiWarning::BrowserDialog);
            }
        } else if self.global_named(&c.callee, &BROWSER_DIALOGS) {
            self.ui_warn(c.span.start, UiWarning::BrowserDialog);
        }
        walk::walk_call_expression(self, c);
    }

    fn visit_assignment_expression(&mut self, a: &AssignmentExpression<'a>) {
        let navigates = match &a.left {
            AssignmentTarget::AssignmentTargetIdentifier(i) => {
                i.name == "location" && self.is_global(i)
            }
            AssignmentTarget::StaticMemberExpression(m) => {
                m.property.name == "location" || self.global_named(&m.object, &["location"])
            }
            _ => false,
        };
        if navigates {
            self.warnings.push((
                a.span.start,
                "Apps can't leave their page; this navigation will be stopped".to_owned(),
            ));
        }
        walk::walk_assignment_expression(self, a);
    }

    fn visit_string_literal(&mut self, s: &StringLiteral<'a>) {
        self.scan(s.value.as_str(), s.span.start + 1);
        self.scan_ui(s.value.as_str(), s.span.start + 1);
    }

    fn visit_template_element(&mut self, t: &TemplateElement<'a>) {
        self.scan(t.value.raw.as_str(), t.span.start);
        self.scan_ui(t.value.raw.as_str(), t.span.start);
    }

    fn visit_jsx_opening_element(&mut self, e: &JSXOpeningElement<'a>) {
        if let JSXElementName::Identifier(name) = &e.name {
            if name.name == "select" {
                self.ui_warn(e.span.start, UiWarning::Select);
            } else if name.name == "form" {
                self.ui_warn(e.span.start, UiWarning::Form);
            } else if name.name == "input" {
                let date = e.attributes.iter().any(|a| {
                    matches!(a, JSXAttributeItem::Attribute(a)
                        if matches!(&a.name, JSXAttributeName::Identifier(n) if n.name == "type")
                        && matches!(&a.value, Some(JSXAttributeValue::StringLiteral(v)) if DATE_TYPES.contains(&v.value.as_str())))
                });
                if date {
                    self.ui_warn(e.span.start, UiWarning::DateInput);
                }
            }
        }
        walk::walk_jsx_opening_element(self, e);
    }

    fn visit_jsx_text(&mut self, t: &JSXText<'a>) {
        self.scan(t.value.as_str(), t.span.start);
    }

    fn visit_identifier_name(&mut self, n: &IdentifierName<'a>) {
        self.scan(n.name.as_str(), n.span.start);
    }
}

enum DefaultExport {
    /// A function; its name if it has one.
    Function(Option<String>),
    NotAFunction,
    Missing,
}

fn default_export(program: &Program) -> DefaultExport {
    let mut local: Option<&str> = None;
    for s in &program.body {
        match s {
            Statement::ExportDefaultDeclaration(d) => match &d.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                    return DefaultExport::Function(f.id.as_ref().map(|i| i.name.to_string()));
                }
                ExportDefaultDeclarationKind::ArrowFunctionExpression(_)
                | ExportDefaultDeclarationKind::FunctionExpression(_) => {
                    return DefaultExport::Function(None);
                }
                ExportDefaultDeclarationKind::Identifier(i) => local = Some(i.name.as_str()),
                _ => return DefaultExport::NotAFunction,
            },
            Statement::ExportNamedDeclaration(d) => {
                for sp in &d.specifiers {
                    if sp.exported.name() == "default" {
                        local = Some(sp.local.name().as_str());
                    }
                }
            }
            _ => {}
        }
    }
    let Some(name) = local else {
        return DefaultExport::Missing;
    };
    for s in &program.body {
        match s {
            Statement::FunctionDeclaration(f) if f.id.as_ref().is_some_and(|i| i.name == name) => {
                return DefaultExport::Function(Some(name.to_owned()));
            }
            Statement::VariableDeclaration(v) => {
                for d in &v.declarations {
                    if d.id.get_identifier_name().is_some_and(|n| n == name) {
                        return match d.init {
                            Some(
                                Expression::ArrowFunctionExpression(_)
                                | Expression::FunctionExpression(_),
                            ) => DefaultExport::Function(Some(name.to_owned())),
                            _ => DefaultExport::NotAFunction,
                        };
                    }
                }
            }
            _ => {}
        }
    }
    DefaultExport::NotAFunction
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Runs the upload checks. `implicit` holds fields granted automatically
/// (primary fields), which never get an "unused" warning.
pub fn check(
    source: &str,
    lang: Lang,
    access: &Access,
    implicit: &BTreeSet<String>,
) -> CheckReport {
    let issue = |(offset, message): (u32, String)| {
        let (line, col) = position(source, offset);
        Issue { line, col, message }
    };
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type(lang)).parse();
    if !parsed.diagnostics.is_empty() {
        let errors = parsed
            .diagnostics
            .iter()
            .map(|d| {
                issue((
                    d.labels.first().map_or(0, |l| l.offset()),
                    d.message.to_string(),
                ))
            })
            .collect();
        return CheckReport {
            ok: false,
            errors,
            warnings: Vec::new(),
            summary: String::new(),
        };
    }
    let program = parsed.program;
    let semantic = SemanticBuilder::new().build(&program).semantic;
    let mut checker = Checker {
        scoping: semantic.scoping(),
        access,
        errors: Vec::new(),
        warnings: Vec::new(),
        handles: HashMap::new(),
        mentioned: BTreeSet::new(),
        uses_tables: false,
        ui_warned: BTreeSet::new(),
    };
    let name = match default_export(&program) {
        DefaultExport::Function(name) => name,
        DefaultExport::Missing => {
            checker.errors.push((
                0,
                "Export a default function: export default function mount(root, tabula)".to_owned(),
            ));
            None
        }
        DefaultExport::NotAFunction => {
            checker.errors.push((
                0,
                "The default export must be a function that takes (root, tabula)".to_owned(),
            ));
            None
        }
    };
    checker.visit_program(&program);

    // `tabula.tables` finds the grants at runtime, so nothing is statically unused.
    if !checker.uses_tables {
        for (table, grant) in access {
            if !checker.mentioned.contains(table) {
                checker.warnings.push((
                    0,
                    format!("{table} is granted but never used. Consider removing its access"),
                ));
                continue;
            }
            for f in &grant.fields {
                if !checker.mentioned.contains(f) && !implicit.contains(f) {
                    checker.warnings.push((
                        0,
                        format!("{f} is granted but never used. Consider removing its access"),
                    ));
                }
            }
        }
    }

    let tables = access
        .keys()
        .filter(|t| checker.mentioned.contains(*t))
        .count();
    let fields = access
        .values()
        .flat_map(|g| &g.fields)
        .filter(|f| checker.mentioned.contains(*f) || implicit.contains(*f))
        .count();
    let imports: BTreeSet<&str> = program
        .body
        .iter()
        .filter_map(|s| match s {
            Statement::ImportDeclaration(d) if IMPORTS.contains(&d.source.value.as_str()) => {
                Some(d.source.value.as_str())
            }
            _ => None,
        })
        .collect();
    let mut summary = vec![format!(
        "Exports {}",
        name.as_deref().unwrap_or("a default function")
    )];
    summary.push(format!(
        "uses {}, {}",
        plural(tables, "table", "tables"),
        plural(fields, "field", "fields")
    ));
    if !imports.is_empty() {
        summary.push(format!(
            "imports {}",
            imports.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }

    let mut errors: Vec<Issue> = checker.errors.into_iter().map(issue).collect();
    errors.sort_by_key(|i| (i.line, i.col));
    CheckReport {
        ok: errors.is_empty(),
        errors,
        warnings: checker.warnings.into_iter().map(issue).collect(),
        summary: summary.join(" · "),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::apps::{Access, GrantLevel, Lang, TableGrant};

    /// Invoices (write: name, status, amount) and Clients (read: name).
    fn access() -> Access {
        Access::from([
            (
                "tbl_Inv001".to_owned(),
                TableGrant {
                    level: GrantLevel::Write,
                    fields: vec![
                        "fld_Name01".into(),
                        "fld_Stat01".into(),
                        "fld_Amt001".into(),
                    ],
                },
            ),
            (
                "tbl_Cli001".to_owned(),
                TableGrant {
                    level: GrantLevel::Read,
                    fields: vec!["fld_CName1".into()],
                },
            ),
        ])
    }

    fn implicit() -> BTreeSet<String> {
        BTreeSet::from(["fld_Name01".to_owned(), "fld_CName1".to_owned()])
    }

    fn run(source: &str) -> CheckReport {
        check(source, Lang::Tsx, &access(), &implicit())
    }

    fn messages(issues: &[Issue]) -> Vec<String> {
        issues
            .iter()
            .map(|i| format!("{}:{} {}", i.line, i.col, i.message))
            .collect()
    }

    const GOOD: &str = r#"import { createRoot } from 'react-dom/client';
import type { Tabula } from 'tablue';

function App({ tabula }: { tabula: Tabula }) {
  return <div className="tb-stat">Invoices</div>;
}

export default function mount(root: HTMLElement, tabula: Tabula) {
  const invoices = tabula.table('tbl_Inv001');
  const clients = tabula.table('tbl_Cli001');
  invoices.update('rec_1', { fld_Stat01: 'Paid', fld_Amt001: 1 });
  clients.list({ fields: ['fld_CName1'] });
  createRoot(root).render(<App tabula={tabula} />);
}
"#;

    #[test]
    fn a_good_app_passes_with_a_summary() {
        let r = run(GOOD);
        assert!(r.ok, "{:?}", r.errors);
        assert_eq!(messages(&r.errors), Vec::<String>::new());
        assert_eq!(messages(&r.warnings), Vec::<String>::new());
        assert_eq!(
            r.summary,
            "Exports mount · uses 2 tables, 4 fields · imports react-dom/client"
        );
    }

    #[test]
    fn parse_errors_have_a_position() {
        let r = run("const a = 1;\nexport default function mount( {\n");
        assert!(!r.ok);
        assert!(!r.errors.is_empty());
        assert!(r.errors[0].line >= 2, "{:?}", r.errors);
        assert!(!r.errors[0].message.is_empty());
    }

    #[test]
    fn the_default_export_must_be_a_function() {
        assert_eq!(
            messages(&run("const x = 1;\n").errors),
            ["1:1 Export a default function: export default function mount(root, tabula)"]
        );
        assert_eq!(
            messages(&run("export default 42;\n").errors),
            ["1:1 The default export must be a function that takes (root, tabula)"]
        );
        for ok in [
            "export default (root, tabula) => {};",
            "const mount = async (root, tabula) => {};\nexport default mount;",
            "function mount(root, tabula) {}\nexport { mount as default };",
            "export default async function (root, tabula) {}",
        ] {
            assert!(run(ok).ok, "{ok}: {:?}", run(ok).errors);
        }
    }

    #[test]
    fn only_react_and_the_editor_may_be_imported() {
        let r = run(
            "import _ from 'lodash';\nexport * from 'x';\nexport default function m() { import('y'); }\n",
        );
        assert_eq!(
            messages(&r.errors),
            [
                "1:1 Apps can only import React, the tiptap editor and @tabula/ui, not 'lodash'",
                "2:1 Apps can only import React, the tiptap editor and @tabula/ui, not 'x'",
                "3:31 Apps can't load code with import()",
            ]
        );
    }

    #[test]
    fn the_editor_stack_may_be_imported() {
        let src = "import { Markdown } from '@tiptap/markdown';\nimport StarterKit from '@tiptap/starter-kit';\nimport { TaskList } from '@tiptap/extension-list';\nimport { useEditor } from '@tiptap/react';\nimport { Extension } from '@tiptap/core';\nexport default function mount() {}\n";
        let report = check(src, Lang::Tsx, &Access::new(), &BTreeSet::new());
        assert!(report.ok, "{report:?}");
    }

    #[test]
    fn blocked_globals_are_errors_but_locals_are_fine() {
        let r = run(r#"export default function m() {
  fetch('/x');
  window.fetch('/y');
  navigator.sendBeacon('/z');
  eval('1'); new Function('2'); require('fs');
  const ws: WebSocket | null = null;
  const local = (fetch: (u: string) => void) => fetch('/ok');
}
"#);
        assert_eq!(
            messages(&r.errors),
            [
                "2:3 fetch doesn't work in apps: they have no network. Use the tabula SDK",
                "3:3 fetch doesn't work in apps: they have no network. Use the tabula SDK",
                "4:3 sendBeacon doesn't work in apps: they have no network. Use the tabula SDK",
                "5:3 eval doesn't work in apps",
                "5:18 Function doesn't work in apps",
                "5:33 require doesn't work in apps. Import from react or react-dom/client",
            ]
        );
    }

    #[test]
    fn ids_outside_the_grants_are_errors() {
        let r = run(r#"export default function m(root, tabula) {
  tabula.table('tbl_Other1');
  const r = { fld_Nope01: 1 };
  r.fields.fld_Nope02;
  root.innerHTML = `<b>${'fld_Amt001'}</b> fld_Nope03`;
}
"#);
        assert_eq!(
            messages(&r.errors),
            [
                "2:17 tbl_Other1 isn't one of the tables this app can use",
                "3:15 fld_Nope01 isn't one of the fields this app can use",
                "4:12 fld_Nope02 isn't one of the fields this app can use",
                "5:44 fld_Nope03 isn't one of the fields this app can use",
            ]
        );
    }

    #[test]
    fn longer_or_shorter_lookalikes_are_not_ids() {
        let r = run("export default function m() { 'fld_abc'; 'fld_abcdefg'; 'xfld_abcdef'; }");
        assert!(r.ok, "{:?}", r.errors);
    }

    #[test]
    fn native_controls_and_fixed_colors_warn_once_each() {
        let r = check(
            r#"export default function m(root) {
  const a = <select><option>x</option></select>;
  const b = <input type="date" />;
  const c = <select />;
  root.innerHTML = '<input type="datetime-local">';
  const d = <div style={{ color: '#e5e5e5' }}>Order #123</div>;
  const e = `.x { border: 1px solid #ddd; }`;
  const f = <input type="text" />;
}
"#,
            Lang::Tsx,
            &Access::new(),
            &BTreeSet::new(),
        );
        assert!(r.ok, "{:?}", r.errors);
        assert_eq!(
            messages(&r.warnings),
            [
                "2:13 Use Select from @tabula/ui instead of <select>, so the dropdown looks like Tablue's",
                "3:13 Use DateInput from @tabula/ui instead of <input type=\"date\">, so the calendar looks like Tablue's",
                "6:35 Use var(--tb-*) colors instead of fixed ones, so the app works in light and dark",
            ]
        );
    }

    #[test]
    fn browser_dialogs_warn_but_imported_confirm_does_not() {
        let warned = |src: &str| {
            !check(src, Lang::Tsx, &Access::new(), &BTreeSet::new())
                .warnings
                .is_empty()
        };
        assert!(warned(
            "export default function m() { if (confirm('x')) {} }"
        ));
        assert!(warned("export default function m() { window.alert('x'); }"));
        assert!(warned(
            "export default function m() { return <form onSubmit={() => {}} />; }"
        ));
        assert!(!warned(
            "import { confirm } from '@tabula/ui';\nexport default async function m() { await confirm({ title: 'x' }); }"
        ));
    }

    #[test]
    fn hex_colors_are_found_only_where_css_would_use_them() {
        for yes in [
            "#fff",
            "#E5E5E5AA",
            "color: #333",
            "a { border: 1px solid #ddd; }",
            "background:#123456",
        ] {
            assert!(hex_color(yes).is_some(), "{yes}");
        }
        for no in [
            "Order #123",
            "#",
            "#12",
            "#abcde",
            "Note: see #123",
            "#fff1x",
            "url(#abc-def)",
        ] {
            assert!(hex_color(no).is_none(), "{no}");
        }
    }

    #[test]
    fn warnings_cover_writes_to_read_only_tables_navigation_and_unused_grants() {
        let r = run(r#"export default function m(root, tabula) {
  const clients = tabula.table('tbl_Cli001');
  clients.update('rec_1', { fld_CName1: 'x' });
  tabula.table('tbl_Cli001').remove('rec_2');
  location.href = 'https://example.com';
  window.open('https://example.com');
}
"#);
        assert!(r.ok, "{:?}", r.errors);
        assert_eq!(
            messages(&r.warnings),
            [
                "3:3 tbl_Cli001 access is read only, so update will fail",
                "4:3 tbl_Cli001 access is read only, so remove will fail",
                "5:3 Apps can't leave their page; this navigation will be stopped",
                "6:3 Apps can't open windows; open a link with tabula.openUrl",
                "1:1 tbl_Inv001 is granted but never used. Consider removing its access",
            ]
        );
    }

    #[test]
    fn unused_fields_get_a_warning_except_implicit_ones() {
        let r = run(
            "export default function m(t) { t.table('tbl_Inv001'); t.table('tbl_Cli001'); 'fld_Stat01'; }",
        );
        assert_eq!(
            messages(&r.warnings),
            ["1:1 fld_Amt001 is granted but never used. Consider removing its access"]
        );
    }

    #[test]
    fn reading_tabula_tables_silences_unused_grants() {
        let r = run("export default function m(root, tabula) { tabula.tables[0]; }");
        assert!(r.ok, "{:?}", r.errors);
        assert_eq!(messages(&r.warnings), Vec::<String>::new());
    }

    #[test]
    fn plain_js_and_ts_parse_too() {
        let js = "export default function mount(root) { root.textContent = 'hi'; }";
        assert!(check(js, Lang::Js, &Access::new(), &BTreeSet::new()).ok);
        let ts =
            "export default function mount(root: HTMLElement): void { root.textContent = 'hi'; }";
        assert!(check(ts, Lang::Ts, &Access::new(), &BTreeSet::new()).ok);
    }

    #[test]
    fn the_habits_template_checks_clean() {
        let source = include_str!("../../../../templates/habits.tsx");
        let report = check(source, Lang::Tsx, &Access::new(), &BTreeSet::new());
        assert!(report.ok, "{:#?}", report.errors);
        assert!(
            report.warnings.is_empty(),
            "{:#?}",
            messages(&report.warnings)
        );
    }

    #[test]
    fn the_notes_template_checks_clean() {
        let source = include_str!("../../../../templates/notes.tsx");
        let report = check(source, Lang::Tsx, &Access::new(), &BTreeSet::new());
        assert!(report.ok, "{:#?}", report.errors);
        assert!(
            report.warnings.is_empty(),
            "{:#?}",
            messages(&report.warnings)
        );
    }

    #[test]
    fn the_tasks_template_checks_clean() {
        let source = include_str!("../../../../templates/todo.tsx");
        let report = check(source, Lang::Tsx, &Access::new(), &BTreeSet::new());
        assert!(report.ok, "{:#?}", report.errors);
        assert!(
            report.warnings.is_empty(),
            "{:#?}",
            messages(&report.warnings)
        );
    }

    #[test]
    fn type_only_imports_and_types_are_ignored() {
        let src = "import type { X } from 'anything';\nimport { type Y } from 'other';\ntype Z = 'fld_Zzzzz9';\nexport default function m(r: X, y: Y) {}\n";
        let r = run(src);
        assert!(r.ok, "{:?}", r.errors);
    }
}
