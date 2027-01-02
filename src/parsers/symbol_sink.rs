use tree_sitter::Node;

use crate::parsers::ast_hash::hash_ast_node;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportEntry {
    pub module: String,
    pub symbol: Option<String>,
    pub line: usize,
    pub is_mod_decl: bool,
    pub is_default_import: bool,
    pub inline_mod_depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolEntry {
    pub name: String,
    pub kind: String,
    pub line: usize,
    pub end_line: usize,
    pub in_tests: bool,
    pub ast_hash: String,
}

/// Shared extraction sink passed to language AST analyzers during indexing.
pub struct IndexSink<'a> {
    pub bytes: &'a [u8],
    pub line_offset: usize,
    pub in_tests: bool,
    pub inline_mod_depth: usize,
    compute_symbol_hashes: bool,
    pub imports: Vec<ImportEntry>,
    pub symbols: Vec<SymbolEntry>,
}

impl<'a> IndexSink<'a> {
    pub fn new(bytes: &'a [u8], line_offset: usize) -> Self {
        Self {
            bytes,
            line_offset,
            in_tests: false,
            inline_mod_depth: 0,
            compute_symbol_hashes: false,
            imports: Vec::new(),
            symbols: Vec::new(),
        }
    }

    pub fn for_index(bytes: &'a [u8], line_offset: usize, in_tests: bool) -> Self {
        Self {
            bytes,
            line_offset,
            in_tests,
            inline_mod_depth: 0,
            compute_symbol_hashes: true,
            imports: Vec::new(),
            symbols: Vec::new(),
        }
    }

    pub fn push_import(&mut self, module: String, symbol: Option<String>, line: usize) {
        self.imports.push(ImportEntry {
            module,
            symbol,
            line,
            is_mod_decl: false,
            is_default_import: false,
            inline_mod_depth: self.inline_mod_depth,
        });
    }

    pub fn push_default_import(&mut self, module: String, symbol: String, line: usize) {
        self.imports.push(ImportEntry {
            module,
            symbol: Some(symbol),
            line,
            is_mod_decl: false,
            is_default_import: true,
            inline_mod_depth: self.inline_mod_depth,
        });
    }

    pub fn push_mod_decl(&mut self, module: String, line: usize) {
        self.imports.push(ImportEntry {
            module,
            symbol: None,
            line,
            is_mod_decl: true,
            is_default_import: false,
            inline_mod_depth: self.inline_mod_depth,
        });
    }

    pub fn push_symbol(&mut self, node: Node<'_>, name: String, kind: &str) {
        let ast_hash = if self.compute_symbol_hashes {
            hash_ast_node(node, self.bytes, false)
        } else {
            String::new()
        };
        self.symbols.push(SymbolEntry {
            name,
            kind: kind.to_string(),
            line: node.start_position().row + 1 + self.line_offset,
            end_line: node.end_position().row + 1 + self.line_offset,
            in_tests: self.in_tests,
            ast_hash,
        });
    }

    pub fn push_named_symbol(&mut self, node: Node<'_>, kind: &str) {
        if let Some(name) = field_text(node, "name", self.bytes) {
            self.push_symbol(node, name.to_string(), kind);
        }
    }
}

pub fn field_text<'a>(node: Node<'_>, field: &str, bytes: &'a [u8]) -> Option<&'a str> {
    node.child_by_field_name(field)
        .and_then(|child| node_text(child, bytes))
}

pub fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> Option<&'a str> {
    node.utf8_text(bytes).ok()
}
