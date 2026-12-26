mod symbol_extract;
mod syntax_checks;
mod unused_bindings;

use tree_sitter::{Language, Node};

use crate::discover::file_index::IndexSink;

use super::{Analyzer, BindingSite, SyntaxKinds};

/// Python language analyzer exposing the `Analyzer` interface and syntax taxonomy.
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

impl Analyzer for Python {
    fn grammar(&self) -> Language {
        tree_sitter_python::LANGUAGE.into()
    }

    fn syntax(&self) -> &'static SyntaxKinds {
        &PYTHON_SYNTAX
    }

    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        symbol_extract::extract_ast(root, sink);
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_binding_identifier(node, parent)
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
