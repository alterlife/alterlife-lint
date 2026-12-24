use std::io;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

const HARD_IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    ".astro",
    "coverage",
    "__pycache__",
    "venv",
    ".venv",
    ".pytest_cache",
];

pub fn collect_target_files(
    paths: &[PathBuf],
    exclude_globs: &[String],
) -> io::Result<Vec<PathBuf>> {
    let mut collected = Vec::new();
    for path in paths {
        collect_from_root(path, exclude_globs, &mut collected)?;
    }
    collected.sort();
    collected.dedup();
    Ok(collected)
}

fn collect_from_root(
    path: &Path,
    exclude_globs: &[String],
    collected: &mut Vec<PathBuf>,
) -> io::Result<()> {
    if !path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Path does not exist: {}", path.display()),
        ));
    }
    if path.is_file() {
        if !matches_any_exclude(path, exclude_globs) {
            collected.push(path.to_path_buf());
        }
        return Ok(());
    }
    let mut builder = WalkBuilder::new(path);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true);
    let walker = builder.filter_entry(|entry| !is_ignored_dir(entry)).build();

    for entry_outcome in walker {
        let entry = entry_outcome.map_err(io::Error::other)?;
        let entry_path = entry.path();
        if entry_path.is_file() && !matches_any_exclude(entry_path, exclude_globs) {
            collected.push(entry_path.to_path_buf());
        }
    }
    Ok(())
}

fn is_ignored_dir(entry: &ignore::DirEntry) -> bool {
    let is_dir = entry.file_type().is_some_and(|ft| ft.is_dir());
    let name = entry.file_name().to_str().unwrap_or("");
    is_dir && HARD_IGNORED_DIRS.contains(&name)
}

fn matches_any_exclude(path: &Path, exclude_globs: &[String]) -> bool {
    let normalized = path.to_string_lossy().replace('\\', "/");
    exclude_globs
        .iter()
        .any(|pattern| is_glob_match(pattern, &normalized))
}

fn is_glob_match(pattern: &str, text: &str) -> bool {
    let pat_parts: Vec<&str> = pattern.trim_start_matches("./").split('/').collect();
    let text_parts: Vec<&str> = text.trim_start_matches("./").split('/').collect();
    (0..text_parts.len()).any(|start| is_segments_match(&pat_parts, &text_parts[start..]))
}

fn is_segments_match(pattern: &[&str], text: &[&str]) -> bool {
    if pattern.is_empty() && text.is_empty() {
        return true;
    }
    let Some((first_pattern, rest_pattern)) = pattern.split_first() else {
        return false;
    };
    if *first_pattern == "**" {
        return is_segments_match(rest_pattern, text)
            || (!text.is_empty() && is_segments_match(pattern, &text[1..]));
    }
    let Some((first_text, rest_text)) = text.split_first() else {
        return false;
    };
    is_segment_match(first_pattern.as_bytes(), first_text.as_bytes())
        && is_segments_match(rest_pattern, rest_text)
}

fn is_segment_match(pattern: &[u8], text: &[u8]) -> bool {
    let Some((first_pattern, rest_pattern)) = pattern.split_first() else {
        return text.is_empty();
    };
    if *first_pattern == b'*' {
        return is_star_match(rest_pattern, pattern, text);
    }
    let Some((first_text, rest_text)) = text.split_first() else {
        return false;
    };
    if *first_pattern != b'?' && first_pattern != first_text {
        return false;
    }
    is_segment_match(rest_pattern, rest_text)
}

fn is_star_match(rest_pat: &[u8], full_pat: &[u8], text: &[u8]) -> bool {
    if is_segment_match(rest_pat, text) {
        return true;
    }
    !text.is_empty() && is_segment_match(full_pat, &text[1..])
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn matches_glob_wildcards_double_star_and_single_char() {
        assert!(is_glob_match(
            "**/generated/**",
            "apps/web/generated/schema.ts"
        ));
        assert!(is_glob_match("ignored/*.rs", "./ignored/skip.rs"));
        assert!(is_glob_match("file_?.py", "src/file_a.py"));
        assert!(!is_glob_match("file_?.py", "src/file_ab.py"));
    }

    #[test]
    fn prunes_hard_ignored_dirs_dedups_and_errors_on_missing_path() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-walker");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("node_modules/pkg")).unwrap();

        let kept = base.join("src/main.rs");
        fs::write(&kept, "fn main() {}\n").unwrap();
        fs::write(base.join("node_modules/pkg/index.js"), "console.log(1);\n").unwrap();

        let files = collect_target_files(&[base.clone(), kept.clone()], &[]).unwrap();
        assert_eq!(files, vec![kept]);

        let missing_error = collect_target_files(&[base.join("missing.rs")], &[]).unwrap_err();
        assert_eq!(missing_error.kind(), io::ErrorKind::NotFound);

        let _ = fs::remove_dir_all(&base);
    }
}
