use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;

use crate::file_discovery::{collect_target_files, normalize_match_path, read_utf8_if_text};
use crate::import_resolve::{resolve_import_target, WorkspaceLayout};
use crate::parsers::symbol_sink::{ImportEntry, IndexSink, SymbolEntry};
use crate::parsers::{extractor_for, is_supported_code_file, parse_source, resolve_source_units};

const PYTHON_PROJECT_MARKERS: &[&str] = &["pyproject.toml", "setup.py", "setup.cfg"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImporterHit {
    pub target: PathBuf,
    pub caller: PathBuf,
    pub line: usize,
    pub module: String,
    pub symbol: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolHit {
    pub name: String,
    pub kind: String,
    pub path: PathBuf,
    pub line: usize,
}

struct SymbolLocation {
    path: PathBuf,
    kind: String,
    line: usize,
}

pub enum WorkspacePathResolution {
    TrackedFile {
        canonical: PathBuf,
        relative: PathBuf,
    },
    UntrackedFile,
    NotRegularFile,
    OutsideRoot,
    Missing,
}

pub fn collect_tracked_files(
    canonical_root: &Path,
    excludes: &GlobSet,
) -> io::Result<HashSet<PathBuf>> {
    let files = collect_target_files(
        &[canonical_root.to_path_buf()],
        excludes,
        Some(canonical_root),
    )?;
    let mut tracked = HashSet::with_capacity(files.len());
    for file_path in files {
        if is_symlink(&file_path) {
            continue;
        }
        if let Ok(relative) = lexical_relative_path(&file_path, canonical_root) {
            tracked.insert(relative);
        }
    }
    Ok(tracked)
}

#[derive(Default)]
struct CandidateFallback {
    saw_outside_root: bool,
    saw_non_file: bool,
    saw_untracked: bool,
}

impl CandidateFallback {
    fn into_resolution(self) -> WorkspacePathResolution {
        if self.saw_untracked {
            return WorkspacePathResolution::UntrackedFile;
        }
        if self.saw_non_file {
            return WorkspacePathResolution::NotRegularFile;
        }
        if self.saw_outside_root {
            return WorkspacePathResolution::OutsideRoot;
        }
        WorkspacePathResolution::Missing
    }
}

pub fn resolve_workspace_path<F>(
    canonical_root: &Path,
    doc_path: &Path,
    target: &str,
    is_tracked: F,
) -> WorkspacePathResolution
where
    F: Fn(&Path) -> bool,
{
    if Path::new(target).is_absolute() {
        return WorkspacePathResolution::OutsideRoot;
    }
    let stripped = target.trim_start_matches("./");
    if stripped.is_empty() {
        return WorkspacePathResolution::Missing;
    }
    let anchored_doc = if doc_path.is_absolute() || doc_path.exists() {
        doc_path.to_path_buf()
    } else {
        canonical_root.join(doc_path)
    };
    let candidates = [
        Some(canonical_root.join(stripped)),
        anchored_doc.parent().map(|parent| parent.join(stripped)),
    ];
    let mut fallback = CandidateFallback::default();
    for candidate in candidates.into_iter().flatten() {
        if let Some(resolved) =
            evaluate_candidate(&candidate, canonical_root, &is_tracked, &mut fallback)
        {
            return resolved;
        }
    }
    fallback.into_resolution()
}

fn evaluate_candidate<F>(
    candidate: &Path,
    canonical_root: &Path,
    is_tracked: &F,
    fallback: &mut CandidateFallback,
) -> Option<WorkspacePathResolution>
where
    F: Fn(&Path) -> bool,
{
    let Ok(canonical) = fs::canonicalize(candidate) else {
        return None;
    };
    let Ok(relative) = canonical.strip_prefix(canonical_root) else {
        fallback.saw_outside_root = true;
        return None;
    };
    if !canonical.is_file() {
        fallback.saw_non_file = true;
        return None;
    }
    let normalized = PathBuf::from(normalize_match_path(relative));
    if !is_tracked(&normalized) {
        fallback.saw_untracked = true;
        return None;
    }
    Some(WorkspacePathResolution::TrackedFile {
        canonical,
        relative: normalized,
    })
}

pub struct ReferenceGraph {
    root: PathBuf,
    all_files: HashSet<PathBuf>,
    code_files: HashSet<PathBuf>,
    symbols: HashMap<String, Vec<SymbolLocation>>,
    rust_crate_roots: HashSet<PathBuf>,
    python_project_roots: HashSet<PathBuf>,
    python_src_projects: HashSet<PathBuf>,
    imports_by_file: Vec<(PathBuf, Vec<ImportEntry>)>,
}

impl ReferenceGraph {
    pub fn build(root: &Path, excludes: &GlobSet) -> io::Result<Self> {
        let canonical_root = canonicalize_root(root)?;
        let files = collect_target_files(
            std::slice::from_ref(&canonical_root),
            excludes,
            Some(&canonical_root),
        )?;
        let mut all_files = HashSet::new();
        let mut code_files = HashSet::new();
        let mut symbols: HashMap<String, Vec<SymbolLocation>> = HashMap::new();
        let mut rust_crate_roots = HashSet::new();
        let mut python_project_roots = HashSet::new();
        let mut python_src_projects = initial_python_src_projects(&canonical_root);
        let mut imports_by_file = Vec::new();
        for file_path in files {
            if is_symlink(&file_path) {
                continue;
            }
            let relative_path = lexical_relative_path(&file_path, &canonical_root)?;
            all_files.insert(relative_path.clone());
            record_project_roots(
                &file_path,
                &canonical_root,
                &mut rust_crate_roots,
                &mut python_project_roots,
                &mut python_src_projects,
            )?;
            if !is_supported_code_file(&file_path) {
                continue;
            }
            let Some(source) = read_utf8_if_text(&file_path)? else {
                continue;
            };
            let (imports, file_symbols) = extract_file_index(&file_path, &source);
            for entry in file_symbols {
                symbols.entry(entry.name).or_default().push(SymbolLocation {
                    path: relative_path.clone(),
                    kind: entry.kind,
                    line: entry.line,
                });
            }
            code_files.insert(relative_path.clone());
            if !imports.is_empty() {
                imports_by_file.push((relative_path, imports));
            }
        }
        Ok(Self {
            root: canonical_root,
            all_files,
            code_files,
            symbols,
            rust_crate_roots,
            python_project_roots,
            python_src_projects,
            imports_by_file,
        })
    }

    pub fn has_symbol(&self, name: &str) -> bool {
        self.symbols.contains_key(name)
    }

    pub fn find_symbols(&self, names: &[String]) -> Vec<SymbolHit> {
        let unique_names: HashSet<&str> = names.iter().map(String::as_str).collect();
        let mut hits = Vec::new();
        for name in unique_names {
            let Some(locations) = self.symbols.get(name) else {
                continue;
            };
            for location in locations {
                hits.push(SymbolHit {
                    name: name.to_string(),
                    kind: location.kind.clone(),
                    path: location.path.clone(),
                    line: location.line,
                });
            }
        }
        hits.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then_with(|| left.path.cmp(&right.path))
                .then_with(|| left.line.cmp(&right.line))
                .then_with(|| left.kind.cmp(&right.kind))
        });
        hits
    }

    pub fn has_tracked_file(&self, relative_path: &Path) -> bool {
        self.all_files.contains(relative_path)
    }

    pub fn resolve_existing_file(&self, doc_path: &Path, target: &str) -> Option<PathBuf> {
        match resolve_workspace_path(&self.root, doc_path, target, |relative| {
            self.all_files.contains(relative)
        }) {
            WorkspacePathResolution::TrackedFile { relative, .. } => Some(relative),
            WorkspacePathResolution::UntrackedFile
            | WorkspacePathResolution::NotRegularFile
            | WorkspacePathResolution::OutsideRoot
            | WorkspacePathResolution::Missing => None,
        }
    }

    pub fn has_file(&self, doc_path: &Path, target: &str) -> bool {
        self.resolve_existing_file(doc_path, target).is_some()
    }

    pub fn find_importers(&self, target_paths: &[PathBuf]) -> io::Result<Vec<ImporterHit>> {
        let mut target_set = HashSet::new();
        for target_path in target_paths {
            let relative = canonical_relative_path(target_path, &self.root)?;
            if is_supported_code_file(&relative) {
                target_set.insert(relative);
            }
        }
        Ok(self.collect_sorted_hits(&target_set, &HashSet::new()))
    }

    pub fn find_importers_for_relative_paths(
        &self,
        target_paths: &HashSet<PathBuf>,
        virtual_code_files: &HashSet<PathBuf>,
    ) -> Vec<ImporterHit> {
        let target_set: HashSet<PathBuf> = target_paths
            .iter()
            .filter(|path| is_supported_code_file(path))
            .cloned()
            .collect();
        self.collect_sorted_hits(&target_set, virtual_code_files)
    }

    pub fn find_uncited_importers(&self, cited_files: &HashSet<PathBuf>) -> Vec<ImporterHit> {
        let target_set: HashSet<PathBuf> = cited_files
            .iter()
            .filter(|path| is_supported_code_file(path))
            .cloned()
            .collect();
        let mut deduped = Vec::new();
        let mut seen_pairs = HashSet::new();
        for hit in self.collect_sorted_hits(&target_set, &HashSet::new()) {
            let key = (hit.target.clone(), hit.caller.clone());
            if seen_pairs.insert(key) {
                deduped.push(hit);
            }
        }
        deduped
    }

    fn collect_sorted_hits(
        &self,
        target_set: &HashSet<PathBuf>,
        virtual_code_files: &HashSet<PathBuf>,
    ) -> Vec<ImporterHit> {
        if target_set.is_empty() {
            return Vec::new();
        }
        let merged_code_files;
        let code_files = if virtual_code_files.is_empty() {
            &self.code_files
        } else {
            merged_code_files = self
                .code_files
                .iter()
                .chain(virtual_code_files.iter())
                .cloned()
                .collect();
            &merged_code_files
        };
        let layout = WorkspaceLayout {
            code_files,
            rust_crate_roots: &self.rust_crate_roots,
            python_project_roots: &self.python_project_roots,
            python_src_projects: &self.python_src_projects,
        };
        let mut hits = Vec::new();
        for (caller_path, imports) in &self.imports_by_file {
            if target_set.contains(caller_path) {
                continue;
            }
            collect_caller_hits(caller_path, imports, target_set, &layout, &mut hits);
        }
        hits.sort_by(|left, right| {
            left.target
                .cmp(&right.target)
                .then_with(|| left.caller.cmp(&right.caller))
                .then_with(|| left.line.cmp(&right.line))
                .then_with(|| left.module.cmp(&right.module))
                .then_with(|| left.symbol.cmp(&right.symbol))
        });
        hits
    }
}

fn initial_python_src_projects(canonical_root: &Path) -> HashSet<PathBuf> {
    let mut projects = HashSet::new();
    if canonical_root.join("src").is_dir() {
        projects.insert(PathBuf::new());
    }
    projects
}

fn record_project_roots(
    file_path: &Path,
    canonical_root: &Path,
    rust_crate_roots: &mut HashSet<PathBuf>,
    python_project_roots: &mut HashSet<PathBuf>,
    python_src_projects: &mut HashSet<PathBuf>,
) -> io::Result<()> {
    let Some(file_name) = file_path.file_name().and_then(|name| name.to_str()) else {
        return Ok(());
    };
    let Some(parent) = file_path.parent() else {
        return Ok(());
    };
    if file_name == "Cargo.toml" {
        rust_crate_roots.insert(lexical_relative_path(parent, canonical_root)?);
    } else if PYTHON_PROJECT_MARKERS.contains(&file_name) {
        let relative_parent = lexical_relative_path(parent, canonical_root)?;
        if parent.join("src").is_dir() {
            python_src_projects.insert(relative_parent.clone());
        }
        python_project_roots.insert(relative_parent);
    }
    Ok(())
}

pub fn canonicalize_root(root: &Path) -> io::Result<PathBuf> {
    if !root.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Root path does not exist: {}", root.display()),
        ));
    }
    let canonical = fs::canonicalize(root)?;
    if !canonical.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Root path is not a directory: {}", root.display()),
        ));
    }
    Ok(canonical)
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

fn lexical_relative_path(path: &Path, canonical_root: &Path) -> io::Result<PathBuf> {
    let relative = path.strip_prefix(canonical_root).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Path '{}' is outside root '{}'",
                path.display(),
                canonical_root.display()
            ),
        )
    })?;
    Ok(PathBuf::from(normalize_match_path(relative)))
}

fn canonical_relative_path(path: &Path, canonical_root: &Path) -> io::Result<PathBuf> {
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        canonical_root.join(path)
    };
    let canonical_path = fs::canonicalize(&candidate)?;
    let relative = canonical_path.strip_prefix(canonical_root).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Path '{}' is outside root '{}'",
                path.display(),
                canonical_root.display()
            ),
        )
    })?;
    Ok(PathBuf::from(normalize_match_path(relative)))
}

fn extract_file_index(path: &Path, source: &str) -> (Vec<ImportEntry>, Vec<SymbolEntry>) {
    let mut imports = Vec::new();
    let mut symbols = Vec::new();
    for unit in resolve_source_units(path, source) {
        let extractor = extractor_for(unit.kind);
        let Some(tree) = parse_source(extractor, &unit.code) else {
            continue;
        };
        let mut sink = IndexSink::new(unit.code.as_bytes(), unit.line_offset);
        extractor.extract_ast(tree.root_node(), &mut sink);
        imports.extend(sink.imports);
        symbols.extend(sink.symbols);
    }
    (imports, symbols)
}

fn collect_caller_hits(
    caller_path: &Path,
    imports: &[ImportEntry],
    target_set: &HashSet<PathBuf>,
    layout: &WorkspaceLayout<'_>,
    hits: &mut Vec<ImporterHit>,
) {
    for import_entry in imports {
        if let Some(resolved_target) = resolve_import_target(caller_path, import_entry, layout) {
            if target_set.contains(&resolved_target) {
                hits.push(ImporterHit {
                    target: resolved_target,
                    caller: caller_path.to_path_buf(),
                    line: import_entry.line,
                    module: import_entry.module.clone(),
                    symbol: import_entry.symbol.clone(),
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "reference_graph_tests.rs"]
mod tests;
