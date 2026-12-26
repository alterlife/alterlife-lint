use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::parsers::symbol_sink::ImportEntry;

use super::{append_extension, climb_directories, WorkspaceLayout};

const ROOT_ENTRY_FILES: &[&str] = &["lib.rs", "main.rs"];
const STANDALONE_TARGET_DIRS: &[&str] = &["tests", "benches", "examples"];

struct RustTargetContext {
    crate_root: PathBuf,
    module_dir: PathBuf,
}

#[derive(Clone, Copy)]
enum AnchorFallback {
    None,
    Module,
    CrateRoot,
}

pub(super) fn resolve_import(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    layout: &WorkspaceLayout<'_>,
) -> Vec<PathBuf> {
    let module = import_entry.module.as_str();
    let symbol = import_entry
        .symbol
        .as_deref()
        .filter(|name| !matches!(*name, "" | "*" | "self"));
    let target_context = resolve_target_context(caller_relative, layout.rust_crate_roots);
    if module == "crate" || module.starts_with("crate::") {
        let remainder = module.strip_prefix("crate").unwrap_or("");
        return probe_path(
            &target_context.crate_root,
            remainder,
            symbol,
            layout.code_files,
            AnchorFallback::CrateRoot,
        );
    }
    if module == "self" || module.starts_with("self::") {
        let remainder = module.strip_prefix("self").unwrap_or("");
        return probe_path(
            &target_context.module_dir,
            remainder,
            symbol,
            layout.code_files,
            AnchorFallback::None,
        );
    }
    if module == "super" || module.starts_with("super::") {
        return resolve_super_import(&target_context, import_entry, symbol, layout.code_files);
    }
    if import_entry.is_mod_decl && !module.is_empty() {
        return probe_module(&target_context.module_dir.join(module), layout.code_files);
    }
    Vec::new()
}

fn resolve_super_import(
    target_context: &RustTargetContext,
    import_entry: &ImportEntry,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let mut segments = import_entry.module.split("::").peekable();
    let mut super_count = 0usize;
    while segments.peek() == Some(&"super") {
        segments.next();
        super_count += 1;
    }
    if super_count < import_entry.inline_mod_depth {
        return Vec::new();
    }
    let rest: Vec<&str> = segments.collect();
    let file_climbs = super_count - import_entry.inline_mod_depth;
    if file_climbs == 0 {
        return probe_segments(
            &target_context.module_dir,
            &rest,
            symbol,
            code_files,
            AnchorFallback::None,
        );
    }
    let Some(anchor) = climb_directories(Some(&target_context.module_dir), file_climbs) else {
        return Vec::new();
    };
    if !anchor.starts_with(&target_context.crate_root) {
        return Vec::new();
    }
    let fallback = if anchor == target_context.crate_root {
        AnchorFallback::CrateRoot
    } else {
        AnchorFallback::Module
    };
    probe_segments(&anchor, &rest, symbol, code_files, fallback)
}

fn probe_path(
    base: &Path,
    remainder: &str,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
    fallback: AnchorFallback,
) -> Vec<PathBuf> {
    let segments: Vec<&str> = remainder
        .trim_start_matches("::")
        .split("::")
        .filter(|segment| !segment.is_empty())
        .collect();
    probe_segments(base, &segments, symbol, code_files, fallback)
}

fn probe_segments(
    base: &Path,
    segments: &[&str],
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
    fallback: AnchorFallback,
) -> Vec<PathBuf> {
    let mut full_segments: Vec<&str> = segments.to_vec();
    if let Some(leaf) = symbol {
        full_segments.push(leaf);
    }
    for length in (1..=full_segments.len()).rev() {
        let mut candidate = base.to_path_buf();
        for segment in &full_segments[..length] {
            candidate.push(segment);
        }
        let hit = probe_module(&candidate, code_files);
        if !hit.is_empty() {
            return hit;
        }
    }
    if full_segments.len() <= 1 {
        return probe_anchor(base, code_files, fallback);
    }
    Vec::new()
}

fn probe_anchor(
    base: &Path,
    code_files: &HashSet<PathBuf>,
    fallback: AnchorFallback,
) -> Vec<PathBuf> {
    match fallback {
        AnchorFallback::None => Vec::new(),
        AnchorFallback::Module => probe_module(base, code_files),
        AnchorFallback::CrateRoot => {
            for entry_file in ROOT_ENTRY_FILES {
                let candidate = base.join(entry_file);
                if code_files.contains(&candidate) {
                    return vec![candidate];
                }
            }
            Vec::new()
        }
    }
}

fn probe_module(base: &Path, code_files: &HashSet<PathBuf>) -> Vec<PathBuf> {
    let module_file = append_extension(base, "rs");
    if code_files.contains(&module_file) {
        return vec![module_file];
    }
    let mod_file = base.join("mod.rs");
    if code_files.contains(&mod_file) {
        return vec![mod_file];
    }
    Vec::new()
}

fn resolve_target_context(
    caller_relative: &Path,
    crate_roots: &HashSet<PathBuf>,
) -> RustTargetContext {
    let parent = caller_relative.parent().unwrap_or_else(|| Path::new(""));
    let stem = caller_relative
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if let Some(root) = find_nearest_package_root(caller_relative, crate_roots) {
        let relative_path = caller_relative
            .strip_prefix(&root)
            .unwrap_or(caller_relative);
        return cargo_target_context(&root, relative_path, parent, stem);
    }
    RustTargetContext {
        crate_root: find_src_ancestor(caller_relative).unwrap_or_default(),
        module_dir: standard_module_dir(parent, stem),
    }
}

fn cargo_target_context(
    package_root: &Path,
    relative_to_package: &Path,
    parent: &Path,
    stem: &str,
) -> RustTargetContext {
    let parts: Vec<&str> = relative_to_package
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect();
    if parts.first() == Some(&"src") && parts.get(1) == Some(&"bin") {
        return binary_target_context(package_root, &parts, parent, stem);
    }
    if parts.first() == Some(&"src") {
        return RustTargetContext {
            crate_root: package_root.join("src"),
            module_dir: standard_module_dir(parent, stem),
        };
    }
    let is_standalone = parts.len() == 2
        && parts
            .first()
            .is_some_and(|directory| STANDALONE_TARGET_DIRS.contains(directory))
        || parts == ["build.rs"];
    if is_standalone {
        return RustTargetContext {
            crate_root: parent.to_path_buf(),
            module_dir: parent.to_path_buf(),
        };
    }
    RustTargetContext {
        crate_root: parent.to_path_buf(),
        module_dir: standard_module_dir(parent, stem),
    }
}

fn binary_target_context(
    package_root: &Path,
    parts: &[&str],
    parent: &Path,
    stem: &str,
) -> RustTargetContext {
    if parts.len() >= 4 {
        return RustTargetContext {
            crate_root: package_root.join("src").join("bin").join(parts[2]),
            module_dir: standard_module_dir(parent, stem),
        };
    }
    RustTargetContext {
        crate_root: parent.to_path_buf(),
        module_dir: parent.to_path_buf(),
    }
}

fn standard_module_dir(parent: &Path, stem: &str) -> PathBuf {
    if matches!(stem, "mod" | "main" | "lib") {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    }
}

fn find_nearest_package_root(
    caller_relative: &Path,
    crate_roots: &HashSet<PathBuf>,
) -> Option<PathBuf> {
    let mut ancestor = caller_relative.parent();
    while let Some(directory) = ancestor {
        if crate_roots.contains(directory) {
            return Some(directory.to_path_buf());
        }
        ancestor = directory.parent();
    }
    None
}

fn find_src_ancestor(caller_relative: &Path) -> Option<PathBuf> {
    let mut ancestor = caller_relative.parent();
    while let Some(directory) = ancestor {
        if directory.file_name().and_then(|name| name.to_str()) == Some("src") {
            return Some(directory.to_path_buf());
        }
        ancestor = directory.parent();
    }
    None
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

    fn mod_decl(module: &str) -> ImportEntry {
        ImportEntry {
            is_mod_decl: true,
            ..sample_import(module, None)
        }
    }

    fn nested_import(module: &str, symbol: Option<&str>, depth: usize) -> ImportEntry {
        ImportEntry {
            inline_mod_depth: depth,
            ..sample_import(module, symbol)
        }
    }

    fn path_set(entries: &[&str]) -> HashSet<PathBuf> {
        entries.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn resolves_anchors_inline_mods_bounds_and_mod_declarations() {
        let code_files = path_set(&[
            "build.rs",
            "src/lib.rs",
            "src/config.rs",
            "src/log.rs",
            "src/auth/mod.rs",
            "src/auth/token.rs",
        ]);
        let crate_roots = path_set(&[""]);
        let empty = HashSet::new();
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &crate_roots,
            python_source_roots: &empty,
        };
        assert_eq!(
            resolve_import(
                Path::new("src/auth/token.rs"),
                &sample_import("super", Some("verify")),
                &layout
            ),
            vec![PathBuf::from("src/auth/mod.rs")]
        );
        assert_eq!(
            resolve_import(
                Path::new("src/auth/token.rs"),
                &sample_import("crate", Some("Profile")),
                &layout
            ),
            vec![PathBuf::from("src/lib.rs")]
        );
        assert!(resolve_import(
            Path::new("src/lib.rs"),
            &sample_import("super", Some("build")),
            &layout
        )
        .is_empty());
        assert!(resolve_import(
            Path::new("src/auth/token.rs"),
            &nested_import("super", None, 1),
            &layout
        )
        .is_empty());
        assert!(resolve_import(
            Path::new("src/lib.rs"),
            &sample_import("log", None),
            &layout
        )
        .is_empty());
        assert_eq!(
            resolve_import(Path::new("src/lib.rs"), &mod_decl("config"), &layout),
            vec![PathBuf::from("src/config.rs")]
        );
    }

    #[test]
    fn isolates_cargo_binary_and_integration_test_crate_roots() {
        let code_files = path_set(&[
            "src/auth/mod.rs",
            "src/bin/cli/main.rs",
            "src/bin/cli/args.rs",
            "tests/integration.rs",
            "tests/common/mod.rs",
        ]);
        let crate_roots = path_set(&[""]);
        let empty = HashSet::new();
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &crate_roots,
            python_source_roots: &empty,
        };
        assert_eq!(
            resolve_import(
                Path::new("src/bin/cli/main.rs"),
                &sample_import("crate", Some("args")),
                &layout
            ),
            vec![PathBuf::from("src/bin/cli/args.rs")]
        );
        assert!(resolve_import(
            Path::new("tests/integration.rs"),
            &sample_import("crate::auth", Some("login")),
            &layout
        )
        .is_empty());
        assert_eq!(
            resolve_import(
                Path::new("tests/integration.rs"),
                &mod_decl("common"),
                &layout
            ),
            vec![PathBuf::from("tests/common/mod.rs")]
        );
    }
}
