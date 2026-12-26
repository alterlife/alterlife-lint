use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::parsers::{path_extension, ParserKind, PARSER_EXTENSIONS};

use super::append_extension;

pub(super) fn resolve_import(
    caller_relative: &Path,
    raw_module: &str,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let normalized = raw_module.replace('\\', "/");
    if !is_relative_specifier(&normalized) {
        return Vec::new();
    }
    let module = normalized.split(['?', '#']).next().unwrap_or(&normalized);
    let is_directory_only = is_directory_specifier(module);
    let caller_dir = caller_relative.parent().unwrap_or_else(|| Path::new(""));
    let Some(base) = normalize_join(caller_dir, module) else {
        return Vec::new();
    };
    if is_directory_only {
        return probe_index(&base, code_files);
    }
    if code_files.contains(&base) {
        return vec![base];
    }
    let extension = path_extension(&base);
    if !extension.is_empty() {
        let alias_stem = base.with_extension("");
        return probe_first_extension(
            &alias_stem,
            js_alias_target_extensions(&extension).iter().copied(),
            code_files,
        );
    }
    let file_hit = probe_first_extension(&base, ecmascript_extensions(), code_files);
    if !file_hit.is_empty() {
        return file_hit;
    }
    probe_index(&base, code_files)
}

fn ecmascript_extensions() -> impl Iterator<Item = &'static str> {
    PARSER_EXTENSIONS.iter().filter_map(|&(extension, kind)| {
        matches!(
            kind,
            ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript
        )
        .then_some(extension)
    })
}

fn js_alias_target_extensions(extension: &str) -> &'static [&'static str] {
    match extension {
        "js" => &["ts", "tsx"],
        "jsx" => &["tsx"],
        "mjs" => &["mts"],
        "cjs" => &["cts"],
        _ => &[],
    }
}

fn is_relative_specifier(module: &str) -> bool {
    module == "." || module == ".." || module.starts_with("./") || module.starts_with("../")
}

fn is_directory_specifier(module: &str) -> bool {
    module == "."
        || module == ".."
        || module.ends_with('/')
        || module.ends_with("/.")
        || module.ends_with("/..")
}

fn probe_first_extension<'a>(
    base: &Path,
    extensions: impl Iterator<Item = &'a str>,
    code_files: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    for extension in extensions {
        let candidate = append_extension(base, extension);
        if code_files.contains(&candidate) {
            return vec![candidate];
        }
    }
    Vec::new()
}

fn probe_index(base: &Path, code_files: &HashSet<PathBuf>) -> Vec<PathBuf> {
    for extension in ecmascript_extensions() {
        let candidate = base.join(format!("index.{extension}"));
        if code_files.contains(&candidate) {
            return vec![candidate];
        }
    }
    Vec::new()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn path_set(entries: &[&str]) -> HashSet<PathBuf> {
        entries.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn resolves_directory_specifiers_queries_and_markup_imports() {
        let code_files = path_set(&[
            "src/app.ts",
            "src/app/index.tsx",
            "src/app/page.ts",
            "src/utils.ts",
            "components/Modal.svelte",
            "pages/home.astro",
        ]);
        let caller = Path::new("src/app/page.ts");
        assert_eq!(
            resolve_import(caller, ".", &code_files),
            vec![PathBuf::from("src/app/index.tsx")]
        );
        assert_eq!(
            resolve_import(caller, "../app/", &code_files),
            vec![PathBuf::from("src/app/index.tsx")]
        );
        assert_eq!(
            resolve_import(caller, "../utils?raw", &code_files),
            vec![PathBuf::from("src/utils.ts")]
        );
        assert_eq!(
            resolve_import(
                Path::new("pages/home.astro"),
                "../components/Modal.svelte",
                &code_files
            ),
            vec![PathBuf::from("components/Modal.svelte")]
        );
    }

    #[test]
    fn maps_js_aliases_strictly_and_skips_external_or_missing_targets() {
        let code_files = path_set(&[
            "src/kit.ts",
            "src/kit.js",
            "src/mod.mts",
            "src/mod.cts",
            "src/only_mts.mts",
            "src/widget.tsx",
        ]);
        let caller = Path::new("src/app/page.ts");
        assert_eq!(
            resolve_import(caller, "../kit.js", &code_files),
            vec![PathBuf::from("src/kit.js")]
        );
        assert_eq!(
            resolve_import(caller, "../mod.mjs", &code_files),
            vec![PathBuf::from("src/mod.mts")]
        );
        assert_eq!(
            resolve_import(caller, "../mod.cjs", &code_files),
            vec![PathBuf::from("src/mod.cts")]
        );
        assert!(resolve_import(caller, "../only_mts.cjs", &code_files).is_empty());
        assert!(resolve_import(caller, "../widget.ts", &code_files).is_empty());
        assert_eq!(
            resolve_import(caller, "../widget.jsx", &code_files),
            vec![PathBuf::from("src/widget.tsx")]
        );
        assert!(resolve_import(caller, "react", &code_files).is_empty());
        assert!(resolve_import(caller, "../../../escape", &code_files).is_empty());
    }
}
