pub mod ast_hash;
pub mod ecmascript;
pub mod embedded_scripts;
pub mod markdown;
pub mod python;
pub mod rust;
pub mod symbol_sink;

use std::ops::Range;
use std::path::Path;

use tree_sitter::{Language, Node, Parser, Tree};

use symbol_sink::IndexSink;

pub const PARSER_EXTENSIONS: &[(&str, ParserKind)] = &[
    ("rs", ParserKind::Rust),
    ("ts", ParserKind::TypeScript),
    ("mts", ParserKind::TypeScript),
    ("cts", ParserKind::TypeScript),
    ("tsx", ParserKind::Tsx),
    ("js", ParserKind::JavaScript),
    ("mjs", ParserKind::JavaScript),
    ("cjs", ParserKind::JavaScript),
    ("jsx", ParserKind::JavaScript),
    ("py", ParserKind::Python),
];

/// Supported AST-analyzed source parsers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParserKind {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
}

/// Extracted code unit with line offset relative to its host file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUnit {
    pub kind: ParserKind,
    pub code: String,
    pub line_offset: usize,
    pub byte_range: Range<usize>,
}

/// Declared file-private function checked for zero references in file scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingSite {
    pub name: String,
    pub line: usize,
    pub column: usize,
}

pub fn make_binding_site(node: Node<'_>, bytes: &[u8]) -> Option<BindingSite> {
    let name = node.utf8_text(bytes).ok()?.to_string();
    Some(BindingSite {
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
    pub blocks: &'static [&'static str],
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

    pub fn is_block(&self, kind: &str) -> bool {
        self.blocks.contains(&kind)
    }
}

/// Provides the Tree-sitter grammar shared by AST indexing and linting.
pub trait SyntaxGrammar: Sync {
    fn grammar(&self) -> Language;
}

/// Extracts top-level symbols and imports for discovery commands.
pub trait SymbolExtractor: SyntaxGrammar {
    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>);
}

/// Language-specific AST taxonomy and predicate queries consumed by lint rules.
pub trait LintLanguage: SyntaxGrammar {
    fn syntax(&self) -> &'static SyntaxKinds;
    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool;

    fn is_binding_identifier_node(&self, node: Node<'_>) -> bool {
        if !matches!(
            node.kind(),
            "identifier" | "property_identifier" | "type_identifier"
        ) {
            return false;
        }
        node.parent()
            .is_some_and(|parent| self.is_binding_identifier(node, parent))
    }

    fn loop_header_field(&self, _loop_kind: &str) -> Option<&'static str> {
        None
    }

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

    fn is_suppressed_attr(&self, _node: Node<'_>, _bytes: &[u8]) -> bool {
        false
    }

    fn is_test_module(&self, _node: Node<'_>, _bytes: &[u8]) -> bool {
        false
    }

    fn is_line_comment(&self, trimmed: &str) -> bool {
        trimmed.starts_with("//")
    }

    fn is_non_value_ref(&self, _node: Node<'_>, _parent: Node<'_>) -> bool {
        false
    }

    fn has_format_string_refs(&self) -> bool {
        false
    }

    fn collect_private_functions(&self, _root: Node<'_>, _bytes: &[u8]) -> Vec<BindingSite> {
        Vec::new()
    }

    fn allowed_test_identifiers(&self) -> &'static [&'static str] {
        &[]
    }
}

pub fn extractor_for(kind: ParserKind) -> &'static dyn SymbolExtractor {
    match kind {
        ParserKind::Rust => &rust::RUST,
        ParserKind::TypeScript => &ecmascript::TYPESCRIPT,
        ParserKind::Tsx => &ecmascript::TSX,
        ParserKind::JavaScript => &ecmascript::JAVASCRIPT,
        ParserKind::Python => &python::PYTHON,
    }
}

pub fn lint_language_for(kind: ParserKind) -> &'static dyn LintLanguage {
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
    PARSER_EXTENSIONS
        .iter()
        .find_map(|(known, kind)| (*known == extension).then_some(*kind))
}

pub fn code_extensions() -> Vec<&'static str> {
    PARSER_EXTENSIONS
        .iter()
        .map(|(extension, _)| *extension)
        .chain(embedded_scripts::MARKUP_EXTENSIONS.iter().copied())
        .collect()
}

pub fn path_extension(path: &Path) -> String {
    path.extension()
        .and_then(|os_str| os_str.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

pub fn is_code_extension(extension: &str) -> bool {
    kind_for_extension(extension).is_some() || embedded_scripts::is_markup_extension(extension)
}

pub fn is_supported_code_file(path: &Path) -> bool {
    let extension = path_extension(path);
    is_code_extension(&extension)
}

pub fn resolve_source_units(path: &Path, source: &str) -> Vec<SourceUnit> {
    let extension = path_extension(path);
    if let Some(kind) = kind_for_extension(&extension) {
        return vec![SourceUnit {
            kind,
            code: source.to_string(),
            line_offset: 0,
            byte_range: 0..source.len(),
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
            byte_range: 0..source.len(),
        }];
    }
    resolve_source_units(path, source)
}

pub fn parse_source(grammar: &dyn SyntaxGrammar, source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&grammar.grammar()).ok()?;
    parser.parse(source, None)
}
