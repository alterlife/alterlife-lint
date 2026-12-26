use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;
use serde::Serialize;

use crate::file_discovery::normalize_match_path;
use crate::reference_graph::{canonicalize_root, ImporterHit, ReferenceGraph};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImporterOutput {
    pub target: String,
    pub caller: String,
    pub line: usize,
    pub module: String,
    pub symbol: Option<String>,
}

impl From<ImporterHit> for ImporterOutput {
    fn from(hit: ImporterHit) -> Self {
        Self {
            target: normalize_match_path(&hit.target),
            caller: normalize_match_path(&hit.caller),
            line: hit.line,
            module: hit.module,
            symbol: hit.symbol,
        }
    }
}

pub fn run_find_importers(root: &Path, targets: &[PathBuf]) -> io::Result<String> {
    let canonical_root = canonicalize_root(root)?;
    let resolved_targets = resolve_targets(&canonical_root, targets)?;
    let graph = ReferenceGraph::build(&canonical_root, &GlobSet::empty())?;
    let hits = graph.find_importers(&resolved_targets)?;
    let outputs: Vec<ImporterOutput> = hits.into_iter().map(ImporterOutput::from).collect();
    serde_json::to_string(&outputs).map_err(io::Error::other)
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
}
