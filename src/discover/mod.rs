pub mod doc_citations;
pub mod file_index;
pub mod importer_lookup;
pub mod symbol_lookup;

use std::io;
use std::path::{Path, PathBuf};

use crate::config::LintConfig;
use crate::engine::RuleCatalog;
use crate::reference_graph::canonicalize_root;

pub(super) fn load_policy_config(
    root: Option<&Path>,
    config_path: Option<&Path>,
    search_roots: &[PathBuf],
) -> io::Result<LintConfig> {
    let builtin_rules = crate::rules::builtin_rules();
    let catalog = RuleCatalog::from_rules(&builtin_rules);
    let discovery_roots = match root {
        Some(root_path) => vec![root_path.to_path_buf()],
        None => search_roots.to_vec(),
    };
    let (mut config, _) = LintConfig::load(config_path, None, &discovery_roots, &catalog)?;
    if let Some(root_path) = root {
        config.base_dir = Some(canonicalize_root(root_path)?);
    }
    Ok(config)
}
