use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;
use serde::Serialize;

use crate::file_discovery::{
    collect_target_files, normalize_match_key, normalize_match_path, read_utf8_if_text,
};
use crate::parsers::markdown::{
    is_markdown_extension, parse_markdown, LineRefSpan, DEFAULT_LINE_REFS_SKIP_EXTENSIONS,
};
use crate::parsers::path_extension;
use crate::reference_graph::{
    canonicalize_root, collect_tracked_files, resolve_workspace_path, WorkspacePathResolution,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CitationCheckOutput {
    pub doc: String,
    pub line: usize,
    pub target: String,
    pub start_line: usize,
    pub end_line: Option<usize>,
    pub exists: bool,
    pub in_bounds: bool,
}

pub fn run_check_citations(root: &Path, paths: &[PathBuf]) -> io::Result<String> {
    let canonical_root = canonicalize_root(root)?;
    let resolved_inputs = resolve_input_paths(&canonical_root, paths)?;
    let markdown_files = collect_markdown_files(&resolved_inputs)?;
    if markdown_files.is_empty() {
        return Ok("[]".to_string());
    }
    let tracked_files = collect_tracked_files(&canonical_root, &GlobSet::empty())?;
    let mut line_count_cache: HashMap<PathBuf, Option<usize>> = HashMap::new();
    let mut outputs = Vec::new();
    for doc_path in &markdown_files {
        collect_doc_citations(
            doc_path,
            &canonical_root,
            &tracked_files,
            &mut line_count_cache,
            &mut outputs,
        )?;
    }
    outputs.sort_by(|left, right| {
        left.doc
            .cmp(&right.doc)
            .then_with(|| left.line.cmp(&right.line))
            .then_with(|| left.target.cmp(&right.target))
            .then_with(|| left.start_line.cmp(&right.start_line))
            .then_with(|| left.end_line.cmp(&right.end_line))
    });
    serde_json::to_string(&outputs).map_err(io::Error::other)
}

fn resolve_input_paths(canonical_root: &Path, paths: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let mut resolved = Vec::with_capacity(paths.len());
    for input in paths {
        let candidate = select_input_candidate(canonical_root, input);
        if !candidate.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Input path does not exist: {}", input.display()),
            ));
        }
        resolved.push(candidate);
    }
    Ok(resolved)
}

fn select_input_candidate(canonical_root: &Path, input: &Path) -> PathBuf {
    if input.is_absolute() {
        return input.to_path_buf();
    }
    let under_root = canonical_root.join(input);
    if under_root.exists() {
        return under_root;
    }
    input.to_path_buf()
}

fn collect_markdown_files(inputs: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let collected = collect_target_files(inputs, &GlobSet::empty(), None)?;
    let mut seen_canonical = HashSet::new();
    let mut markdown_files = Vec::new();
    for file_path in collected {
        let extension = path_extension(&file_path);
        if !is_markdown_extension(&extension) {
            continue;
        }
        let canonical = fs::canonicalize(&file_path)?;
        if seen_canonical.insert(canonical) {
            markdown_files.push(file_path);
        }
    }
    Ok(markdown_files)
}

fn collect_doc_citations(
    doc_path: &Path,
    canonical_root: &Path,
    tracked_files: &HashSet<PathBuf>,
    line_count_cache: &mut HashMap<PathBuf, Option<usize>>,
    outputs: &mut Vec<CitationCheckOutput>,
) -> io::Result<()> {
    let Some(source) = read_utf8_if_text(doc_path)? else {
        return Ok(());
    };
    let document = parse_markdown(&source);
    let doc_label = format_doc_path(doc_path, canonical_root);
    for line_ref in &document.line_refs {
        if is_skipped_extension(&line_ref.target) {
            continue;
        }
        let (exists, in_bounds) = check_line_ref(
            line_ref,
            doc_path,
            canonical_root,
            tracked_files,
            line_count_cache,
        );
        outputs.push(CitationCheckOutput {
            doc: doc_label.clone(),
            line: line_ref.line,
            target: line_ref.target.clone(),
            start_line: line_ref.start_line,
            end_line: line_ref.end_line,
            exists,
            in_bounds,
        });
    }
    Ok(())
}

fn format_doc_path(doc_path: &Path, canonical_root: &Path) -> String {
    let normalized = normalize_match_key(doc_path, Some(canonical_root));
    if normalized.is_empty() {
        normalize_match_path(doc_path)
    } else {
        normalized
    }
}

fn check_line_ref(
    line_ref: &LineRefSpan,
    doc_path: &Path,
    canonical_root: &Path,
    tracked_files: &HashSet<PathBuf>,
    line_count_cache: &mut HashMap<PathBuf, Option<usize>>,
) -> (bool, bool) {
    let resolved = resolve_workspace_path(canonical_root, doc_path, &line_ref.target, |relative| {
        tracked_files.contains(relative)
    });
    let WorkspacePathResolution::TrackedFile { canonical, .. } = resolved else {
        return (false, false);
    };
    let line_count = cached_line_count(&canonical, line_count_cache);
    let in_bounds =
        line_count.is_some_and(|count| is_in_bounds(line_ref.start_line, line_ref.end_line, count));
    (true, in_bounds)
}

fn cached_line_count(
    canonical: &Path,
    line_count_cache: &mut HashMap<PathBuf, Option<usize>>,
) -> Option<usize> {
    if let Some(cached) = line_count_cache.get(canonical) {
        return *cached;
    }
    let count = match read_utf8_if_text(canonical) {
        Ok(Some(text)) => Some(text.lines().count()),
        Ok(None) | Err(_) => None,
    };
    line_count_cache.insert(canonical.to_path_buf(), count);
    count
}

fn is_skipped_extension(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    DEFAULT_LINE_REFS_SKIP_EXTENSIONS
        .iter()
        .any(|extension| lower.ends_with(extension))
}

fn is_in_bounds(start_line: usize, end_line: Option<usize>, line_count: usize) -> bool {
    if start_line == 0 || start_line > line_count {
        return false;
    }
    match end_line {
        Some(end) => end >= start_line && end <= line_count,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_default_extensions_case_insensitively_without_false_suffix_match() {
        assert!(is_skipped_extension("diagram.png"));
        assert!(is_skipped_extension("assets/PHOTO.JPG"));
        assert!(is_skipped_extension("Cargo.lock"));
        assert!(!is_skipped_extension("src/appng"));
        assert!(!is_skipped_extension("src/main.rs"));
    }

    #[test]
    fn validates_line_bounds_edge_cases() {
        assert!(!is_in_bounds(0, None, 3));
        assert!(!is_in_bounds(4, None, 3));
        assert!(!is_in_bounds(3, Some(1), 3));
        assert!(!is_in_bounds(2, Some(4), 3));
        assert!(!is_in_bounds(1, None, 0));
        assert!(is_in_bounds(1, None, 3));
        assert!(is_in_bounds(1, Some(3), 3));
    }

    #[test]
    fn reports_binary_tracked_target_as_existing_but_out_of_bounds() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-doc-citations-binary");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::write(base.join("src/blob.bin"), [0xff_u8, 0x00, 0xfe]).unwrap();
        let canonical_root = fs::canonicalize(&base).unwrap();
        let tracked = HashSet::from([PathBuf::from("src/blob.bin")]);
        let doc_path = canonical_root.join("README.md");
        let line_ref = LineRefSpan {
            target: "src/blob.bin".to_string(),
            start_line: 1,
            end_line: None,
            line: 1,
            column: 1,
        };
        let mut cache = HashMap::new();
        assert_eq!(
            check_line_ref(&line_ref, &doc_path, &canonical_root, &tracked, &mut cache),
            (true, false)
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn formats_inside_and_outside_root_doc_paths() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-doc-citations-paths");
        let outside = std::env::temp_dir().join("alterlife-lint-unit-doc-citations-outside");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(base.join("docs")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let inside_doc = base.join("docs/guide.md");
        let outside_doc = outside.join("spec.md");
        fs::write(&inside_doc, "# inside\n").unwrap();
        fs::write(&outside_doc, "# outside\n").unwrap();
        let canonical_root = fs::canonicalize(&base).unwrap();
        assert_eq!(
            format_doc_path(&inside_doc, &canonical_root),
            "docs/guide.md"
        );
        assert_eq!(
            format_doc_path(&outside_doc, &canonical_root),
            normalize_match_path(&outside_doc)
        );
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }
}
