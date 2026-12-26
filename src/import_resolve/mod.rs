mod python;
mod rust;
mod script;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::parsers::embedded_scripts::is_markup_extension;
use crate::parsers::symbol_sink::ImportEntry;
use crate::parsers::{kind_for_extension, path_extension, ParserKind};

pub struct WorkspaceLayout<'a> {
    pub code_files: &'a HashSet<PathBuf>,
    pub rust_crate_roots: &'a HashSet<PathBuf>,
    pub python_project_roots: &'a HashSet<PathBuf>,
    pub python_source_roots: &'a HashSet<PathBuf>,
}

pub fn resolve_import_targets(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    layout: &WorkspaceLayout<'_>,
) -> Option<PathBuf> {
    let extension = path_extension(caller_relative);
    if is_markup_extension(&extension) {
        return script::resolve_import(caller_relative, &import_entry.module, layout.code_files);
    }
    match kind_for_extension(&extension) {
        Some(ParserKind::Rust) => rust::resolve_import(caller_relative, import_entry, layout),
        Some(ParserKind::Python) => python::resolve_import(caller_relative, import_entry, layout),
        Some(ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript) => {
            script::resolve_import(caller_relative, &import_entry.module, layout.code_files)
        }
        None => None,
    }
}

pub(super) fn find_nearest_root(
    caller_relative: &Path,
    roots: &HashSet<PathBuf>,
) -> Option<PathBuf> {
    let mut ancestor = caller_relative.parent();
    while let Some(directory) = ancestor {
        if roots.contains(directory) {
            return Some(directory.to_path_buf());
        }
        ancestor = directory.parent();
    }
    None
}

pub(super) fn append_extension(base: &Path, extension: &str) -> PathBuf {
    let mut path_text = base.as_os_str().to_os_string();
    path_text.push(".");
    path_text.push(extension);
    PathBuf::from(path_text)
}

pub(super) fn climb_directories(start: Option<&Path>, levels: usize) -> Option<PathBuf> {
    let mut current = start.unwrap_or_else(|| Path::new("")).to_path_buf();
    for _ in 0..levels {
        if current.as_os_str().is_empty() {
            return None;
        }
        current.pop();
    }
    Some(current)
}
