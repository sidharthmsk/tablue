//! Turns an app's source into what the frame runs (apps spec §4): types
//! stripped, JSX through `react/jsx-runtime`, ES2022, and an inline source
//! map so errors point at the source's lines.

use std::path::Path;

use oxc::{
    allocator::Allocator,
    codegen::{Codegen, CodegenOptions},
    parser::Parser,
    semantic::SemanticBuilder,
    transformer::{JsxRuntime, TransformOptions, Transformer},
};

use super::{Lang, check::source_type};

pub fn compile(source: &str, lang: Lang) -> Result<String, String> {
    let file = match lang {
        Lang::Ts => "app.ts",
        Lang::Tsx => "app.tsx",
        Lang::Js => "app.js",
    };
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type(lang)).parse();
    if let Some(d) = parsed.diagnostics.first() {
        return Err(d.message.to_string());
    }
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new()
        .with_excess_capacity(2.0)
        .build(&program)
        .semantic
        .into_scoping();
    let mut options = TransformOptions::from_target("es2022").map_err(|e| e.to_string())?;
    options.jsx.runtime = JsxRuntime::Automatic;
    let transformed = Transformer::new(&allocator, Path::new(file), &options)
        .build_with_scoping(scoping, &mut program);
    if transformed.diagnostics.has_errors() {
        let message = transformed
            .diagnostics
            .iter()
            .map(ToString::to_string)
            .next()
            .unwrap_or_default();
        return Err(message);
    }
    let out = Codegen::new()
        .with_options(CodegenOptions {
            source_map_path: Some(file.into()),
            ..CodegenOptions::default()
        })
        .build(&program);
    let map = out.map.map(|m| m.to_data_url()).unwrap_or_default();
    Ok(format!(
        "{}\n//# sourceMappingURL={map}\n",
        out.code.trim_end()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_types_and_compiles_jsx_with_the_automatic_runtime() {
        let src = "import { createRoot } from 'react-dom/client';\ntype P = { n: number };\nfunction App({ n }: P) { return <b className=\"x\">{n}</b>; }\nexport default function mount(root: HTMLElement) { createRoot(root).render(<App n={1} />); }\n";
        let js = compile(src, Lang::Tsx).unwrap();
        assert!(js.contains("from \"react/jsx-runtime\""), "{js}");
        assert!(js.contains("from \"react-dom/client\""), "{js}");
        assert!(!js.contains(": P"), "{js}");
        assert!(!js.contains("type P"), "{js}");
        assert!(js.contains("export default function mount(root)"), "{js}");
        assert!(
            js.trim_end()
                .lines()
                .last()
                .unwrap()
                .starts_with("//# sourceMappingURL=data:application/json;"),
            "{js}"
        );
    }

    #[test]
    fn plain_js_passes_through() {
        let js = compile(
            "export default function m(root) { root.textContent = `hi`; }",
            Lang::Js,
        )
        .unwrap();
        assert!(js.contains("root.textContent = `hi`"), "{js}");
    }

    #[test]
    fn modern_syntax_is_kept() {
        let js = compile(
            "export default async function m(r) { const x = r?.a ?? 1; await x; }",
            Lang::Ts,
        )
        .unwrap();
        assert!(js.contains("r?.a ?? 1"), "{js}");
    }
}
