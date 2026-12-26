use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;

use crate::file_discovery::{collect_target_files, normalize_match_path, read_utf8_if_text};
use crate::import_resolve::{resolve_import_targets, WorkspaceLayout};
use crate::parsers::symbol_sink::{ImportEntry, IndexSink};
use crate::parsers::{extractor_for, is_supported_code_file, parse_source, resolve_source_units};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImporterHit {
    pub target: PathBuf,
    pub caller: PathBuf,
    pub line: usize,
    pub module: String,
    pub symbol: Option<String>,
}

pub struct ReferenceGraph {
    root: PathBuf,
    code_files: HashSet<PathBuf>,
    rust_crate_roots: HashSet<PathBuf>,
    imports_by_file: Vec<(PathBuf, Vec<ImportEntry>)>,
}

impl ReferenceGraph {
    pub fn build(root: &Path, excludes: &GlobSet) -> io::Result<Self> {
        let canonical_root = canonicalize_root(root)?;
        let files = collect_target_files(
            std::slice::from_ref(&canonical_root),
            excludes,
            Some(&canonical_root),
        )?;
        let mut code_files = HashSet::new();
        let mut rust_crate_roots = HashSet::new();
        let mut imports_by_file = Vec::new();
        for file_path in files {
            if is_symlink(&file_path) {
                continue;
            }
            if file_path.file_name().and_then(|name| name.to_str()) == Some("Cargo.toml") {
                if let Some(parent) = file_path.parent() {
                    rust_crate_roots.insert(lexical_relative_path(parent, &canonical_root)?);
                }
                continue;
            }
            if !is_supported_code_file(&file_path) {
                continue;
            }
            let Some(source) = read_utf8_if_text(&file_path)? else {
                continue;
            };
            let relative_path = lexical_relative_path(&file_path, &canonical_root)?;
            let imports = extract_file_imports(&file_path, &source);
            code_files.insert(relative_path.clone());
            if !imports.is_empty() {
                imports_by_file.push((relative_path, imports));
            }
        }
        Ok(Self {
            root: canonical_root,
            code_files,
            rust_crate_roots,
            imports_by_file,
        })
    }

    pub fn find_importers(&self, target_paths: &[PathBuf]) -> io::Result<Vec<ImporterHit>> {
        let mut target_set = HashSet::new();
        for target_path in target_paths {
            let relative = canonical_relative_path(target_path, &self.root)?;
            if is_supported_code_file(&relative) {
                target_set.insert(relative);
            }
        }
        let layout = WorkspaceLayout {
            code_files: &self.code_files,
            rust_crate_roots: &self.rust_crate_roots,
        };
        let mut hits = Vec::new();
        for (caller_path, imports) in &self.imports_by_file {
            if target_set.contains(caller_path) {
                continue;
            }
            collect_caller_hits(caller_path, imports, &target_set, &layout, &mut hits);
        }
        hits.sort_by(|left, right| {
            left.target
                .cmp(&right.target)
                .then_with(|| left.caller.cmp(&right.caller))
                .then_with(|| left.line.cmp(&right.line))
                .then_with(|| left.module.cmp(&right.module))
                .then_with(|| left.symbol.cmp(&right.symbol))
        });
        Ok(hits)
    }
}

pub fn canonicalize_root(root: &Path) -> io::Result<PathBuf> {
    if !root.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Root path does not exist: {}", root.display()),
        ));
    }
    let canonical = fs::canonicalize(root)?;
    if !canonical.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Root path is not a directory: {}", root.display()),
        ));
    }
    Ok(canonical)
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

fn lexical_relative_path(path: &Path, canonical_root: &Path) -> io::Result<PathBuf> {
    let relative = path.strip_prefix(canonical_root).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Path '{}' is outside root '{}'",
                path.display(),
                canonical_root.display()
            ),
        )
    })?;
    Ok(PathBuf::from(normalize_match_path(relative)))
}

fn canonical_relative_path(path: &Path, canonical_root: &Path) -> io::Result<PathBuf> {
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        canonical_root.join(path)
    };
    let canonical_path = fs::canonicalize(&candidate)?;
    let relative = canonical_path.strip_prefix(canonical_root).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Path '{}' is outside root '{}'",
                path.display(),
                canonical_root.display()
            ),
        )
    })?;
    Ok(PathBuf::from(normalize_match_path(relative)))
}

fn extract_file_imports(path: &Path, source: &str) -> Vec<ImportEntry> {
    let mut imports = Vec::new();
    for unit in resolve_source_units(path, source) {
        let extractor = extractor_for(unit.kind);
        let Some(tree) = parse_source(extractor, &unit.code) else {
            continue;
        };
        let mut sink = IndexSink::new(unit.code.as_bytes(), unit.line_offset);
        extractor.extract_ast(tree.root_node(), &mut sink);
        imports.extend(sink.imports);
    }
    imports
}

fn collect_caller_hits(
    caller_path: &Path,
    imports: &[ImportEntry],
    target_set: &HashSet<PathBuf>,
    layout: &WorkspaceLayout<'_>,
    hits: &mut Vec<ImporterHit>,
) {
    for import_entry in imports {
        for resolved_target in resolve_import_targets(caller_path, import_entry, layout) {
            if target_set.contains(&resolved_target) {
                hits.push(ImporterHit {
                    target: resolved_target,
                    caller: caller_path.to_path_buf(),
                    line: import_entry.line,
                    module: import_entry.module.clone(),
                    symbol: import_entry.symbol.clone(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_graph_resolves_exact_targets_and_skips_unrelated_collisions() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-graph");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src/app")).unwrap();

        let target = base.join("src/config.rs");
        let nested_target = base.join("src/app/config.rs");
        let io_target = base.join("src/io.rs");
        let caller_a = base.join("src/main.rs");
        let caller_b = base.join("src/worker.rs");
        fs::write(&target, "pub fn base() {}\n").unwrap();
        fs::write(&nested_target, "pub fn load() {}\n").unwrap();
        fs::write(&io_target, "pub fn read() {}\n").unwrap();
        fs::write(
            &caller_a,
            "use std::io::Error;\nuse crate::app::config::load;\n",
        )
        .unwrap();
        fs::write(
            &caller_b,
            "use crate::config;\nuse crate::app::config::load;\n",
        )
        .unwrap();
        fs::write(base.join("src/blob.py"), b"\x00\xff\xfe").unwrap();

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let hits = graph
            .find_importers(&[target, nested_target, io_target])
            .unwrap();
        let summary: Vec<(String, String, usize)> = hits
            .iter()
            .map(|hit| {
                (
                    hit.target.to_string_lossy().into_owned(),
                    hit.caller.to_string_lossy().into_owned(),
                    hit.line,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("src/app/config.rs".into(), "src/main.rs".into(), 2),
                ("src/app/config.rs".into(), "src/worker.rs".into(), 2),
                ("src/config.rs".into(), "src/worker.rs".into(), 1),
            ]
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn skips_symlinks_and_rejects_missing_or_outside_targets() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-symlinks");
        let outside = std::env::temp_dir().join("alterlife-lint-unit-reference-outside");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let target = base.join("src/config.rs");
        let caller = base.join("src/main.rs");
        let external_file = outside.join("shared.rs");
        fs::write(&target, "pub fn base() {}\n").unwrap();
        fs::write(&caller, "use crate::config::base;\n").unwrap();
        fs::write(&external_file, "use crate::config::base;\n").unwrap();
        let external_link = base.join("src/ext_link.rs");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&external_file, &external_link).unwrap();
            std::os::unix::fs::symlink(&caller, base.join("src/alias_main.rs")).unwrap();
        }

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let hits = graph.find_importers(std::slice::from_ref(&target)).unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].caller, PathBuf::from("src/main.rs"));

        let missing_error = graph
            .find_importers(&[PathBuf::from("src/missing.rs")])
            .unwrap_err();
        assert_eq!(missing_error.kind(), io::ErrorKind::NotFound);

        let outside_error = graph.find_importers(&[external_file]).unwrap_err();
        assert_eq!(outside_error.kind(), io::ErrorKind::InvalidInput);
        #[cfg(unix)]
        {
            let link_error = graph.find_importers(&[external_link]).unwrap_err();
            assert_eq!(link_error.kind(), io::ErrorKind::InvalidInput);
        }

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }
}
