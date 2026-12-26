use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;

use crate::file_discovery::{collect_target_files, normalize_match_path, read_utf8_if_text};
use crate::parsers::symbol_sink::{ImportEntry, IndexSink};
use crate::parsers::{
    extractor_for, is_code_extension, is_supported_code_file, parse_source, resolve_source_units,
};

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
            if !is_supported_code_file(&file_path) || is_symlink(&file_path) {
                continue;
            }
            let Some(source) = read_utf8_if_text(&file_path)? else {
                continue;
            };
            let relative_path = lexical_relative_path(&file_path, &canonical_root)?;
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
            let relative = canonical_relative_path(target_path, &self.root)?;
            if !is_supported_code_file(&relative) {
                continue;
            }
            if target_set.insert(relative.clone()) {
                target_list.push(relative);
            }
        }
        target_list.sort();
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
    targets: &[PathBuf],
    hits: &mut Vec<ImporterHit>,
) {
    for import_entry in imports {
        for target_path in targets {
            if is_matching_import(import_entry, target_path) {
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
        parent_name,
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
    let Some((stem, extension)) = module.rsplit_once('.') else {
        return module;
    };
    if stem.is_empty() || stem.ends_with('/') || stem.ends_with('.') {
        return module;
    }
    if is_code_extension(&extension.to_ascii_lowercase()) {
        stem
    } else {
        module
    }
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
    parent_name: &str,
    target_names: &[&str],
) -> bool {
    let Some(symbol) = import_symbol else {
        return false;
    };
    if parent_name.is_empty() || !target_names.contains(&symbol) {
        return false;
    }
    matches_module_path(clean_module, &[parent_name])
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
    fn matches_module_paths_all_supported_extensions_and_parent_symbols() {
        assert!(is_matching_import(
            &sample_import("crate::auth", Some("login"), 1),
            Path::new("src/auth/mod.rs")
        ));
        assert!(is_matching_import(
            &sample_import("crate::auth::token", Some("Token"), 2),
            Path::new("src/auth/token.rs")
        ));
        for (import_path, expected) in [
            ("./kit.ts", "./kit"),
            ("./kit.TS", "./kit"),
            ("./kit.tsx", "./kit"),
            ("./kit.mts", "./kit"),
            ("./kit.cts", "./kit"),
            ("./kit.js", "./kit"),
            ("./kit.jsx", "./kit"),
            ("./kit.mjs", "./kit"),
            ("./kit.cjs", "./kit"),
            ("../components/Card.astro", "../components/Card"),
            ("./Modal.svelte", "./Modal"),
            ("src/auth.rs", "src/auth"),
            ("src/auth.py", "src/auth"),
            (".rs", ".rs"),
            ("./.ts", "./.ts"),
            ("..py", "..py"),
        ] {
            assert_eq!(strip_code_extension(import_path), expected, "{import_path}");
        }
        assert!(is_matching_import(
            &sample_import("../components/Card.astro", None, 3),
            Path::new("components/Card.astro")
        ));
        assert!(is_matching_import(
            &sample_import("./Modal.svelte", None, 3),
            Path::new("components/Modal.svelte")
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
        assert!(!is_matching_import(
            &sample_import("dotenv", Some("config"), 7),
            Path::new("config.py")
        ));
        assert!(is_matching_import(
            &sample_import("config", Some("load"), 8),
            Path::new("config.py")
        ));
        assert!(!is_matching_import(
            &sample_import("unrelated", Some("value"), 9),
            Path::new("src/auth/token.rs")
        ));
        assert!(!is_matching_import(
            &sample_import("src/other", Some("token"), 10),
            Path::new("src/auth/token.rs")
        ));
    }

    #[test]
    fn builds_graph_skipping_binary_and_sorts_multi_caller_hits() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-graph");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src/app")).unwrap();

        let target = base.join("src/config.rs");
        let nested_target = base.join("src/app/config.rs");
        let caller_a = base.join("src/main.rs");
        let caller_b = base.join("src/worker.rs");
        fs::write(&target, "pub fn base() {}\n").unwrap();
        fs::write(&nested_target, "pub fn load() {}\n").unwrap();
        fs::write(&caller_a, "use crate::app::config::load;\n").unwrap();
        fs::write(
            &caller_b,
            "use crate::config::base;\nuse crate::app::config::load;\n",
        )
        .unwrap();
        fs::write(base.join("src/blob.py"), b"\x00\xff\xfe").unwrap();

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let forward_hits = graph
            .find_importers(&[target.clone(), nested_target.clone()])
            .unwrap();
        let reverse_hits = graph.find_importers(&[nested_target, target]).unwrap();
        assert_eq!(forward_hits, reverse_hits);
        let summary: Vec<(String, String, usize)> = forward_hits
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
                ("src/app/config.rs".into(), "src/main.rs".into(), 1),
                ("src/app/config.rs".into(), "src/worker.rs".into(), 1),
                ("src/app/config.rs".into(), "src/worker.rs".into(), 2),
                ("src/config.rs".into(), "src/main.rs".into(), 1),
                ("src/config.rs".into(), "src/worker.rs".into(), 1),
                ("src/config.rs".into(), "src/worker.rs".into(), 2),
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
