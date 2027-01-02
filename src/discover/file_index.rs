use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;
use serde::Serialize;

use crate::engine::FilePolicy;
use crate::file_discovery::collect_target_files;
use crate::parsers::ast_hash::{hash_ast_node, hash_ast_node_into, hash_tagged_bytes, Sha256};
use crate::parsers::embedded_scripts::is_markup_extension;
use crate::parsers::symbol_sink::{ImportEntry, IndexSink, SymbolEntry};
use crate::parsers::{
    extractor_for, is_supported_code_file, parse_source, path_extension, resolve_source_units,
    ParserKind, SourceUnit,
};

use crate::reference_graph::canonicalize_root;

use super::load_policy_config;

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
    pub end_line: usize,
    pub in_tests: bool,
    pub ast_hash: String,
}

impl From<SymbolEntry> for SymbolOutput {
    fn from(entry: SymbolEntry) -> Self {
        Self {
            name: entry.name,
            kind: entry.kind,
            line: entry.line,
            end_line: entry.end_line,
            in_tests: entry.in_tests,
            ast_hash: entry.ast_hash,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileAnalysisOutput {
    pub path: String,
    pub is_test: bool,
    pub has_syntax_error: bool,
    pub ast_hash: Option<String>,
    pub non_test_ast_hash: Option<String>,
    pub imports: Vec<ImportOutput>,
    pub symbols: Vec<SymbolOutput>,
}

struct AnalyzedUnits {
    has_syntax_error: bool,
    ast_hash: Option<String>,
    non_test_ast_hash: Option<String>,
    imports: Vec<ImportOutput>,
    symbols: Vec<SymbolOutput>,
}

/// Runs AST symbol, import, and hash extraction over all supported source files under `paths`.
pub fn run_index(
    paths: &[PathBuf],
    root: Option<&Path>,
    config_path: Option<&Path>,
) -> io::Result<String> {
    let canonical_root = root.map(canonicalize_root).transpose()?;
    let config = load_policy_config(canonical_root, config_path, paths)?;
    let empty_excludes = GlobSet::empty();
    let files = collect_target_files(paths, &empty_excludes, config.base_dir.as_deref())?;
    let mut analyses = Vec::new();
    for file in files {
        if let Some(analysis) = analyze_file(&file, &config)? {
            analyses.push(analysis);
        }
    }
    serde_json::to_string(&analyses).map_err(io::Error::other)
}

pub fn analyze_file(
    path: &Path,
    policy: &dyn FilePolicy,
) -> io::Result<Option<FileAnalysisOutput>> {
    if !is_supported_code_file(path) {
        return Ok(None);
    }
    let extension = path_extension(path);
    let is_test = policy.resolve_file(path, &extension).in_tests;
    let source = fs::read_to_string(path)?;
    let units = resolve_source_units(path, &source);
    let analyzed = if is_markup_extension(&extension) {
        analyze_embedded_units(&source, &units, is_test)
    } else {
        analyze_code_units(&units, is_test)
    };
    Ok(Some(FileAnalysisOutput {
        path: path.to_string_lossy().into_owned(),
        is_test,
        has_syntax_error: analyzed.has_syntax_error,
        ast_hash: analyzed.ast_hash,
        non_test_ast_hash: analyzed.non_test_ast_hash,
        imports: analyzed.imports,
        symbols: analyzed.symbols,
    }))
}

fn analyze_code_units(units: &[SourceUnit], is_test: bool) -> AnalyzedUnits {
    let Some(unit) = units.first() else {
        return empty_analyzed_units(false, Vec::new(), Vec::new());
    };
    let extractor = extractor_for(unit.kind);
    let Some(tree) = parse_source(extractor, &unit.code) else {
        return empty_analyzed_units(true, Vec::new(), Vec::new());
    };
    let root = tree.root_node();
    let bytes = unit.code.as_bytes();
    let (imports, symbols) = extract_unit_entries(extractor, root, unit, is_test);
    if root.has_error() {
        return empty_analyzed_units(true, imports, symbols);
    }
    let full_hash = hash_ast_node(root, bytes, false);
    let non_test_ast_hash = if is_test {
        None
    } else if unit.kind == ParserKind::Rust {
        Some(hash_ast_node(root, bytes, true))
    } else {
        Some(full_hash.clone())
    };
    AnalyzedUnits {
        has_syntax_error: false,
        ast_hash: Some(full_hash),
        non_test_ast_hash,
        imports,
        symbols,
    }
}

fn analyze_embedded_units(source: &str, units: &[SourceUnit], is_test: bool) -> AnalyzedUnits {
    let mut imports = Vec::new();
    let mut symbols = Vec::new();
    let mut has_syntax_error = false;
    let mut hasher = Sha256::new();
    let mut cursor = 0usize;

    for unit in units {
        let prefix = source.get(cursor..unit.byte_range.start).unwrap_or("");
        hash_tagged_bytes(&mut hasher, b'M', prefix.as_bytes());
        cursor = unit.byte_range.end;

        let extractor = extractor_for(unit.kind);
        let Some(tree) = parse_source(extractor, &unit.code) else {
            has_syntax_error = true;
            continue;
        };
        let root = tree.root_node();
        let (unit_imports, unit_symbols) = extract_unit_entries(extractor, root, unit, is_test);
        imports.extend(unit_imports);
        symbols.extend(unit_symbols);
        if root.has_error() {
            has_syntax_error = true;
        } else if !has_syntax_error {
            hash_tagged_bytes(&mut hasher, b'K', parser_kind_tag(unit.kind));
            hash_ast_node_into(root, unit.code.as_bytes(), false, &mut hasher);
        }
    }

    hash_tagged_bytes(
        &mut hasher,
        b'M',
        source.get(cursor..).unwrap_or("").as_bytes(),
    );
    if has_syntax_error {
        return empty_analyzed_units(true, imports, symbols);
    }
    let digest = hasher.finalize_hex();
    let non_test_ast_hash = (!is_test).then(|| digest.clone());
    AnalyzedUnits {
        has_syntax_error: false,
        ast_hash: Some(digest),
        non_test_ast_hash,
        imports,
        symbols,
    }
}

fn empty_analyzed_units(
    has_syntax_error: bool,
    imports: Vec<ImportOutput>,
    symbols: Vec<SymbolOutput>,
) -> AnalyzedUnits {
    AnalyzedUnits {
        has_syntax_error,
        ast_hash: None,
        non_test_ast_hash: None,
        imports,
        symbols,
    }
}

fn extract_unit_entries(
    extractor: &dyn crate::parsers::SymbolExtractor,
    root: tree_sitter::Node<'_>,
    unit: &SourceUnit,
    is_test: bool,
) -> (Vec<ImportOutput>, Vec<SymbolOutput>) {
    let mut sink = IndexSink::for_index(unit.code.as_bytes(), unit.line_offset, is_test);
    extractor.extract_ast(root, &mut sink);
    let imports = sink.imports.into_iter().map(ImportOutput::from).collect();
    let symbols = sink.symbols.into_iter().map(SymbolOutput::from).collect();
    (imports, symbols)
}

fn parser_kind_tag(kind: ParserKind) -> &'static [u8] {
    match kind {
        ParserKind::Rust => b"rust",
        ParserKind::TypeScript => b"typescript",
        ParserKind::Tsx => b"tsx",
        ParserKind::JavaScript => b"javascript",
        ParserKind::Python => b"python",
    }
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

        let canonical_base = canonicalize_root(&base).unwrap();
        let config =
            load_policy_config(Some(canonical_base), None, std::slice::from_ref(&base)).unwrap();
        assert!(analyze_file(&notes_path, &config).unwrap().is_none());
        let json = run_index(std::slice::from_ref(&base), Some(&base), None).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let items = parsed.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["is_test"], false);
        assert_eq!(items[0]["has_syntax_error"], false);
        assert!(items[0]["ast_hash"].is_string());
        assert_eq!(items[0]["non_test_ast_hash"], items[0]["ast_hash"]);
        assert_eq!(items[0]["imports"][0]["module"], "sys");
        assert_eq!(items[0]["symbols"][0]["name"], "run_job");
        assert_eq!(items[0]["symbols"][0]["line"], 2);
        assert_eq!(items[0]["symbols"][0]["end_line"], 3);
        assert_eq!(items[0]["symbols"][0]["in_tests"], false);
        assert!(items[0]["symbols"][0]["ast_hash"].is_string());

        let _ = fs::remove_dir_all(&base);
    }
}
