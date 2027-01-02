use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::parsers::symbol_sink::ImportEntry;

use super::{append_extension, climb_directories, find_nearest_root, WorkspaceLayout};

const ROOT_ENTRY_FILES: &[&str] = &["lib.rs", "main.rs"];
const STANDALONE_TARGET_DIRS: &[&str] = &["tests", "benches", "examples"];

struct RustTargetContext {
    crate_root: PathBuf,
    module_dir: PathBuf,
    is_crate_root_file: bool,
    is_standalone_subdir: bool,
}

#[derive(Clone, Copy)]
enum AnchorFallback {
    None,
    Module,
    CrateRoot,
    CrateRootOrHelperMod,
}

pub(super) fn resolve_import(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    layout: &WorkspaceLayout<'_>,
) -> Option<PathBuf> {
    let module = import_entry.module.as_str();
    let symbol = import_entry
        .symbol
        .as_deref()
        .filter(|name| !matches!(*name, "" | "*" | "self"));
    let target_context = resolve_target_context(caller_relative, layout.rust_crate_roots);
    let (head, remainder) = module.split_once("::").unwrap_or((module, ""));
    match head {
        "crate" => {
            let fallback = if target_context.is_crate_root_file {
                AnchorFallback::None
            } else {
                AnchorFallback::CrateRoot
            };
            probe_path(
                &target_context.crate_root,
                remainder,
                symbol,
                layout.code_files,
                fallback,
            )
        }
        "self" => (import_entry.inline_mod_depth == 0)
            .then(|| {
                probe_path(
                    &target_context.module_dir,
                    remainder,
                    symbol,
                    layout.code_files,
                    AnchorFallback::None,
                )
            })
            .flatten(),
        "super" => resolve_super_import(&target_context, import_entry, symbol, layout.code_files),
        _ if is_top_level_mod_decl(import_entry) => {
            probe_module(&target_context.module_dir.join(module), layout.code_files)
        }
        _ => None,
    }
}

fn is_top_level_mod_decl(import_entry: &ImportEntry) -> bool {
    import_entry.is_mod_decl
        && import_entry.inline_mod_depth == 0
        && !import_entry.module.is_empty()
}

fn resolve_super_import(
    target_context: &RustTargetContext,
    import_entry: &ImportEntry,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
) -> Option<PathBuf> {
    let mut segments = import_entry.module.split("::").peekable();
    let mut super_count = 0usize;
    while segments.peek() == Some(&"super") {
        segments.next();
        super_count += 1;
    }
    if super_count < import_entry.inline_mod_depth {
        return None;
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
    let anchor = climb_directories(Some(&target_context.module_dir), file_climbs)?;
    if !anchor.starts_with(&target_context.crate_root) {
        return None;
    }
    let fallback = if anchor != target_context.crate_root {
        AnchorFallback::Module
    } else if target_context.is_standalone_subdir {
        AnchorFallback::CrateRootOrHelperMod
    } else {
        AnchorFallback::CrateRoot
    };
    probe_segments(&anchor, &rest, symbol, code_files, fallback)
}

fn probe_path(
    base: &Path,
    remainder: &str,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
    fallback: AnchorFallback,
) -> Option<PathBuf> {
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
) -> Option<PathBuf> {
    let mut full_segments: Vec<&str> = segments.to_vec();
    if let Some(leaf) = symbol {
        full_segments.push(leaf);
    }
    for length in (1..=full_segments.len()).rev() {
        let mut candidate = base.to_path_buf();
        for segment in &full_segments[..length] {
            candidate.push(segment);
        }
        if let Some(hit) = probe_module(&candidate, code_files) {
            return Some(hit);
        }
    }
    if full_segments.len() <= 1 {
        return probe_anchor(base, code_files, fallback);
    }
    None
}

fn probe_anchor(
    base: &Path,
    code_files: &HashSet<PathBuf>,
    fallback: AnchorFallback,
) -> Option<PathBuf> {
    match fallback {
        AnchorFallback::None => None,
        AnchorFallback::Module => probe_module(base, code_files),
        AnchorFallback::CrateRoot => probe_root_entry(base, code_files),
        AnchorFallback::CrateRootOrHelperMod => probe_root_entry(base, code_files).or_else(|| {
            let mod_file = base.join("mod.rs");
            code_files.contains(&mod_file).then_some(mod_file)
        }),
    }
}

fn probe_root_entry(base: &Path, code_files: &HashSet<PathBuf>) -> Option<PathBuf> {
    for entry_file in ROOT_ENTRY_FILES {
        let candidate = base.join(entry_file);
        if code_files.contains(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn probe_module(base: &Path, code_files: &HashSet<PathBuf>) -> Option<PathBuf> {
    let module_file = append_extension(base, "rs");
    if code_files.contains(&module_file) {
        return Some(module_file);
    }
    let mod_file = base.join("mod.rs");
    if code_files.contains(&mod_file) {
        return Some(mod_file);
    }
    None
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
    if let Some(root) = find_nearest_root(caller_relative, crate_roots) {
        let relative_path = caller_relative
            .strip_prefix(&root)
            .unwrap_or(caller_relative);
        return cargo_target_context(&root, relative_path, parent, stem);
    }
    let crate_root = find_src_ancestor(caller_relative).unwrap_or_default();
    let is_crate_root_file = parent == crate_root.as_path() && matches!(stem, "lib" | "main");
    RustTargetContext {
        crate_root,
        module_dir: standard_module_dir(parent, stem),
        is_crate_root_file,
        is_standalone_subdir: false,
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
            is_crate_root_file: parts.len() == 2 && matches!(stem, "lib" | "main"),
            is_standalone_subdir: false,
        };
    }
    if parts
        .first()
        .is_some_and(|directory| STANDALONE_TARGET_DIRS.contains(directory))
    {
        return standalone_target_context(package_root, &parts, parent, stem);
    }
    if parts == ["build.rs"] {
        return RustTargetContext {
            crate_root: parent.to_path_buf(),
            module_dir: parent.to_path_buf(),
            is_crate_root_file: true,
            is_standalone_subdir: false,
        };
    }
    RustTargetContext {
        crate_root: parent.to_path_buf(),
        module_dir: standard_module_dir(parent, stem),
        is_crate_root_file: false,
        is_standalone_subdir: false,
    }
}

fn standalone_target_context(
    package_root: &Path,
    parts: &[&str],
    parent: &Path,
    stem: &str,
) -> RustTargetContext {
    if parts.len() >= 4 {
        return RustTargetContext {
            crate_root: package_root.join(parts[0]).join(parts[1]),
            module_dir: standard_module_dir(parent, stem),
            is_crate_root_file: false,
            is_standalone_subdir: true,
        };
    }
    if parts.len() == 2 {
        return RustTargetContext {
            crate_root: parent.to_path_buf(),
            module_dir: parent.to_path_buf(),
            is_crate_root_file: true,
            is_standalone_subdir: false,
        };
    }
    RustTargetContext {
        crate_root: parent.to_path_buf(),
        module_dir: standard_module_dir(parent, stem),
        is_crate_root_file: stem == "main",
        is_standalone_subdir: stem != "main",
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
            is_crate_root_file: parts.len() == 4 && stem == "main",
            is_standalone_subdir: false,
        };
    }
    RustTargetContext {
        crate_root: parent.to_path_buf(),
        module_dir: parent.to_path_buf(),
        is_crate_root_file: true,
        is_standalone_subdir: false,
    }
}

fn standard_module_dir(parent: &Path, stem: &str) -> PathBuf {
    if matches!(stem, "mod" | "main" | "lib") {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    }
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
            is_default_import: false,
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

    fn resolve_in_crate(
        files: &[&str],
        caller: &str,
        import_entry: &ImportEntry,
    ) -> Option<PathBuf> {
        let code_files = path_set(files);
        let crate_roots = path_set(&[""]);
        let empty = HashSet::new();
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &crate_roots,
            python_project_roots: &empty,
            python_src_projects: &empty,
        };
        resolve_import(Path::new(caller), import_entry, &layout)
    }

    #[test]
    fn resolves_anchors_bounds_and_mod_declarations() {
        let files = &[
            "build.rs",
            "src/lib.rs",
            "src/config.rs",
            "src/log.rs",
            "src/auth/mod.rs",
            "src/auth/token.rs",
        ];
        let cases = [
            (
                "src/auth/token.rs",
                sample_import("super", Some("verify")),
                Some("src/auth/mod.rs"),
            ),
            (
                "src/auth/token.rs",
                sample_import("crate", Some("Profile")),
                Some("src/lib.rs"),
            ),
            ("src/lib.rs", sample_import("super", Some("build")), None),
            ("src/lib.rs", sample_import("log", None), None),
            ("src/lib.rs", mod_decl("config"), Some("src/config.rs")),
        ];
        for (caller, entry, expected) in cases {
            assert_eq!(
                resolve_in_crate(files, caller, &entry),
                expected.map(PathBuf::from)
            );
        }
    }

    #[test]
    fn ignores_inline_mod_super_self_and_mod_declarations() {
        let files = &["src/lib.rs", "src/config.rs", "src/auth/token.rs"];
        let nested_mod = ImportEntry {
            inline_mod_depth: 1,
            ..mod_decl("config")
        };
        assert_eq!(
            resolve_in_crate(files, "src/auth/token.rs", &nested_import("super", None, 1)),
            None
        );
        assert_eq!(
            resolve_in_crate(
                files,
                "src/lib.rs",
                &nested_import("self::config", Some("mock"), 1)
            ),
            None
        );
        assert_eq!(resolve_in_crate(files, "src/lib.rs", &nested_mod), None);
    }

    #[test]
    fn isolates_cargo_binary_and_integration_test_crate_roots() {
        let files = &[
            "src/auth/mod.rs",
            "src/bin/cli/main.rs",
            "src/bin/cli/args.rs",
            "tests/integration.rs",
            "tests/common/mod.rs",
            "tests/common/sub.rs",
            "tests/common/sub/leaf.rs",
            "tests/suite/main.rs",
            "tests/suite/helpers.rs",
            "tests/suite/sub/leaf.rs",
        ];
        let cases = [
            (
                "src/bin/cli/main.rs",
                sample_import("crate", Some("args")),
                Some("src/bin/cli/args.rs"),
            ),
            (
                "tests/integration.rs",
                sample_import("crate::auth", Some("login")),
                None,
            ),
            (
                "tests/integration.rs",
                mod_decl("common"),
                Some("tests/common/mod.rs"),
            ),
            (
                "tests/common/sub.rs",
                sample_import("super", Some("setup")),
                Some("tests/common/mod.rs"),
            ),
            (
                "tests/common/sub/leaf.rs",
                sample_import("super::super", Some("setup")),
                Some("tests/common/mod.rs"),
            ),
            (
                "tests/suite/sub/leaf.rs",
                sample_import("crate::helpers", Some("setup")),
                Some("tests/suite/helpers.rs"),
            ),
            (
                "tests/suite/sub/leaf.rs",
                sample_import("super::super::helpers", Some("setup")),
                Some("tests/suite/helpers.rs"),
            ),
        ];
        for (caller, entry, expected) in cases {
            assert_eq!(
                resolve_in_crate(files, caller, &entry),
                expected.map(PathBuf::from)
            );
        }
    }

    #[test]
    fn does_not_fall_back_from_crate_root_callers_to_sibling_entry_files() {
        let files = &[
            "src/lib.rs",
            "src/main.rs",
            "tests/integration.rs",
            "tests/lib.rs",
        ];
        assert_eq!(
            resolve_in_crate(files, "src/main.rs", &sample_import("crate", Some("local"))),
            None
        );
        assert_eq!(
            resolve_in_crate(files, "src/main.rs", &nested_import("crate", Some("*"), 1)),
            None
        );
        assert_eq!(
            resolve_in_crate(
                files,
                "tests/integration.rs",
                &sample_import("crate", Some("local"))
            ),
            None
        );
    }
}
