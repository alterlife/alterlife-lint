pub mod ecmascript;
pub mod embedded_scripts;
pub mod python;
pub mod rust;

use std::path::Path;

use tree_sitter::{Language, Node, Parser, Tree};

use crate::discover::file_index::IndexSink;

/// Supported AST-analyzed source parsers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParserKind {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetyKind {
    Unsafe,
    Unwrap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafetyFinding {
    pub kind: SafetyKind,
    pub message: &'static str,
}

/// Extracted code unit with line offset relative to its host file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUnit {
    pub kind: ParserKind,
    pub code: String,
    pub line_offset: usize,
}

/// Declared identifier or file-private function checked for zero references in scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingSite {
    pub node_id: usize,
    pub name: String,
    pub line: usize,
    pub column: usize,
}

/// Imported symbol binding with its owning import statement ID excluded from usage scans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportBinding {
    pub import_node_id: usize,
    pub name: String,
    pub line: usize,
    pub column: usize,
}

pub fn make_binding_site(node: Node<'_>, bytes: &[u8]) -> Option<BindingSite> {
    let name = node.utf8_text(bytes).ok()?.to_string();
    Some(BindingSite {
        node_id: node.id(),
        name,
        line: node.start_position().row + 1,
        column: node.start_position().column + 1,
    })
}

pub fn is_comment_kind(kind: &str) -> bool {
    matches!(kind, "line_comment" | "block_comment" | "comment")
}

/// Declarative per-grammar AST node taxonomy consumed by complexity and hygiene passes.
pub struct SyntaxKinds {
    pub functions: &'static [&'static str],
    pub statements: &'static [&'static str],
    pub branches: &'static [&'static str],
    pub nesting: &'static [&'static str],
    pub exits: &'static [&'static str],
    pub blocks: &'static [&'static str],
    pub loops: &'static [&'static str],
    pub logical_operators: &'static [&'static str],
    pub logical_operator_tokens: &'static [&'static str],
}

impl SyntaxKinds {
    pub fn is_function(&self, kind: &str) -> bool {
        self.functions.contains(&kind)
    }

    pub fn is_statement(&self, kind: &str) -> bool {
        self.statements.contains(&kind)
    }

    pub fn is_branch(&self, kind: &str) -> bool {
        self.branches.contains(&kind)
    }

    pub fn is_nesting(&self, kind: &str) -> bool {
        self.nesting.contains(&kind)
    }

    pub fn is_exit(&self, kind: &str) -> bool {
        self.exits.contains(&kind)
    }

    pub fn is_block(&self, kind: &str) -> bool {
        self.blocks.contains(&kind)
    }

    pub fn is_loop(&self, kind: &str) -> bool {
        self.loops.contains(&kind)
    }
}

/// Per-language strategy encapsulating Tree-sitter grammar, indexing, and lint semantics.
pub trait Analyzer: Sync {
    fn grammar(&self) -> Language;
    fn syntax(&self) -> &'static SyntaxKinds;
    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>);
    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool;

    fn resolve_function_name<'a>(&self, node: Node<'a>) -> Option<Node<'a>> {
        node.child_by_field_name("name")
    }

    fn has_boolean_return(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        let Some(ret_node) = node.child_by_field_name("return_type") else {
            return false;
        };
        let Ok(text) = ret_node.utf8_text(bytes) else {
            return false;
        };
        let trimmed = text
            .trim()
            .trim_start_matches(':')
            .trim_start_matches("->")
            .trim();
        trimmed == "bool" || trimmed == "boolean"
    }

    fn is_self_param(&self, _param: Node<'_>, _bytes: &[u8]) -> bool {
        false
    }

    fn is_debug_print(&self, _node: Node<'_>, _bytes: &[u8]) -> bool {
        false
    }

    fn is_cli_stdio_print(&self, _node: Node<'_>, _bytes: &[u8]) -> bool {
        false
    }

    fn is_suppressed_attr(&self, _node: Node<'_>, _bytes: &[u8]) -> bool {
        false
    }

    fn check_swallowed_error(&self, _node: Node<'_>, _bytes: &[u8]) -> Option<&'static str> {
        None
    }

    fn check_safety(&self, _node: Node<'_>, _bytes: &[u8]) -> Option<SafetyFinding> {
        None
    }

    fn is_statement_exit_if(&self, _node: Node<'_>) -> bool {
        false
    }

    fn is_test_module(&self, _node: Node<'_>, _bytes: &[u8]) -> bool {
        false
    }

    fn is_line_comment(&self, trimmed: &str) -> bool {
        trimmed.starts_with("//")
    }

    fn is_hoisted_decl(&self, _node: Node<'_>) -> bool {
        false
    }

    fn is_non_value_ref(&self, _node: Node<'_>, _parent: Node<'_>) -> bool {
        false
    }

    fn has_format_string_refs(&self) -> bool {
        false
    }

    fn is_scope_boundary(&self, kind: &str) -> bool {
        self.syntax().is_block(kind) || self.syntax().is_function(kind)
    }

    fn allows_same_scope_shadowing(&self) -> bool {
        true
    }

    fn allows_forward_captures(&self) -> bool {
        false
    }

    fn is_function_scoped_decl(&self, _node: Node<'_>) -> bool {
        false
    }

    fn decl_value_field(&self, _kind: &str) -> Option<&'static str> {
        None
    }

    fn collect_decl_bindings(&self, _node: Node<'_>, _bytes: &[u8]) -> Vec<BindingSite> {
        Vec::new()
    }

    fn collect_param_bindings(&self, _fn_node: Node<'_>, _bytes: &[u8]) -> Vec<BindingSite> {
        Vec::new()
    }

    fn collect_excluded_local_names(&self, _fn_node: Node<'_>, _bytes: &[u8]) -> Vec<String> {
        Vec::new()
    }

    fn collect_import_bindings(&self, _root: Node<'_>, _bytes: &[u8]) -> Vec<ImportBinding> {
        Vec::new()
    }

    fn collect_private_functions(&self, _root: Node<'_>, _bytes: &[u8]) -> Vec<BindingSite> {
        Vec::new()
    }

    fn allowed_test_identifiers(&self) -> &'static [&'static str] {
        &[]
    }
}

pub fn analyzer_for(kind: ParserKind) -> &'static dyn Analyzer {
    match kind {
        ParserKind::Rust => &rust::RUST,
        ParserKind::TypeScript => &ecmascript::TYPESCRIPT,
        ParserKind::Tsx => &ecmascript::TSX,
        ParserKind::JavaScript => &ecmascript::JAVASCRIPT,
        ParserKind::Python => &python::PYTHON,
    }
}

pub fn parser_kind_from_name(name: &str) -> Option<ParserKind> {
    match name {
        "rust" => Some(ParserKind::Rust),
        "typescript" => Some(ParserKind::TypeScript),
        "tsx" => Some(ParserKind::Tsx),
        "javascript" => Some(ParserKind::JavaScript),
        "python" => Some(ParserKind::Python),
        _ => None,
    }
}

pub fn kind_for_extension(extension: &str) -> Option<ParserKind> {
    match extension {
        "rs" => Some(ParserKind::Rust),
        "ts" | "mts" | "cts" => Some(ParserKind::TypeScript),
        "tsx" => Some(ParserKind::Tsx),
        "js" | "mjs" | "cjs" | "jsx" => Some(ParserKind::JavaScript),
        "py" => Some(ParserKind::Python),
        _ => None,
    }
}

pub fn path_extension(path: &Path) -> String {
    path.extension()
        .and_then(|os_str| os_str.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

pub fn is_supported_code_file(path: &Path) -> bool {
    let extension = path_extension(path);
    kind_for_extension(&extension).is_some() || embedded_scripts::is_markup_extension(&extension)
}

pub fn resolve_source_units(path: &Path, source: &str) -> Vec<SourceUnit> {
    let extension = path_extension(path);
    if let Some(kind) = kind_for_extension(&extension) {
        return vec![SourceUnit {
            kind,
            code: source.to_string(),
            line_offset: 0,
        }];
    }
    if embedded_scripts::is_markup_extension(&extension) {
        return embedded_scripts::extract_embedded_units(&extension, source);
    }
    Vec::new()
}

pub fn resolve_source_units_with_parser(
    path: &Path,
    source: &str,
    parser_override: Option<ParserKind>,
) -> Vec<SourceUnit> {
    if let Some(kind) = parser_override {
        return vec![SourceUnit {
            kind,
            code: source.to_string(),
            line_offset: 0,
        }];
    }
    resolve_source_units(path, source)
}

pub fn parse_source(analyzer: &dyn Analyzer, source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&analyzer.grammar()).ok()?;
    parser.parse(source, None)
}
