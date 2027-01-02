mod symbol_extract;
mod syntax_checks;
mod unused_bindings;

use tree_sitter::{Language, Node};

use super::symbol_sink::IndexSink;

use super::{BindingSite, LintLanguage, SymbolExtractor, SyntaxGrammar, SyntaxKinds};

/// Python language parser implementing grammar, extraction, and lint-query traits.
pub struct Python;

pub static PYTHON: Python = Python;

const PYTHON_SYNTAX: SyntaxKinds = SyntaxKinds {
    functions: &["function_definition", "lambda"],
    statements: &[
        "expression_statement",
        "return_statement",
        "raise_statement",
        "if_statement",
        "for_statement",
        "while_statement",
        "try_statement",
    ],
    branches: &[
        "if_statement",
        "elif_clause",
        "for_statement",
        "while_statement",
        "except_clause",
        "conditional_expression",
    ],
    nesting: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "try_statement",
    ],
    blocks: &["block"],
    logical_operators: &["boolean_operator"],
    logical_operator_tokens: &[],
};

impl SyntaxGrammar for Python {
    fn grammar(&self) -> Language {
        tree_sitter_python::LANGUAGE.into()
    }
}

impl SymbolExtractor for Python {
    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        symbol_extract::extract_ast(root, sink);
    }
}

impl LintLanguage for Python {
    fn syntax(&self) -> &'static SyntaxKinds {
        &PYTHON_SYNTAX
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_binding_identifier(node, parent)
    }

    fn is_local_var_binding(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_local_var_binding(node, parent)
    }

    fn loop_header_field(&self, loop_kind: &str) -> Option<&'static str> {
        (loop_kind == "for_statement").then_some("left")
    }

    fn is_self_param(&self, param: Node<'_>, bytes: &[u8]) -> bool {
        syntax_checks::is_self_param(param, bytes)
    }

    fn is_line_comment(&self, trimmed: &str) -> bool {
        trimmed.starts_with('#') || trimmed.starts_with("//")
    }

    fn is_non_value_ref(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        unused_bindings::is_non_value_ref(node, parent)
    }

    fn collect_private_functions(&self, root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_private_functions(root, bytes)
    }

    fn allowed_test_identifiers(&self) -> &'static [&'static str] {
        &["tmp_path"]
    }
}
