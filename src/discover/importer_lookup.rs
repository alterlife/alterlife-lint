use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;
use serde::Serialize;

use crate::engine::FilePolicy;
use crate::file_discovery::normalize_match_path;
use crate::parsers::path_extension;
use crate::reference_graph::{canonicalize_root, ImporterHit, ReferenceGraph};

use super::load_policy_config;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImporterOutput {
    pub target: String,
    pub caller: String,
    pub line: usize,
    pub module: String,
    pub symbol: Option<String>,
    pub is_test: bool,
}

impl ImporterOutput {
    fn from_hit(hit: ImporterHit, is_test: bool) -> Self {
        Self {
            target: normalize_match_path(&hit.target),
            caller: normalize_match_path(&hit.caller),
            line: hit.line,
            module: hit.module,
            symbol: hit.symbol,
            is_test,
        }
    }
}

pub fn run_find_importers(
    root: &Path,
    config_path: Option<&Path>,
    symbols: &[String],
    targets: &[PathBuf],
) -> io::Result<String> {
    validate_symbol_filters(symbols)?;
    let canonical_root = canonicalize_root(root)?;
    let config = load_policy_config(
        Some(&canonical_root),
        config_path,
        std::slice::from_ref(&canonical_root),
    )?;
    let resolved_targets = resolve_targets(&canonical_root, targets)?;
    let graph = ReferenceGraph::build(&canonical_root, &GlobSet::empty())?;
    let hits = graph.find_importers(&resolved_targets)?;
    let requested: HashSet<&str> = symbols.iter().map(String::as_str).collect();
    let outputs: Vec<ImporterOutput> = hits
        .into_iter()
        .filter(|hit| is_matching_symbol_hit(hit, &requested))
        .map(|hit| {
            let caller_path = canonical_root.join(&hit.caller);
            let is_test = config
                .resolve_file(&caller_path, &path_extension(&hit.caller))
                .in_tests;
            ImporterOutput::from_hit(hit, is_test)
        })
        .collect();
    serde_json::to_string(&outputs).map_err(io::Error::other)
}

fn validate_symbol_filters(symbols: &[String]) -> io::Result<()> {
    if symbols.iter().any(|name| name.trim().is_empty()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Symbol filter cannot be empty",
        ));
    }
    Ok(())
}

fn is_matching_symbol_hit(hit: &ImporterHit, requested: &HashSet<&str>) -> bool {
    if requested.is_empty() {
        return true;
    }
    let Some(symbol) = hit.symbol.as_deref() else {
        return true;
    };
    if symbol == "*" || requested.contains(symbol) {
        return true;
    }
    target_module_stem(&hit.target).is_some_and(|stem| stem == symbol)
}

fn target_module_stem(target: &Path) -> Option<&str> {
    let stem = target.file_stem()?.to_str()?;
    let extension = path_extension(target);
    let is_dir_entry = (stem == "__init__" && extension == "py")
        || (stem == "mod" && extension == "rs")
        || (stem == "index"
            && matches!(
                extension.as_str(),
                "ts" | "mts" | "cts" | "tsx" | "js" | "mjs" | "cjs" | "jsx"
            ));
    if is_dir_entry {
        return target.parent()?.file_name()?.to_str();
    }
    Some(stem)
}

fn resolve_targets(canonical_root: &Path, targets: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let mut resolved = Vec::with_capacity(targets.len());
    for target in targets {
        let candidate = if target.is_absolute() {
            target.to_path_buf()
        } else {
            let under_root = canonical_root.join(target);
            if under_root.exists() {
                under_root
            } else {
                target.to_path_buf()
            }
        };
        if !candidate.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Target path does not exist: {}", target.display()),
            ));
        }
        let canonical_target = fs::canonicalize(&candidate)?;
        if !canonical_target.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Target path is not a file: {}", target.display()),
            ));
        }
        if !canonical_target.starts_with(canonical_root) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Target path '{}' is outside root '{}'",
                    target.display(),
                    canonical_root.display()
                ),
            ));
        }
        resolved.push(canonical_target);
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_absolute_targets_and_rejects_invalid_targets() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-importer-lookup");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        let file = base.join("src/auth.rs");
        fs::write(&file, "pub fn login() {}\n").unwrap();

        let canonical_base = fs::canonicalize(&base).unwrap();
        let resolved = resolve_targets(
            &canonical_base,
            &[PathBuf::from("src/auth.rs"), file.clone()],
        )
        .unwrap();
        let canonical_file = fs::canonicalize(&file).unwrap();
        assert_eq!(resolved, vec![canonical_file.clone(), canonical_file]);

        let missing =
            resolve_targets(&canonical_base, &[PathBuf::from("src/missing.rs")]).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);

        let directory = resolve_targets(&canonical_base, &[PathBuf::from("src")]).unwrap_err();
        assert_eq!(directory.kind(), io::ErrorKind::InvalidInput);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn matches_symbol_filters_and_fails_closed_on_wildcards_and_module_stems() {
        assert!(validate_symbol_filters(&[]).is_ok());
        assert!(validate_symbol_filters(&["login".to_string()]).is_ok());
        assert_eq!(
            validate_symbol_filters(&["  ".to_string()])
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );

        assert_eq!(target_module_stem(Path::new("pkg/auth.py")), Some("auth"));
        assert_eq!(
            target_module_stem(Path::new("pkg/auth/__init__.py")),
            Some("auth")
        );
        assert_eq!(
            target_module_stem(Path::new("src/auth/mod.rs")),
            Some("auth")
        );
        assert_eq!(
            target_module_stem(Path::new("src/auth/index.ts")),
            Some("auth")
        );
        assert_eq!(target_module_stem(Path::new("src/index.rs")), Some("index"));

        let requested: HashSet<&str> = ["login"].into_iter().collect();
        let make_hit = |target: &str, symbol: Option<&str>| ImporterHit {
            target: PathBuf::from(target),
            caller: PathBuf::from("src/app.py"),
            line: 1,
            module: "pkg".to_string(),
            symbol: symbol.map(str::to_string),
        };
        assert!(is_matching_symbol_hit(
            &make_hit("pkg/auth.py", None),
            &requested
        ));
        assert!(is_matching_symbol_hit(
            &make_hit("pkg/auth.py", Some("*")),
            &requested
        ));
        assert!(is_matching_symbol_hit(
            &make_hit("pkg/auth.py", Some("login")),
            &requested
        ));
        assert!(is_matching_symbol_hit(
            &make_hit("pkg/auth.py", Some("auth")),
            &requested
        ));
        assert!(is_matching_symbol_hit(
            &make_hit("pkg/auth/__init__.py", Some("auth")),
            &requested
        ));
        assert!(!is_matching_symbol_hit(
            &make_hit("pkg/auth.py", Some("logout")),
            &requested
        ));
    }
}
