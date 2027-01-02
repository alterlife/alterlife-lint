use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::parsers::symbol_sink::ImportEntry;

use super::{append_extension, climb_directories, find_nearest_root, WorkspaceLayout};

pub(super) fn resolve_import(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    layout: &WorkspaceLayout<'_>,
) -> Option<PathBuf> {
    let module = import_entry.module.as_str();
    let symbol = import_entry
        .symbol
        .as_deref()
        .filter(|name| !name.is_empty() && *name != "*");
    let owner = find_nearest_root(caller_relative, layout.python_project_roots).unwrap_or_default();
    let dot_count = module.bytes().take_while(|&byte| byte == b'.').count();
    if dot_count > 0 {
        let anchor = climb_directories(caller_relative.parent(), dot_count - 1)?;
        let boundary = python_source_boundary(caller_relative, &owner, layout.python_src_projects);
        if !anchor.starts_with(&boundary) {
            return None;
        }
        let base = join_dotted_segments(&anchor, &module[dot_count..]);
        return probe_with_symbol(&base, symbol, layout.code_files);
    }
    for root in candidate_source_roots(&owner, layout.python_src_projects) {
        let base = join_dotted_segments(&root, module);
        if let Some(hit) = probe_with_symbol(&base, symbol, layout.code_files) {
            return Some(hit);
        }
    }
    None
}

fn candidate_source_roots(owner: &Path, python_src_projects: &HashSet<PathBuf>) -> Vec<PathBuf> {
    let mut roots = Vec::with_capacity(2);
    if python_src_projects.contains(owner) {
        roots.push(owner.join("src"));
    }
    roots.push(owner.to_path_buf());
    roots
}

fn python_source_boundary(
    caller_relative: &Path,
    owner: &Path,
    python_src_projects: &HashSet<PathBuf>,
) -> PathBuf {
    if python_src_projects.contains(owner) {
        let src_root = owner.join("src");
        if caller_relative.starts_with(&src_root) {
            return src_root;
        }
    }
    owner.to_path_buf()
}

fn probe_with_symbol(
    base: &Path,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
) -> Option<PathBuf> {
    if let Some(leaf) = symbol {
        if let Some(submodule_hit) = probe_module(&base.join(leaf), code_files) {
            return Some(submodule_hit);
        }
    }
    probe_module(base, code_files)
}

fn probe_module(base: &Path, code_files: &HashSet<PathBuf>) -> Option<PathBuf> {
    if base.as_os_str().is_empty() {
        return None;
    }
    let package_file = base.join("__init__.py");
    if code_files.contains(&package_file) {
        return Some(package_file);
    }
    let module_file = append_extension(base, "py");
    if code_files.contains(&module_file) {
        return Some(module_file);
    }
    None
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
            is_default_import: false,
            inline_mod_depth: 0,
        }
    }

    fn path_set(entries: &[&str]) -> HashSet<PathBuf> {
        entries.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn resolves_src_layout_relative_and_absolute_imports() {
        let code_files = path_set(&[
            "escape.py",
            "src/mypkg/__init__.py",
            "src/mypkg/auth.py",
            "src/mypkg/sub/__init__.py",
            "src/mypkg/sub/worker.py",
            "tests/test_auth.py",
        ]);
        let empty = HashSet::new();
        let python_src_projects = path_set(&[""]);
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &empty,
            python_project_roots: &empty,
            python_src_projects: &python_src_projects,
        };
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/app.py"),
                &sample_import(".", Some("auth")),
                &layout
            ),
            Some(PathBuf::from("src/mypkg/auth.py"))
        );
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/sub/worker.py"),
                &sample_import("..", Some("auth")),
                &layout
            ),
            Some(PathBuf::from("src/mypkg/auth.py"))
        );
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/app.py"),
                &sample_import("...", Some("escape")),
                &layout
            ),
            None
        );
        assert_eq!(
            resolve_import(
                Path::new("tests/test_auth.py"),
                &sample_import("mypkg.auth", Some("login")),
                &layout
            ),
            Some(PathBuf::from("src/mypkg/auth.py"))
        );
        assert_eq!(
            resolve_import(
                Path::new("tests/test_auth.py"),
                &sample_import("dotenv", Some("load")),
                &layout
            ),
            None
        );
    }

    #[test]
    fn prefers_submodules_and_packages_over_fallback_modules() {
        let code_files = path_set(&[
            "src/pkg.py",
            "src/pkg/__init__.py",
            "src/mypkg/__init__.py",
            "src/mypkg/auth.py",
            "src/mypkg/sub/__init__.py",
        ]);
        let empty = HashSet::new();
        let python_src_projects = path_set(&[""]);
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &empty,
            python_project_roots: &empty,
            python_src_projects: &python_src_projects,
        };
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/app.py"),
                &sample_import("mypkg", Some("sub")),
                &layout
            ),
            Some(PathBuf::from("src/mypkg/sub/__init__.py"))
        );
        assert_eq!(
            resolve_import(
                Path::new("tests/test_auth.py"),
                &sample_import("mypkg", Some("auth")),
                &layout
            ),
            Some(PathBuf::from("src/mypkg/auth.py"))
        );
        assert_eq!(
            resolve_import(
                Path::new("tests/test_auth.py"),
                &sample_import("pkg", None),
                &layout
            ),
            Some(PathBuf::from("src/pkg/__init__.py"))
        );
        assert_eq!(
            resolve_import(
                Path::new("src/mypkg/sub/worker.py"),
                &sample_import("mypkg", Some("missing")),
                &layout
            ),
            Some(PathBuf::from("src/mypkg/__init__.py"))
        );
    }
}
