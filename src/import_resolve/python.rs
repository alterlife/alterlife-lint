use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::parsers::symbol_sink::ImportEntry;

use super::{append_extension, climb_directories, WorkspaceLayout};

pub(super) fn resolve_import(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    layout: &WorkspaceLayout<'_>,
) -> Vec<PathBuf> {
    let module = import_entry.module.as_str();
    let symbol = import_entry
        .symbol
        .as_deref()
        .filter(|name| !name.is_empty() && *name != "*");
    let dot_count = module.bytes().take_while(|&byte| byte == b'.').count();
    if dot_count > 0 {
        let Some(anchor) = climb_directories(caller_relative.parent(), dot_count - 1) else {
            return Vec::new();
        };
        let base = join_dotted_segments(&anchor, &module[dot_count..]);
        return probe_with_symbol(&base, symbol, layout.code_files);
    }
    let mut roots: Vec<&PathBuf> = layout.python_source_roots.iter().collect();
    roots.sort();
    for root in roots {
        let base = join_dotted_segments(root, module);
        let hit = probe_with_symbol(&base, symbol, layout.code_files);
        if !hit.is_empty() {
            return hit;
        }
    }
    Vec::new()
}

fn probe_with_symbol(
    base: &Path,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    if let Some(leaf) = symbol {
        let submodule_hit = probe_module(&base.join(leaf), code_files);
        if !submodule_hit.is_empty() {
            return submodule_hit;
        }
    }
    probe_module(base, code_files)
}

fn probe_module(base: &Path, code_files: &HashSet<PathBuf>) -> Vec<PathBuf> {
    if base.as_os_str().is_empty() {
        return Vec::new();
    }
    let package_file = base.join("__init__.py");
    if code_files.contains(&package_file) {
        return vec![package_file];
    }
    let module_file = append_extension(base, "py");
    if code_files.contains(&module_file) {
        return vec![module_file];
    }
    Vec::new()
}

fn join_dotted_segments(base: &Path, dotted: &str) -> PathBuf {
    let mut current = base.to_path_buf();
    for segment in dotted.split('.').filter(|part| !part.is_empty()) {
        current.push(segment);
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_import(module: &str, symbol: Option<&str>) -> ImportEntry {
        ImportEntry {
            module: module.to_string(),
            symbol: symbol.map(str::to_string),
            line: 1,
            is_mod_decl: false,
            inline_mod_depth: 0,
        }
    }

    fn path_set(entries: &[&str]) -> HashSet<PathBuf> {
        entries.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn resolves_src_layout_packages_and_submodule_precedence() {
        let code_files = path_set(&[
            "src/mypkg/__init__.py",
            "src/mypkg/auth.py",
            "src/mypkg/sub/__init__.py",
            "src/mypkg/sub/worker.py",
            "tests/test_auth.py",
        ]);
        let empty = HashSet::new();
        let py_roots = path_set(&["", "src"]);
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &empty,
            python_source_roots: &py_roots,
        };
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/app.py"),
                &sample_import(".", Some("auth")),
                &layout
            ),
            vec![PathBuf::from("src/mypkg/auth.py")]
        );
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/sub/worker.py"),
                &sample_import("..", Some("auth")),
                &layout
            ),
            vec![PathBuf::from("src/mypkg/auth.py")]
        );
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/sub/worker.py"),
                &sample_import("mypkg", Some("missing")),
                &layout
            ),
            vec![PathBuf::from("src/mypkg/__init__.py")]
        );
        assert_eq!(
            resolve_import(
                Path::new("tests/test_auth.py"),
                &sample_import("mypkg.auth", Some("login")),
                &layout
            ),
            vec![PathBuf::from("src/mypkg/auth.py")]
        );
        assert!(resolve_import(
            Path::new("tests/test_auth.py"),
            &sample_import("dotenv", Some("load")),
            &layout
        )
        .is_empty());
    }
}
