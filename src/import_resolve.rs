use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::parsers::path_extension;
use crate::parsers::symbol_sink::ImportEntry;

const JS_TS_EXTENSIONS: &[&str] = &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];
const JS_TO_TS_SOURCE_EXTENSIONS: &[&str] = &["js", "jsx", "mjs", "cjs"];

pub struct WorkspaceLayout<'a> {
    pub code_files: &'a HashSet<PathBuf>,
    pub rust_crate_roots: &'a HashSet<PathBuf>,
}

pub fn resolve_import_targets(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    layout: &WorkspaceLayout<'_>,
) -> Vec<PathBuf> {
    match path_extension(caller_relative).as_str() {
        "rs" => resolve_rust_import(caller_relative, import_entry, layout),
        "py" => resolve_python_import(caller_relative, import_entry, layout.code_files),
        "ts" | "mts" | "cts" | "tsx" | "js" | "mjs" | "cjs" | "jsx" | "astro" | "svelte" => {
            resolve_ecmascript_import(caller_relative, &import_entry.module, layout.code_files)
        }
        _ => Vec::new(),
    }
}

fn resolve_ecmascript_import(
    caller_relative: &Path,
    raw_module: &str,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let module = raw_module.replace('\\', "/");
    if !is_relative_ecmascript_specifier(&module) {
        return Vec::new();
    }
    let caller_dir = caller_relative.parent().unwrap_or_else(|| Path::new(""));
    let Some(base) = normalize_join(caller_dir, &module) else {
        return Vec::new();
    };
    let mut resolved = Vec::new();
    if code_files.contains(&base) {
        resolved.push(base);
        return resolved;
    }
    let probe_stem = strip_js_alias_extension(&base);
    for extension in JS_TS_EXTENSIONS {
        let candidate = append_extension(&probe_stem, extension);
        if code_files.contains(&candidate) {
            push_unique(&mut resolved, candidate);
        }
    }
    if !resolved.is_empty() {
        return resolved;
    }
    for extension in JS_TS_EXTENSIONS {
        let index_candidate = base.join(format!("index.{extension}"));
        if code_files.contains(&index_candidate) {
            push_unique(&mut resolved, index_candidate);
        }
    }
    resolved
}

fn is_relative_ecmascript_specifier(module: &str) -> bool {
    module == "." || module == ".." || module.starts_with("./") || module.starts_with("../")
}

fn strip_js_alias_extension(base: &Path) -> PathBuf {
    let extension = path_extension(base);
    if JS_TO_TS_SOURCE_EXTENSIONS.contains(&extension.as_str()) {
        return base.with_extension("");
    }
    base.to_path_buf()
}

fn append_extension(base: &Path, extension: &str) -> PathBuf {
    let mut path_text = base.as_os_str().to_os_string();
    path_text.push(".");
    path_text.push(extension);
    PathBuf::from(path_text)
}

fn resolve_python_import(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let module = import_entry.module.as_str();
    let dot_count = module.bytes().take_while(|&byte| byte == b'.').count();
    let base = if dot_count > 0 {
        let Some(anchor) = climb_directories(caller_relative.parent(), dot_count - 1) else {
            return Vec::new();
        };
        join_dotted_segments(&anchor, &module[dot_count..])
    } else {
        join_dotted_segments(Path::new(""), module)
    };
    let mut resolved = Vec::new();
    if let Some(symbol) = import_entry
        .symbol
        .as_deref()
        .filter(|name| !name.is_empty() && *name != "*")
    {
        probe_python_module(&base.join(symbol), code_files, &mut resolved);
    }
    probe_python_module(&base, code_files, &mut resolved);
    resolved
}

fn probe_python_module(base: &Path, code_files: &HashSet<PathBuf>, resolved: &mut Vec<PathBuf>) {
    if base.as_os_str().is_empty() {
        return;
    }
    let module_file = append_extension(base, "py");
    if code_files.contains(&module_file) {
        push_unique(resolved, module_file);
    }
    let package_file = base.join("__init__.py");
    if code_files.contains(&package_file) {
        push_unique(resolved, package_file);
    }
}

fn join_dotted_segments(base: &Path, dotted: &str) -> PathBuf {
    let mut current = base.to_path_buf();
    for segment in dotted.split('.').filter(|part| !part.is_empty()) {
        current.push(segment);
    }
    current
}

fn climb_directories(start: Option<&Path>, levels: usize) -> Option<PathBuf> {
    let mut current = start.unwrap_or_else(|| Path::new("")).to_path_buf();
    for _ in 0..levels {
        if current.as_os_str().is_empty() {
            return None;
        }
        current.pop();
    }
    Some(current)
}

fn resolve_rust_import(
    caller_relative: &Path,
    import_entry: &ImportEntry,
    layout: &WorkspaceLayout<'_>,
) -> Vec<PathBuf> {
    let module = import_entry.module.as_str();
    let symbol = import_entry
        .symbol
        .as_deref()
        .filter(|name| !matches!(*name, "" | "*" | "self"));
    if module == "crate" || module.starts_with("crate::") {
        let base = find_rust_crate_src(caller_relative, layout.rust_crate_roots);
        let remainder = module.strip_prefix("crate").unwrap_or("");
        return probe_rust_path(&base, remainder, symbol, layout.code_files);
    }
    if module == "self" || module.starts_with("self::") {
        let base = rust_module_dir(caller_relative);
        let remainder = module.strip_prefix("self").unwrap_or("");
        return probe_rust_path(&base, remainder, symbol, layout.code_files);
    }
    if module == "super" || module.starts_with("super::") {
        return resolve_rust_super_import(caller_relative, module, symbol, layout.code_files);
    }
    if import_entry.symbol.is_none() && !module.contains("::") && !module.is_empty() {
        let base = rust_module_dir(caller_relative);
        let mut resolved = Vec::new();
        probe_rust_module(&base.join(module), layout.code_files, &mut resolved);
        return resolved;
    }
    Vec::new()
}

fn resolve_rust_super_import(
    caller_relative: &Path,
    module: &str,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let mut segments = module.split("::").peekable();
    let mut super_count = 0;
    while segments.peek() == Some(&"super") {
        segments.next();
        super_count += 1;
    }
    let module_dir = rust_module_dir(caller_relative);
    let Some(anchor) = climb_directories(Some(&module_dir), super_count) else {
        return Vec::new();
    };
    let rest: Vec<&str> = segments.collect();
    probe_rust_segments(&anchor, &rest, symbol, code_files)
}

fn probe_rust_path(
    base: &Path,
    remainder: &str,
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let segments: Vec<&str> = remainder
        .trim_start_matches("::")
        .split("::")
        .filter(|segment| !segment.is_empty())
        .collect();
    probe_rust_segments(base, &segments, symbol, code_files)
}

fn probe_rust_segments(
    base: &Path,
    segments: &[&str],
    symbol: Option<&str>,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let mut full_segments: Vec<&str> = segments.to_vec();
    if let Some(leaf) = symbol {
        full_segments.push(leaf);
    }
    let mut resolved = Vec::new();
    for length in (1..=full_segments.len()).rev() {
        let mut candidate = base.to_path_buf();
        for segment in &full_segments[..length] {
            candidate.push(segment);
        }
        probe_rust_module(&candidate, code_files, &mut resolved);
        if !resolved.is_empty() {
            return resolved;
        }
    }
    resolved
}

fn probe_rust_module(base: &Path, code_files: &HashSet<PathBuf>, resolved: &mut Vec<PathBuf>) {
    let module_file = append_extension(base, "rs");
    if code_files.contains(&module_file) {
        push_unique(resolved, module_file);
    }
    let mod_file = base.join("mod.rs");
    if code_files.contains(&mod_file) {
        push_unique(resolved, mod_file);
    }
}

fn rust_module_dir(caller_relative: &Path) -> PathBuf {
    let parent = caller_relative.parent().unwrap_or_else(|| Path::new(""));
    let stem = caller_relative
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if matches!(stem, "mod" | "main" | "lib") {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    }
}

fn find_rust_crate_src(caller_relative: &Path, crate_roots: &HashSet<PathBuf>) -> PathBuf {
    let mut ancestor = caller_relative.parent();
    while let Some(directory) = ancestor {
        if crate_roots.contains(directory) {
            return directory.join("src");
        }
        ancestor = directory.parent();
    }
    let mut fallback = caller_relative.parent();
    while let Some(directory) = fallback {
        if directory.file_name().and_then(|name| name.to_str()) == Some("src") {
            return directory.to_path_buf();
        }
        fallback = directory.parent();
    }
    PathBuf::new()
}

fn normalize_join(base: &Path, relative: &str) -> Option<PathBuf> {
    let mut parts: Vec<String> = base
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => name.to_str().map(str::to_string),
            _ => None,
        })
        .collect();
    for segment in relative.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other.to_string()),
        }
    }
    let mut normalized = PathBuf::new();
    for part in parts {
        normalized.push(part);
    }
    Some(normalized)
}

fn push_unique(target: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !target.contains(&candidate) {
        target.push(candidate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_import(module: &str, symbol: Option<&str>) -> ImportEntry {
        ImportEntry {
            module: module.to_string(),
            symbol: symbol.map(str::to_string),
            line: 1,
        }
    }

    fn path_set(entries: &[&str]) -> HashSet<PathBuf> {
        entries.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn resolves_ecmascript_relative_index_and_js_alias_imports_while_skipping_external() {
        let code_files = path_set(&[
            "src/kit.ts",
            "src/app/index.ts",
            "src/utils.ts",
            "components/Card.astro",
            "pages/home.astro",
            "src/app/page.ts",
        ]);
        let crate_roots = HashSet::new();
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &crate_roots,
        };

        assert_eq!(
            resolve_import_targets(
                Path::new("src/app/page.ts"),
                &sample_import("../kit.js", Some("calc")),
                &layout
            ),
            vec![PathBuf::from("src/kit.ts")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("src/app/page.ts"),
                &sample_import(".", Some("entry")),
                &layout
            ),
            vec![PathBuf::from("src/app/index.ts")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("pages/home.astro"),
                &sample_import("../components/Card.astro", None),
                &layout
            ),
            vec![PathBuf::from("components/Card.astro")]
        );
        assert!(resolve_import_targets(
            Path::new("src/app/page.ts"),
            &sample_import("react", Some("useState")),
            &layout
        )
        .is_empty());
        assert!(resolve_import_targets(
            Path::new("src/app/page.ts"),
            &sample_import("../../../outside", None),
            &layout
        )
        .is_empty());
    }

    #[test]
    fn resolves_python_relative_and_root_imports_while_skipping_external() {
        let code_files = path_set(&[
            "pkg/auth.py",
            "pkg/app.py",
            "pkg/sub/worker.py",
            "pkg/config.py",
            "config.py",
        ]);
        let crate_roots = HashSet::new();
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &crate_roots,
        };

        assert_eq!(
            resolve_import_targets(
                Path::new("pkg/app.py"),
                &sample_import(".", Some("auth")),
                &layout
            ),
            vec![PathBuf::from("pkg/auth.py")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("pkg/sub/worker.py"),
                &sample_import("..", Some("config")),
                &layout
            ),
            vec![PathBuf::from("pkg/config.py")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("pkg/app.py"),
                &sample_import(".auth", Some("login")),
                &layout
            ),
            vec![PathBuf::from("pkg/auth.py")]
        );
        assert!(resolve_import_targets(
            Path::new("pkg/app.py"),
            &sample_import("dotenv", Some("config")),
            &layout
        )
        .is_empty());
        assert!(resolve_import_targets(
            Path::new("pkg/app.py"),
            &sample_import("...", Some("escape")),
            &layout
        )
        .is_empty());
    }

    #[test]
    fn resolves_rust_crate_super_self_and_mod_imports_while_skipping_external() {
        let code_files = path_set(&[
            "src/main.rs",
            "src/config.rs",
            "src/app/config.rs",
            "src/io.rs",
            "src/auth/mod.rs",
            "src/auth/token.rs",
            "tests/integration.rs",
        ]);
        let crate_roots = path_set(&[""]);
        let layout = WorkspaceLayout {
            code_files: &code_files,
            rust_crate_roots: &crate_roots,
        };

        assert_eq!(
            resolve_import_targets(
                Path::new("src/main.rs"),
                &sample_import("crate::app::config", Some("load")),
                &layout
            ),
            vec![PathBuf::from("src/app/config.rs")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("src/main.rs"),
                &sample_import("crate", Some("config")),
                &layout
            ),
            vec![PathBuf::from("src/config.rs")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("src/auth/token.rs"),
                &sample_import("super::super::config", Some("base")),
                &layout
            ),
            vec![PathBuf::from("src/config.rs")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("src/auth/mod.rs"),
                &sample_import("self", Some("token")),
                &layout
            ),
            vec![PathBuf::from("src/auth/token.rs")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("src/main.rs"),
                &sample_import("config", None),
                &layout
            ),
            vec![PathBuf::from("src/config.rs")]
        );
        assert_eq!(
            resolve_import_targets(
                Path::new("tests/integration.rs"),
                &sample_import("crate::auth", Some("login")),
                &layout
            ),
            vec![PathBuf::from("src/auth/mod.rs")]
        );
        assert!(resolve_import_targets(
            Path::new("src/main.rs"),
            &sample_import("std::io", Some("Error")),
            &layout
        )
        .is_empty());
    }
}
