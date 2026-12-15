//! The page an app runs in (apps spec §3): a sandboxed document with a strict
//! CSP, an import map for React, the tiptap editor and `@tabula/ui`, and the app's compiled
//! module inline.

use oxc::{
    allocator::Allocator,
    ast::ast::*,
    parser::Parser,
    span::{GetSpan, SourceType},
};

/// The themes the workspace has; the frame's `data-theme` is one of these.
pub const THEMES: [&str; 4] = ["light", "white", "dark", "black"];

/// What an app imports the runtime as. The upload check refuses it in app
/// source, so only the line [`entry`] appends can use it.
const RUNTIME: &str = "@tabula/runtime";

/// The local name given to an anonymous default export.
const BINDING: &str = "__tabula_default";

/// Rewrites a compiled module so its default export is handed to the
/// runtime's `start`. An inline module's exports can't be imported, so the
/// page can't load it any other way. Only the `export default` line changes
/// and the call goes after the code, so the source map stays right.
pub fn entry(js: &str) -> String {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, js, SourceType::mjs()).parse();
    let mut prefix: Option<(u32, u32, &str)> = None;
    let mut binding: Option<String> = None;
    for s in &parsed.program.body {
        match s {
            Statement::ExportDefaultDeclaration(d) => {
                let (start, name) = match &d.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                        (f.span.start, f.id.as_ref().map(|i| i.name.to_string()))
                    }
                    ExportDefaultDeclarationKind::ClassDeclaration(c) => {
                        (c.span.start, c.id.as_ref().map(|i| i.name.to_string()))
                    }
                    other => (other.span().start, None),
                };
                let replacement = if name.is_some() {
                    ""
                } else {
                    "const __tabula_default = "
                };
                prefix = Some((d.span.start, start, replacement));
                binding = Some(name.unwrap_or_else(|| BINDING.to_owned()));
            }
            Statement::ExportNamedDeclaration(d) => {
                for sp in &d.specifiers {
                    if sp.exported.name() == "default" {
                        binding = Some(sp.local.name().to_string());
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = match prefix {
        Some((from, to, with)) => {
            format!("{}{with}{}", &js[..from as usize], &js[to as usize..])
        }
        None => js.to_owned(),
    };
    let call = format!(
        "import {{ start as __tabula_start }} from \"{RUNTIME}\";\n__tabula_start({});\n",
        binding.as_deref().unwrap_or("undefined")
    );
    match out.rfind("\n//# sourceMappingURL=") {
        Some(at) => out.insert_str(at + 1, &call),
        None => {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&call);
        }
    }
    out
}

/// The frame's Content-Security-Policy. `origin` is the workspace's own
/// origin: the frame's is opaque, so `'self'` would match nothing.
pub fn csp(origin: &str, nonce: &str) -> String {
    let rt = format!("{origin}/app-runtime/");
    format!(
        "sandbox allow-scripts; default-src 'none'; script-src 'nonce-{nonce}' {rt}; \
         style-src {rt} 'unsafe-inline'; font-src {rt}; img-src data: blob:; connect-src 'none'; \
         form-action 'none'; base-uri 'none'; frame-ancestors 'self'"
    )
}

/// The frame document. `runtime(file)` is the URL of a file in `/app-runtime/`.
pub fn page(theme: &str, nonce: &str, runtime: &dyn Fn(&str) -> String, js: &str) -> String {
    let theme = if THEMES.contains(&theme) {
        theme
    } else {
        "light"
    };
    let scheme = if matches!(theme, "dark" | "black") {
        "dark"
    } else {
        "light"
    };
    let imports = serde_json::json!({
        "imports": {
            "react": runtime("react.js"),
            "react/jsx-runtime": runtime("jsx-runtime.js"),
            "react-dom": runtime("react-dom.js"),
            "react-dom/client": runtime("react-dom-client.js"),
            "@tiptap/core": runtime("tiptap-core.js"),
            "@tiptap/react": runtime("tiptap-react.js"),
            "@tiptap/starter-kit": runtime("tiptap-starter-kit.js"),
            "@tiptap/extension-list": runtime("tiptap-extension-list.js"),
            "@tiptap/markdown": runtime("tiptap-markdown.js"),
            "@tabula/ui": runtime("ui.js"),
            RUNTIME: runtime("runtime.js"),
        }
    });
    // Inside a script element only `</script` (any case) ends it early.
    let module = entry(js)
        .replace("</script", "<\\/script")
        .replace("</SCRIPT", "<\\/SCRIPT");
    let head = format!(
        "<!doctype html>\n<html lang=\"en\" data-theme=\"{theme}\" style=\"color-scheme: {scheme}\">\n<head>\n\
         <meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <link rel=\"stylesheet\" href=\"{css}\">\n\
         <script type=\"importmap\" nonce=\"{nonce}\">{imports}</script>\n\
         </head>\n<body>\n<div id=\"root\"></div>\n",
        css = runtime("tabula.css"),
    );
    // Browsers number an inline script's error lines from the top of the page;
    // `data-line` lets the runtime turn them into the module's own lines.
    let line = head.matches('\n').count() + 2;
    format!(
        "{head}<script type=\"module\" nonce=\"{nonce}\" data-line=\"{line}\">\n{module}</script>\n</body>\n</html>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "//# sourceMappingURL=data:application/json;base64,e30=\n";

    fn with_map(code: &str) -> String {
        format!("{code}\n{MAP}")
    }

    #[test]
    fn a_named_function_keeps_its_name() {
        let out = entry(&with_map(
            "import { x } from 'react';\nexport default function mount(root) { x(root); }",
        ));
        assert!(
            out.contains("\nfunction mount(root) { x(root); }\n"),
            "{out}"
        );
        assert!(
            out.ends_with(&format!("__tabula_start(mount);\n{MAP}")),
            "{out}"
        );
        assert!(out.contains("import { start as __tabula_start } from \"@tabula/runtime\";"));
    }

    #[test]
    fn an_anonymous_function_is_bound() {
        let out = entry(&with_map("export default function (root) {}"));
        assert!(
            out.starts_with("const __tabula_default = function (root) {}"),
            "{out}"
        );
        assert!(out.contains("__tabula_start(__tabula_default);"));
    }

    #[test]
    fn an_arrow_is_bound() {
        let out = entry("export default (root) => { root.textContent = 'hi'; };\n");
        assert!(
            out.starts_with("const __tabula_default = (root) => {"),
            "{out}"
        );
        assert!(
            out.ends_with("__tabula_start(__tabula_default);\n"),
            "{out}"
        );
    }

    #[test]
    fn a_named_class_keeps_its_name() {
        let out = entry("export default class App {}\n");
        assert!(out.starts_with("class App {}"), "{out}");
        assert!(out.contains("__tabula_start(App);"));
    }

    #[test]
    fn an_export_specifier_names_the_binding() {
        let out = entry("function m(root) {}\nexport { m as default };\n");
        assert!(out.contains("export { m as default };"), "{out}");
        assert!(out.contains("__tabula_start(m);"));
    }

    #[test]
    fn no_default_export_starts_nothing() {
        let out = entry("export const x = 1;\n");
        assert!(out.contains("__tabula_start(undefined);"), "{out}");
    }

    #[test]
    fn the_page_escapes_script_ends_and_picks_the_color_scheme() {
        let url = |f: &str| format!("/app-runtime/{f}?v=1");
        let html = page(
            "black",
            "abc",
            &url,
            "export default function m(r) { r.innerHTML = '</script>'; }\n",
        );
        assert!(html.contains("data-theme=\"black\" style=\"color-scheme: dark\""));
        assert!(html.contains("<\\/script>"));
        assert_eq!(html.matches("</script>").count(), 2);
        for module in [
            "react",
            "react/jsx-runtime",
            "react-dom",
            "react-dom/client",
            "@tiptap/core",
            "@tiptap/react",
            "@tiptap/starter-kit",
            "@tiptap/extension-list",
            "@tiptap/markdown",
        ] {
            assert!(
                html.contains(&format!("\"{module}\":\"/app-runtime/")),
                "{module} is missing: {html}"
            );
        }
        assert!(
            html.contains("\"react\":\"/app-runtime/react.js?v=1\""),
            "{html}"
        );
        assert!(
            html.contains("\"@tiptap/markdown\":\"/app-runtime/tiptap-markdown.js?v=1\""),
            "{html}"
        );
        let html = page("pink", "abc", &url, "");
        assert!(html.contains("data-theme=\"light\" style=\"color-scheme: light\""));
    }
}
