mod symbol_extract;
mod syntax_checks;
mod unused_bindings;

use tree_sitter::{Language, Node};

use crate::discover::file_index::IndexSink;

use super::{Analyzer, BindingSite, ImportBinding, SyntaxKinds};

/// Supported ECMAScript/TypeScript dialects handled by `ScriptAnalyzer`.
#[derive(Clone, Copy)]
pub enum ScriptDialect {
    TypeScript,
    Tsx,
    JavaScript,
}

/// TypeScript / TSX / JavaScript analyzer exposing the `Analyzer` interface and syntax taxonomy.
pub struct ScriptAnalyzer {
    pub dialect: ScriptDialect,
}

pub static TYPESCRIPT: ScriptAnalyzer = ScriptAnalyzer {
    dialect: ScriptDialect::TypeScript,
};
pub static TSX: ScriptAnalyzer = ScriptAnalyzer {
    dialect: ScriptDialect::Tsx,
};
pub static JAVASCRIPT: ScriptAnalyzer = ScriptAnalyzer {
    dialect: ScriptDialect::JavaScript,
};

const SCRIPT_SYNTAX: SyntaxKinds = SyntaxKinds {
    functions: &[
        "function_declaration",
        "generator_function_declaration",
        "function_expression",
        "arrow_function",
        "method_definition",
    ],
    statements: &[
        "expression_statement",
        "lexical_declaration",
        "variable_declaration",
        "return_statement",
        "throw_statement",
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "switch_statement",
        "try_statement",
    ],
    branches: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "switch_case",
        "catch_clause",
        "ternary_expression",
    ],
    nesting: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "switch_statement",
        "try_statement",
    ],
    exits: &[
        "return_statement",
        "throw_statement",
        "break_statement",
        "continue_statement",
    ],
    blocks: &["statement_block"],
    loops: &["for_statement", "for_in_statement"],
    logical_operators: &[],
    logical_operator_tokens: &["&&", "||", "??"],
};

impl Analyzer for ScriptAnalyzer {
    fn grammar(&self) -> Language {
        match self.dialect {
            ScriptDialect::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            ScriptDialect::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            ScriptDialect::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        }
    }

    fn syntax(&self) -> &'static SyntaxKinds {
        &SCRIPT_SYNTAX
    }

    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        symbol_extract::extract_ast(root, sink);
    }

    fn resolve_function_name<'a>(&self, node: Node<'a>) -> Option<Node<'a>> {
        syntax_checks::resolve_function_name(node)
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_binding_identifier(node, parent)
    }

    fn is_debug_print(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        syntax_checks::is_debug_print(node, bytes)
    }

    fn check_swallowed_error(&self, node: Node<'_>, bytes: &[u8]) -> Option<&'static str> {
        syntax_checks::check_swallowed_error(node, bytes)
    }

    fn is_statement_exit_if(&self, node: Node<'_>) -> bool {
        node.kind() == "if_statement"
    }

    fn is_hoisted_decl(&self, node: Node<'_>) -> bool {
        node.kind() == "function_declaration"
    }

    fn is_non_value_ref(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        unused_bindings::is_non_value_ref(node, parent)
    }

    fn is_scope_boundary(&self, kind: &str) -> bool {
        self.syntax().is_block(kind)
            || self.syntax().is_function(kind)
            || matches!(kind, "for_statement" | "for_in_statement")
    }

    fn allows_forward_captures(&self) -> bool {
        true
    }

    fn is_function_scoped_decl(&self, node: Node<'_>) -> bool {
        node.kind() == "variable_declarator"
            && node
                .parent()
                .is_some_and(|parent| parent.kind() == "variable_declaration")
    }

    fn decl_value_field(&self, kind: &str) -> Option<&'static str> {
        (kind == "variable_declarator").then_some("value")
    }

    fn collect_decl_bindings(&self, node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_decl_bindings(node, bytes)
    }

    fn collect_param_bindings(&self, fn_node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_param_bindings(fn_node, bytes)
    }

    fn collect_import_bindings(&self, root: Node<'_>, bytes: &[u8]) -> Vec<ImportBinding> {
        unused_bindings::collect_import_bindings(root, bytes)
    }

    fn collect_private_functions(&self, root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_private_functions(root, bytes)
    }
}
