use std::collections::HashSet;

use tree_sitter::Node;

use crate::lint::ref_scan::visit_ref_idents;
use crate::lint::{AstContext, LintSession, SourcePos};

/// Checks a standalone source file for unused file-private functions.
pub fn check_unused_private_fns(
    root: Node<'_>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    if ast_ctx.in_tests {
        return;
    }
    let priv_fns = ast_ctx
        .analyzer
        .collect_private_functions(root, ast_ctx.bytes);
    if priv_fns.is_empty() {
        return;
    }
    let mut references = HashSet::new();
    collect_value_refs(root, ast_ctx, &mut references);
    for fn_site in &priv_fns {
        if !references.contains(&fn_site.name) {
            session.emit(
                SourcePos {
                    line: fn_site.line + ast_ctx.line_offset,
                    column: fn_site.column,
                },
                "hygiene/unused-private-fn",
                format!("Private function '{}' is never referenced", fn_site.name),
            );
        }
    }
}

fn collect_value_refs(node: Node<'_>, ast_ctx: &AstContext<'_>, references: &mut HashSet<String>) {
    visit_ref_idents(node, ast_ctx, |name| {
        references.insert(name.to_string());
    });
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_value_refs(child, ast_ctx, references);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::LintConfig;
    use crate::parsers::ecmascript::TYPESCRIPT;
    use crate::parsers::python::PYTHON;
    use crate::parsers::rust::RUST;
    use crate::parsers::{parse_source, Analyzer};

    use super::*;

    fn collect_unused_private_fn_messages(
        analyzer: &'static dyn Analyzer,
        path: &str,
        source: &str,
    ) -> Vec<String> {
        let tree = parse_source(analyzer, source).unwrap();
        let config = LintConfig::default();
        let resolved = config.resolve_for_path(Path::new(path), "");
        let mut session = LintSession::with_resolved(&config, Path::new(path), &resolved);
        let ast_ctx = AstContext {
            analyzer,
            bytes: source.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        check_unused_private_fns(tree.root_node(), &ast_ctx, &mut session);
        session
            .diagnostics
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect()
    }

    #[test]
    fn flags_unreferenced_private_functions_across_ts_py_and_rust() {
        let ts_messages = collect_unused_private_fn_messages(
            &TYPESCRIPT,
            "app.ts",
            "function staleFn() {}\nexport function runFlow() { return 1; }\n",
        );
        assert_eq!(ts_messages.len(), 1);
        assert!(ts_messages[0].contains("staleFn"));

        let py_messages = collect_unused_private_fn_messages(
            &PYTHON,
            "app.py",
            "def _dead_helper():\n    return 1\ndef run():\n    return 2\n",
        );
        assert_eq!(py_messages.len(), 1);
        assert!(py_messages[0].contains("_dead_helper"));

        let rs_messages = collect_unused_private_fn_messages(
            &RUST,
            "lib.rs",
            "fn helper_called_in_test() -> i32 { 1 }\n#[cfg(test)]\nmod suite { #[test] fn runs() { assert_eq!(super::helper_called_in_test(), 1); } }\n",
        );
        assert!(rs_messages.is_empty(), "{rs_messages:?}");
    }
}
