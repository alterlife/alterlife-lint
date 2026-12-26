use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;

use crate::file_discovery::{collect_target_files, normalize_match_path, read_utf8_if_text};
use crate::parsers::symbol_sink::{ImportEntry, IndexSink};
use crate::parsers::{extractor_for, is_supported_code_file, parse_source, resolve_source_units};

const CODE_EXTENSIONS_TO_STRIP: &[&str] = &[".tsx", ".ts", ".jsx", ".js", ".rs", ".py"];
const PACKAGE_ENTRY_STEMS: &[&str] = &["__init__", "index", "mod"];
const MODULE_SEPARATORS: &[&str] = &[".", "::", "/"];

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
        let mut imports_by_file = Vec::new();
        for file_path in files {
            if !is_supported_code_file(&file_path) {
                continue;
            }
            let Some(source) = read_utf8_if_text(&file_path)? else {
                continue;
            };
            let relative_path = relative_normalized_path(&file_path, &canonical_root)?;
            let imports = extract_file_imports(&file_path, &source);
            if !imports.is_empty() {
                imports_by_file.push((relative_path, imports));
            }
        }
        Ok(Self {
            root: canonical_root,
            imports_by_file,
        })
    }

    pub fn find_importers(&self, target_paths: &[PathBuf]) -> io::Result<Vec<ImporterHit>> {
        let mut target_list = Vec::new();
        let mut target_set = HashSet::new();
        for target_path in target_paths {
            let relative = relative_normalized_path(target_path, &self.root)?;
            if target_set.insert(relative.clone()) {
                target_list.push(relative);
            }
        }
        let mut hits = Vec::new();
        for (caller_path, imports) in &self.imports_by_file {
            if target_set.contains(caller_path) {
                continue;
            }
            collect_caller_hits(caller_path, imports, &target_list, &mut hits);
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

fn relative_normalized_path(path: &Path, canonical_root: &Path) -> io::Result<PathBuf> {
    let canonical_path = if path.is_absolute() {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        fs::canonicalize(canonical_root.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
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
    targets: &[PathBuf],
    hits: &mut Vec<ImporterHit>,
) {
    for import_entry in imports {
        let matched = targets
            .iter()
            .find(|target_path| is_matching_import(import_entry, target_path));
        if let Some(target_path) = matched {
            hits.push(ImporterHit {
                target: target_path.clone(),
                caller: caller_path.to_path_buf(),
                line: import_entry.line,
                module: import_entry.module.clone(),
                symbol: import_entry.symbol.clone(),
            });
        }
    }
}

fn is_matching_import(import_entry: &ImportEntry, target_relative: &Path) -> bool {
    let stem = target_relative
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let parent_name = target_relative
        .parent()
        .and_then(Path::file_name)
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let mut target_names = vec![stem];
    if PACKAGE_ENTRY_STEMS.contains(&stem) && !parent_name.is_empty() {
        target_names.push(parent_name);
    }
    if matches_exact_representation(&import_entry.module, target_relative, stem) {
        return true;
    }
    let clean_module = strip_code_extension(&import_entry.module);
    if matches_module_path(clean_module, &target_names) {
        return true;
    }
    matches_parent_symbol(
        clean_module,
        import_entry.symbol.as_deref(),
        target_relative,
        &target_names,
    )
}

fn matches_exact_representation(import_module: &str, target_relative: &Path, stem: &str) -> bool {
    if import_module == stem {
        return true;
    }
    let without_extension = target_relative.with_extension("");
    let parts: Vec<&str> = without_extension
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect();
    if parts.is_empty() {
        return false;
    }
    MODULE_SEPARATORS
        .iter()
        .any(|separator| import_module == parts.join(separator))
}

fn strip_code_extension(module: &str) -> &str {
    for extension in CODE_EXTENSIONS_TO_STRIP {
        if let Some(stripped) = module.strip_suffix(extension) {
            return stripped;
        }
    }
    module
}

fn matches_module_path(clean_module: &str, target_names: &[&str]) -> bool {
    target_names.iter().any(|name| {
        if name.is_empty() {
            return false;
        }
        clean_module == *name
            || MODULE_SEPARATORS.iter().any(|separator| {
                clean_module
                    .strip_suffix(name)
                    .is_some_and(|prefix| prefix.ends_with(separator))
            })
    })
}

fn matches_parent_symbol(
    clean_module: &str,
    import_symbol: Option<&str>,
    target_relative: &Path,
    target_names: &[&str],
) -> bool {
    let Some(symbol) = import_symbol else {
        return false;
    };
    if !target_names.contains(&symbol) {
        return false;
    }
    let Some(parent) = target_relative.parent() else {
        return true;
    };
    let parent_parts: Vec<&str> = parent
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect();
    if parent_parts.is_empty() {
        return true;
    }
    let parent_name = parent_parts[parent_parts.len() - 1];
    let dotted = parent_parts.join(".");
    let slashed = parent_parts.join("/");
    let exact_match = clean_module == parent_name
        || clean_module == dotted
        || clean_module == format!(".{dotted}")
        || clean_module == parent_parts.join("::")
        || clean_module == slashed
        || clean_module == format!("./{slashed}")
        || clean_module == format!("../{slashed}");
    if exact_match {
        return true;
    }
    MODULE_SEPARATORS.iter().any(|separator| {
        clean_module
            .strip_suffix(parent_name)
            .is_some_and(|prefix| prefix.ends_with(separator))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_import(module: &str, symbol: Option<&str>, line: usize) -> ImportEntry {
        ImportEntry {
            module: module.to_string(),
            symbol: symbol.map(str::to_string),
            line,
        }
    }

    #[test]
    fn matches_module_paths_extensions_package_entries_and_parent_symbols() {
        assert!(is_matching_import(
            &sample_import("crate::auth", Some("login"), 1),
            Path::new("src/auth/mod.rs")
        ));
        assert!(is_matching_import(
            &sample_import("crate::auth::token", Some("Token"), 2),
            Path::new("src/auth/token.rs")
        ));
        assert!(is_matching_import(
            &sample_import("./kit.ts", Some("calc"), 3),
            Path::new("src/kit.ts")
        ));
        assert!(is_matching_import(
            &sample_import("./components", Some("index"), 4),
            Path::new("src/components/index.tsx")
        ));
        assert!(is_matching_import(
            &sample_import("pkg.utils", Some("helpers"), 5),
            Path::new("pkg/utils/__init__.py")
        ));
        assert!(is_matching_import(
            &sample_import(".auth", Some("login"), 6),
            Path::new("auth/login.py")
        ));
        assert!(is_matching_import(
            &sample_import("other.auth", Some("login"), 7),
            Path::new("pkg/auth/login.py")
        ));
        assert!(!is_matching_import(
            &sample_import("unrelated", Some("value"), 8),
            Path::new("src/auth/token.rs")
        ));
        assert!(!is_matching_import(
            &sample_import("src/other", Some("token"), 9),
            Path::new("src/auth/token.rs")
        ));
    }

    #[test]
    fn builds_graph_skipping_binary_files_excludes_targets_and_sorts_hits() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-graph");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();

        let target = base.join("src/auth.py");
        let caller_a = base.join("src/api.py");
        let caller_b = base.join("src/worker.py");
        fs::write(&target, "def login():\n    return True\n").unwrap();
        fs::write(&caller_a, "from src.auth import login\n").unwrap();
        fs::write(&caller_b, "import src.auth\nfrom src.auth import login\n").unwrap();
        fs::write(base.join("src/blob.py"), b"\x00\xff\xfe").unwrap();

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let hits = graph.find_importers(std::slice::from_ref(&target)).unwrap();
        assert_eq!(hits.len(), 3, "{hits:?}");
        assert_eq!(hits[0].caller, PathBuf::from("src/api.py"));
        assert_eq!(hits[1].caller, PathBuf::from("src/worker.py"));
        assert_eq!(hits[1].line, 1);
        assert_eq!(hits[2].line, 2);

        let excluded_hits = graph
            .find_importers(&[target.clone(), caller_a.clone()])
            .unwrap();
        assert!(excluded_hits
            .iter()
            .all(|hit| hit.caller != Path::new("src/api.py")));

        let outside_error = graph
            .find_importers(&[PathBuf::from("/definitely-outside-root/file.py")])
            .unwrap_err();
        assert_eq!(outside_error.kind(), io::ErrorKind::InvalidInput);

        let _ = fs::remove_dir_all(&base);
    }
}
