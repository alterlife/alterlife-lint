use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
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

const BINARY_SNIFF_BYTES: usize = 8192;

pub fn compile_glob_set(patterns: &[String]) -> io::Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let normalized = pattern.trim_start_matches("./");
        let glob = GlobBuilder::new(normalized)
            .literal_separator(true)
            .build()
            .map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Invalid glob pattern '{pattern}': {error}"),
                )
            })?;
        builder.add(glob);
    }
    builder
        .build()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub fn normalize_match_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("./").unwrap_or(&raw).to_string()
}

pub fn collect_target_files(
    paths: &[PathBuf],
    exclude_set: &GlobSet,
    base_dir: Option<&Path>,
) -> io::Result<Vec<PathBuf>> {
    let mut collected = Vec::new();
    for path in paths {
        collect_from_root(path, exclude_set, base_dir, &mut collected)?;
    }
    collected.sort();
    collected.dedup();
    Ok(collected)
}

pub fn read_utf8_if_text(path: &Path) -> io::Result<Option<String>> {
    let mut file = fs::File::open(path)?;
    let mut prefix = [0u8; BINARY_SNIFF_BYTES];
    let read_len = file.read(&mut prefix)?;
    if prefix[..read_len].contains(&0) {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(read_len);
    bytes.extend_from_slice(&prefix[..read_len]);
    file.read_to_end(&mut bytes)?;
    if bytes.contains(&0) {
        return Ok(None);
    }
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Some(text)),
        Err(_) => Ok(None),
    }
}

fn collect_from_root(
    path: &Path,
    exclude_set: &GlobSet,
    base_dir: Option<&Path>,
    collected: &mut Vec<PathBuf>,
) -> io::Result<()> {
    if !path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Path does not exist: {}", path.display()),
        ));
    }
    if path.is_file() {
        if !matches_glob_set_in_base(exclude_set, path, base_dir) {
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
        if entry_path.is_file() && !matches_glob_set_in_base(exclude_set, entry_path, base_dir) {
            collected.push(entry_path.to_path_buf());
        }
    }
    Ok(())
}

fn is_ignored_dir(entry: &ignore::DirEntry) -> bool {
    let is_dir = entry
        .file_type()
        .is_some_and(|file_type| file_type.is_dir());
    let name = entry.file_name().to_str().unwrap_or("");
    is_dir && HARD_IGNORED_DIRS.contains(&name)
}

pub fn normalize_match_key(path: &Path, base_dir: Option<&Path>) -> String {
    if let Some(root) = base_dir {
        if let Ok(relative) = path.strip_prefix(root) {
            return normalize_match_path(relative);
        }
        if let Ok(canonical) = fs::canonicalize(path) {
            if let Ok(relative) = canonical.strip_prefix(root) {
                return normalize_match_path(relative);
            }
        }
    }
    normalize_match_path(path)
}

pub fn matches_glob_set_in_base(glob_set: &GlobSet, path: &Path, base_dir: Option<&Path>) -> bool {
    let key = normalize_match_key(path, base_dir);
    glob_set.is_match(&key)
}

#[cfg(test)]
fn matches_glob_set(glob_set: &GlobSet, path: &Path) -> bool {
    let normalized = normalize_match_path(path);
    glob_set.is_match(&normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_globset_patterns_and_rejects_invalid_globs() {
        let set = compile_glob_set(&[
            "**/generated/**".to_string(),
            "**/test_*".to_string(),
            "ignored/*.rs".to_string(),
            "file_?.py".to_string(),
        ])
        .unwrap();
        assert!(matches_glob_set(
            &set,
            Path::new("apps/web/generated/schema.ts")
        ));
        assert!(matches_glob_set(&set, Path::new("./ignored/skip.rs")));
        assert!(!matches_glob_set(&set, Path::new("ignored/nested/skip.rs")));
        assert!(matches_glob_set(&set, Path::new("tests/test_app.py")));
        assert!(!matches_glob_set(
            &set,
            Path::new("src/test_helpers/config.rs")
        ));
        assert!(matches_glob_set(&set, Path::new("file_a.py")));
        assert!(!matches_glob_set(&set, Path::new("file_ab.py")));

        let invalid = compile_glob_set(&["[unclosed".to_string()]).unwrap_err();
        assert_eq!(invalid.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn prunes_hard_ignored_dirs_skips_binary_files_and_errors_on_missing_path() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-file-discovery");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("node_modules/pkg")).unwrap();

        let kept = base.join("src/main.rs");
        let binary_path = base.join("src/blob.bin");
        fs::write(&kept, "fn main() {}\n").unwrap();
        fs::write(&binary_path, b"\x00\xff\xfe").unwrap();
        fs::write(base.join("node_modules/pkg/index.js"), "console.log(1);\n").unwrap();

        let empty_set = GlobSet::empty();
        let files = collect_target_files(&[base.clone(), kept.clone()], &empty_set, None).unwrap();
        assert_eq!(files, vec![binary_path.clone(), kept.clone()]);
        assert!(read_utf8_if_text(&binary_path).unwrap().is_none());
        assert!(read_utf8_if_text(&kept).unwrap().is_some());

        let missing_error =
            collect_target_files(&[base.join("missing.rs")], &empty_set, None).unwrap_err();
        assert_eq!(missing_error.kind(), io::ErrorKind::NotFound);

        let _ = fs::remove_dir_all(&base);
    }
}
