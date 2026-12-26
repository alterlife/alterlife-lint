use tree_sitter::Node;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportEntry {
    pub module: String,
    pub symbol: Option<String>,
    pub line: usize,
    pub is_mod_decl: bool,
    pub inline_mod_depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolEntry {
    pub name: String,
    pub kind: String,
    pub line: usize,
}

/// Shared extraction sink passed to language AST analyzers during indexing.
pub struct IndexSink<'a> {
    pub bytes: &'a [u8],
    pub line_offset: usize,
    pub inline_mod_depth: usize,
    pub imports: Vec<ImportEntry>,
    pub symbols: Vec<SymbolEntry>,
}

impl<'a> IndexSink<'a> {
    pub fn new(bytes: &'a [u8], line_offset: usize) -> Self {
        Self {
            bytes,
            line_offset,
            inline_mod_depth: 0,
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
            inline_mod_depth: self.inline_mod_depth,
        });
    }

    pub fn push_mod_decl(&mut self, module: String, line: usize) {
        self.imports.push(ImportEntry {
            module,
            symbol: None,
            line,
            is_mod_decl: true,
            inline_mod_depth: self.inline_mod_depth,
        });
    }

    pub fn push_named_symbol(&mut self, node: Node<'_>, kind: &str) {
        if let Some(name) = field_text(node, "name", self.bytes) {
            self.symbols.push(SymbolEntry {
                name: name.to_string(),
                kind: kind.to_string(),
                line: node.start_position().row + 1 + self.line_offset,
            });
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
