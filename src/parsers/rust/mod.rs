mod symbol_extract;
mod syntax_checks;
mod unused_bindings;

use tree_sitter::{Language, Node};

use super::symbol_sink::IndexSink;

use super::{BindingSite, LintLanguage, SymbolExtractor, SyntaxGrammar, SyntaxKinds};

/// Rust language parser implementing grammar, extraction, and lint-query traits.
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
    blocks: &["block"],
    logical_operators: &[],
    logical_operator_tokens: &["&&", "||"],
};

impl SyntaxGrammar for Rust {
    fn grammar(&self) -> Language {
        tree_sitter_rust::LANGUAGE.into()
    }
}

impl SymbolExtractor for Rust {
    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        symbol_extract::extract_ast(root, sink);
    }
}

impl LintLanguage for Rust {
    fn syntax(&self) -> &'static SyntaxKinds {
        &RUST_SYNTAX
    }

    fn has_boolean_return(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        syntax_checks::has_boolean_return(node, bytes)
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_binding_identifier(node, parent)
    }

    fn is_local_var_binding(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_local_var_binding(node, parent)
    }

    fn loop_header_field(&self, loop_kind: &str) -> Option<&'static str> {
        (loop_kind == "for_expression").then_some("pattern")
    }

    fn is_self_param(&self, param: Node<'_>, _bytes: &[u8]) -> bool {
        param.kind() == "self_parameter"
    }

    fn is_suppressed_attr(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        syntax_checks::is_suppressed_attr(node, bytes)
    }

    fn is_test_module(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        syntax_checks::is_test_module(node, bytes)
    }

    fn is_non_value_ref(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        unused_bindings::is_non_value_ref(node, parent)
    }

    fn has_format_string_refs(&self) -> bool {
        true
    }

    fn collect_private_functions(&self, root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_private_functions(root, bytes)
    }
}
