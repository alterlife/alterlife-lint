mod symbol_extract;
mod syntax_checks;
mod unused_bindings;

use tree_sitter::{Language, Node};

use crate::discover::file_index::IndexSink;

use super::{Analyzer, BindingSite, ImportBinding, SyntaxKinds};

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
    exits: &[
        "return_statement",
        "raise_statement",
        "break_statement",
        "continue_statement",
    ],
    blocks: &["block"],
    loops: &["for_statement"],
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

    fn is_self_param(&self, param: Node<'_>, bytes: &[u8]) -> bool {
        syntax_checks::is_self_param(param, bytes)
    }

    fn is_cli_stdio_print(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        syntax_checks::is_cli_stdio_print(node, bytes)
    }

    fn check_swallowed_error(&self, node: Node<'_>, bytes: &[u8]) -> Option<&'static str> {
        syntax_checks::check_swallowed_error(node, bytes)
    }

    fn is_statement_exit_if(&self, node: Node<'_>) -> bool {
        node.kind() == "if_statement"
    }

    fn is_line_comment(&self, trimmed: &str) -> bool {
        trimmed.starts_with('#') || trimmed.starts_with("//")
    }

    fn is_non_value_ref(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        unused_bindings::is_non_value_ref(node, parent)
    }

    fn is_scope_boundary(&self, kind: &str) -> bool {
        matches!(kind, "function_definition" | "lambda")
    }

    fn allows_same_scope_shadowing(&self) -> bool {
        false
    }

    fn allows_forward_captures(&self) -> bool {
        true
    }

    fn decl_value_field(&self, kind: &str) -> Option<&'static str> {
        (kind == "assignment").then_some("right")
    }

    fn collect_decl_bindings(&self, node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_decl_bindings(node, bytes)
    }

    fn collect_param_bindings(&self, fn_node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_param_bindings(fn_node, bytes)
    }

    fn collect_excluded_local_names(&self, fn_node: Node<'_>, bytes: &[u8]) -> Vec<String> {
        unused_bindings::collect_excluded_names(fn_node, bytes)
    }

    fn collect_import_bindings(&self, root: Node<'_>, bytes: &[u8]) -> Vec<ImportBinding> {
        unused_bindings::collect_import_bindings(root, bytes)
    }

    fn collect_private_functions(&self, root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_private_functions(root, bytes)
    }

    fn allowed_test_identifiers(&self) -> &'static [&'static str] {
        &["tmp_path"]
    }
}
