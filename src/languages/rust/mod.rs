mod checks;
mod extract;
mod unused;

use tree_sitter::{Language, Node};

use crate::index::IndexSink;

use super::{Analyzer, BindingSite, ImportBinding, SyntaxKinds};

/// Rust language analyzer: exposes the external `Analyzer` contract and syntax taxonomy.
pub struct Rust;

pub static RUST: Rust = Rust;

const RUST_SYNTAX: SyntaxKinds = SyntaxKinds {
    functions: &["function_item", "closure_expression"],
    statements: &[
        "expression_statement",
        "let_declaration",
        "if_expression",
        "for_expression",
        "while_expression",
        "match_expression",
    ],
    branches: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "match_arm",
    ],
    nesting: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "match_expression",
    ],
    exits: &[
        "return_expression",
        "break_expression",
        "continue_expression",
    ],
    blocks: &["block"],
    loops: &["for_expression"],
    logical_operators: &[],
    logical_operator_tokens: &["&&", "||"],
};

impl Analyzer for Rust {
    fn grammar(&self) -> Language {
        tree_sitter_rust::LANGUAGE.into()
    }

    fn syntax(&self) -> &'static SyntaxKinds {
        &RUST_SYNTAX
    }

    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        extract::extract_ast(root, sink);
    }

    fn has_boolean_return(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        checks::has_boolean_return(node, bytes)
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        checks::is_binding_identifier(node, parent)
    }

    fn is_self_param(&self, param: Node<'_>, _bytes: &[u8]) -> bool {
        param.kind() == "self_parameter"
    }

    fn is_debug_print(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        checks::is_debug_print(node, bytes)
    }

    fn is_cli_stdio_print(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        checks::is_cli_stdio_print(node, bytes)
    }

    fn is_suppressed_attr(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        checks::is_suppressed_attr(node, bytes)
    }

    fn is_swallowed_error(&self, node: Node<'_>, bytes: &[u8]) -> Option<&'static str> {
        checks::is_swallowed_error(node, bytes)
    }

    fn check_safety(&self, node: Node<'_>, bytes: &[u8]) -> Option<(&'static str, &'static str)> {
        checks::check_safety(node, bytes)
    }

    fn is_statement_exit_if(&self, node: Node<'_>) -> bool {
        checks::is_statement_exit_if(node)
    }

    fn is_test_module(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        checks::is_test_module(node, bytes)
    }

    fn is_hoisted_decl(&self, node: Node<'_>) -> bool {
        unused::is_hoisted_decl(node)
    }

    fn is_non_value_ref(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        unused::is_non_value_ref(node, parent)
    }

    fn has_format_string_refs(&self) -> bool {
        true
    }

    fn decl_value_field(&self, kind: &str) -> Option<&'static str> {
        (kind == "let_declaration").then_some("value")
    }

    fn collect_decl_bindings(&self, node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused::collect_decl_bindings(node, bytes)
    }

    fn collect_param_bindings(&self, fn_node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused::collect_fn_param_bindings(fn_node, bytes)
    }

    fn collect_import_bindings(&self, root: Node<'_>, bytes: &[u8]) -> Vec<ImportBinding> {
        unused::collect_import_bindings(root, bytes)
    }

    fn collect_private_functions(&self, root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused::collect_private_functions(root, bytes)
    }
}
