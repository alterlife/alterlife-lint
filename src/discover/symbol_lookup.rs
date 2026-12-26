use std::io;
use std::path::Path;

use globset::GlobSet;
use serde::Serialize;

use crate::file_discovery::normalize_match_path;
use crate::reference_graph::{canonicalize_root, ReferenceGraph, SymbolHit};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SymbolOutput {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub line: usize,
}

impl From<SymbolHit> for SymbolOutput {
    fn from(hit: SymbolHit) -> Self {
        Self {
            name: hit.name,
            kind: hit.kind,
            path: normalize_match_path(&hit.path),
            line: hit.line,
        }
    }
}

pub fn run_find_symbols(root: &Path, names: &[String]) -> io::Result<String> {
    validate_symbol_names(names)?;
    let canonical_root = canonicalize_root(root)?;
    let graph = ReferenceGraph::build(&canonical_root, &GlobSet::empty())?;
    let hits = graph.find_symbols(names);
    let outputs: Vec<SymbolOutput> = hits.into_iter().map(SymbolOutput::from).collect();
    serde_json::to_string(&outputs).map_err(io::Error::other)
}

fn validate_symbol_names(names: &[String]) -> io::Result<()> {
    if names.is_empty() || names.iter().any(|name| name.trim().is_empty()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Symbol name cannot be empty",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn rejects_empty_and_whitespace_symbol_names() {
        let empty = validate_symbol_names(&[]).unwrap_err();
        assert_eq!(empty.kind(), io::ErrorKind::InvalidInput);

        let blank = validate_symbol_names(&[String::new()]).unwrap_err();
        assert_eq!(blank.kind(), io::ErrorKind::InvalidInput);

        let spaces = validate_symbol_names(&["valid".to_string(), "   ".to_string()]).unwrap_err();
        assert_eq!(spaces.kind(), io::ErrorKind::InvalidInput);

        assert!(validate_symbol_names(&["verify".to_string()]).is_ok());
    }

    #[test]
    fn normalizes_symbol_output_paths() {
        let hit = SymbolHit {
            name: "verify".to_string(),
            kind: "function".to_string(),
            path: PathBuf::from("./src\\auth\\mod.rs"),
            line: 7,
        };
        let output = SymbolOutput::from(hit);
        assert_eq!(
            output,
            SymbolOutput {
                name: "verify".to_string(),
                kind: "function".to_string(),
                path: "src/auth/mod.rs".to_string(),
                line: 7,
            }
        );
    }
}
