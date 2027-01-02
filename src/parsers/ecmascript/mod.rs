mod symbol_extract;
mod syntax_checks;
mod unused_bindings;

use tree_sitter::{Language, Node};

use super::symbol_sink::IndexSink;

use super::{BindingSite, LintLanguage, SymbolExtractor, SyntaxGrammar, SyntaxKinds};

/// Supported ECMAScript/TypeScript dialects handled by `ScriptAnalyzer`.
#[derive(Clone, Copy)]
pub enum ScriptDialect {
    TypeScript,
    Tsx,
    JavaScript,
}

/// TypeScript / TSX / JavaScript parser implementing grammar, extraction, and lint-query traits.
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
    blocks: &["statement_block"],
    logical_operators: &[],
    logical_operator_tokens: &["&&", "||", "??"],
};

impl SyntaxGrammar for ScriptAnalyzer {
    fn grammar(&self) -> Language {
        match self.dialect {
            ScriptDialect::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            ScriptDialect::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            ScriptDialect::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        }
    }
}

impl SymbolExtractor for ScriptAnalyzer {
    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        symbol_extract::extract_ast(root, sink);
    }
}

impl LintLanguage for ScriptAnalyzer {
    fn syntax(&self) -> &'static SyntaxKinds {
        &SCRIPT_SYNTAX
    }

    fn resolve_function_name<'a>(&self, node: Node<'a>) -> Option<Node<'a>> {
        syntax_checks::resolve_function_name(node)
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_binding_identifier(node, parent)
    }

    fn is_local_var_binding(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        syntax_checks::is_local_var_binding(node, parent)
    }

    fn loop_header_field(&self, loop_kind: &str) -> Option<&'static str> {
        match loop_kind {
            "for_statement" => Some("initializer"),
            "for_in_statement" => Some("left"),
            _ => None,
        }
    }

    fn is_non_value_ref(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        unused_bindings::is_non_value_ref(node, parent)
    }

    fn collect_private_functions(&self, root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
        unused_bindings::collect_private_functions(root, bytes)
    }
}
