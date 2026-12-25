use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tree_sitter::Node;

use crate::file_discovery::{collect_target_files, compile_glob_set};
use crate::parsers::{analyzer_for, is_supported_code_file, parse_source, resolve_source_units};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportEntry {
    pub module: String,
    pub symbol: Option<String>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SymbolEntry {
    pub name: String,
    pub kind: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileAnalysisOutput {
    pub path: String,
    pub imports: Vec<ImportEntry>,
    pub symbols: Vec<SymbolEntry>,
}

/// Shared extraction sink passed to language AST analyzers during indexing.
pub struct IndexSink<'a> {
    pub bytes: &'a [u8],
    pub line_offset: usize,
    pub imports: Vec<ImportEntry>,
    pub symbols: Vec<SymbolEntry>,
}

impl<'a> IndexSink<'a> {
    pub fn new(bytes: &'a [u8], line_offset: usize) -> Self {
        Self {
            bytes,
            line_offset,
            imports: Vec::new(),
            symbols: Vec::new(),
        }
    }

    pub fn push_import(&mut self, module: String, symbol: Option<String>, line: usize) {
        self.imports.push(ImportEntry {
            module,
            symbol,
            line,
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

/// Runs AST symbol and import extraction over all supported source files under `paths`.
pub fn run_index(paths: &[PathBuf]) -> io::Result<String> {
    let empty_excludes = compile_glob_set(&[])?;
    let files = collect_target_files(paths, &empty_excludes, None)?;
    let mut analyses = Vec::new();
    for file in files {
        if let Some(analysis) = analyze_file(&file)? {
            analyses.push(analysis);
        }
    }
    serde_json::to_string(&analyses).map_err(io::Error::other)
}

pub fn analyze_file(path: &Path) -> io::Result<Option<FileAnalysisOutput>> {
    if !is_supported_code_file(path) {
        return Ok(None);
    }
    let source = fs::read_to_string(path)?;
    let mut imports = Vec::new();
    let mut symbols = Vec::new();
    for unit in resolve_source_units(path, &source) {
        let analyzer = analyzer_for(unit.kind);
        let Some(tree) = parse_source(analyzer, &unit.code) else {
            continue;
        };
        let mut sink = IndexSink::new(unit.code.as_bytes(), unit.line_offset);
        analyzer.extract_ast(tree.root_node(), &mut sink);
        imports.extend(sink.imports);
        symbols.extend(sink.symbols);
    }
    Ok(Some(FileAnalysisOutput {
        path: path.to_string_lossy().into_owned(),
        imports,
        symbols,
    }))
}

pub fn field_text<'a>(node: Node<'_>, field: &str, bytes: &'a [u8]) -> Option<&'a str> {
    node.child_by_field_name(field)
        .and_then(|child| node_text(child, bytes))
}

pub fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> Option<&'a str> {
    node.utf8_text(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_non_code_files_and_indexes_supported_modules() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-index");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let notes_path = base.join("notes.txt");
        let py_file = base.join("job.py");
        fs::write(&notes_path, "plain notes\n").unwrap();
        fs::write(&py_file, "import sys\ndef run_job():\n    pass\n").unwrap();

        assert!(analyze_file(&notes_path).unwrap().is_none());
        let json = run_index(std::slice::from_ref(&base)).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let items = parsed.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["imports"][0]["module"], "sys");
        assert_eq!(items[0]["symbols"][0]["name"], "run_job");

        let _ = fs::remove_dir_all(&base);
    }
}
