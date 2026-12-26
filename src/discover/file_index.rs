use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;
use serde::Serialize;

use crate::file_discovery::collect_target_files;
use crate::parsers::symbol_sink::{ImportEntry, IndexSink, SymbolEntry};
use crate::parsers::{extractor_for, is_supported_code_file, parse_source, resolve_source_units};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportOutput {
    pub module: String,
    pub symbol: Option<String>,
    pub line: usize,
}

impl From<ImportEntry> for ImportOutput {
    fn from(entry: ImportEntry) -> Self {
        Self {
            module: entry.module,
            symbol: entry.symbol,
            line: entry.line,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SymbolOutput {
    pub name: String,
    pub kind: String,
    pub line: usize,
}

impl From<SymbolEntry> for SymbolOutput {
    fn from(entry: SymbolEntry) -> Self {
        Self {
            name: entry.name,
            kind: entry.kind,
            line: entry.line,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileAnalysisOutput {
    pub path: String,
    pub imports: Vec<ImportOutput>,
    pub symbols: Vec<SymbolOutput>,
}

/// Runs AST symbol and import extraction over all supported source files under `paths`.
pub fn run_index(paths: &[PathBuf]) -> io::Result<String> {
    let empty_excludes = GlobSet::empty();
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
        let extractor = extractor_for(unit.kind);
        let Some(tree) = parse_source(extractor, &unit.code) else {
            continue;
        };
        let mut sink = IndexSink::new(unit.code.as_bytes(), unit.line_offset);
        extractor.extract_ast(tree.root_node(), &mut sink);
        imports.extend(sink.imports.into_iter().map(ImportOutput::from));
        symbols.extend(sink.symbols.into_iter().map(SymbolOutput::from));
    }
    Ok(Some(FileAnalysisOutput {
        path: path.to_string_lossy().into_owned(),
        imports,
        symbols,
    }))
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
