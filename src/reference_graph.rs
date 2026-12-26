use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;

use crate::file_discovery::{collect_target_files, normalize_match_path, read_utf8_if_text};
use crate::import_resolve::{resolve_import_target, WorkspaceLayout};
use crate::parsers::symbol_sink::{ImportEntry, IndexSink};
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

pub struct ReferenceGraph {
    root: PathBuf,
    code_files: HashSet<PathBuf>,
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
        let mut code_files = HashSet::new();
        let mut rust_crate_roots = HashSet::new();
        let mut python_project_roots = HashSet::new();
        let mut python_src_projects = initial_python_src_projects(&canonical_root);
        let mut imports_by_file = Vec::new();
        for file_path in files {
            if is_symlink(&file_path) {
                continue;
            }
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
            let relative_path = lexical_relative_path(&file_path, &canonical_root)?;
            let imports = extract_file_imports(&file_path, &source);
            code_files.insert(relative_path.clone());
            if !imports.is_empty() {
                imports_by_file.push((relative_path, imports));
            }
        }
        Ok(Self {
            root: canonical_root,
            code_files,
            rust_crate_roots,
            python_project_roots,
            python_src_projects,
            imports_by_file,
        })
    }

    pub fn find_importers(&self, target_paths: &[PathBuf]) -> io::Result<Vec<ImporterHit>> {
        let mut target_set = HashSet::new();
        for target_path in target_paths {
            let relative = canonical_relative_path(target_path, &self.root)?;
            if is_supported_code_file(&relative) {
                target_set.insert(relative);
            }
        }
        if target_set.is_empty() {
            return Ok(Vec::new());
        }
        let layout = WorkspaceLayout {
            code_files: &self.code_files,
            rust_crate_roots: &self.rust_crate_roots,
            python_project_roots: &self.python_project_roots,
            python_src_projects: &self.python_src_projects,
        };
        let mut hits = Vec::new();
        for (caller_path, imports) in &self.imports_by_file {
            if target_set.contains(caller_path) {
                continue;
            }
            collect_caller_hits(caller_path, imports, &target_set, &layout, &mut hits);
        }
        hits.sort_by(|left, right| {
            left.target
                .cmp(&right.target)
                .then_with(|| left.caller.cmp(&right.caller))
                .then_with(|| left.line.cmp(&right.line))
                .then_with(|| left.module.cmp(&right.module))
                .then_with(|| left.symbol.cmp(&right.symbol))
        });
        Ok(hits)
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

fn extract_file_imports(path: &Path, source: &str) -> Vec<ImportEntry> {
    let mut imports = Vec::new();
    for unit in resolve_source_units(path, source) {
        let extractor = extractor_for(unit.kind);
        let Some(tree) = parse_source(extractor, &unit.code) else {
            continue;
        };
        let mut sink = IndexSink::new(unit.code.as_bytes(), unit.line_offset);
        extractor.extract_ast(tree.root_node(), &mut sink);
        imports.extend(sink.imports);
    }
    imports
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
mod tests {
    use super::*;

    #[test]
    fn builds_graph_for_workspace_crates_and_python_src_layout() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-graph");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("crates/sub/src")).unwrap();
        fs::create_dir_all(base.join("py/src/mypkg")).unwrap();

        fs::write(base.join("Cargo.toml"), "[workspace]\n").unwrap();
        fs::write(
            base.join("crates/sub/Cargo.toml"),
            "[package]\nname = \"sub\"\n",
        )
        .unwrap();
        fs::write(
            base.join("py/pyproject.toml"),
            "[project]\nname = \"mypkg\"\n",
        )
        .unwrap();

        let root_config = base.join("src/config.rs");
        let member_config = base.join("crates/sub/src/config.rs");
        let py_auth = base.join("py/src/mypkg/auth.py");
        fs::write(&root_config, "pub fn base() {}\n").unwrap();
        fs::write(&member_config, "pub fn sub_cfg() {}\n").unwrap();
        fs::write(base.join("src/main.rs"), "use crate::config::base;\n").unwrap();
        fs::write(
            base.join("crates/sub/src/lib.rs"),
            "use crate::config::sub_cfg;\n",
        )
        .unwrap();
        fs::write(&py_auth, "def login():\n    pass\n").unwrap();
        fs::write(
            base.join("py/src/mypkg/app.py"),
            "from mypkg.auth import login\n",
        )
        .unwrap();

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();

        let hits = graph
            .find_importers(&[root_config, member_config, py_auth])
            .unwrap();
        let summary: Vec<(String, String)> = hits
            .iter()
            .map(|hit| {
                (
                    hit.target.to_string_lossy().into_owned(),
                    hit.caller.to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "crates/sub/src/config.rs".into(),
                    "crates/sub/src/lib.rs".into()
                ),
                ("py/src/mypkg/auth.py".into(), "py/src/mypkg/app.py".into()),
                ("src/config.rs".into(), "src/main.rs".into()),
            ]
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn skips_symlinks_and_rejects_missing_or_outside_targets() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-symlinks");
        let outside = std::env::temp_dir().join("alterlife-lint-unit-reference-outside");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let target = base.join("src/config.rs");
        let caller = base.join("src/main.rs");
        let external_file = outside.join("shared.rs");
        fs::write(&target, "pub fn base() {}\n").unwrap();
        fs::write(&caller, "use crate::config::base;\n").unwrap();
        fs::write(&external_file, "use crate::config::base;\n").unwrap();
        let external_link = base.join("src/ext_link.rs");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&external_file, &external_link).unwrap();
            std::os::unix::fs::symlink(&caller, base.join("src/alias_main.rs")).unwrap();
        }

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let hits = graph.find_importers(std::slice::from_ref(&target)).unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].caller, PathBuf::from("src/main.rs"));

        let missing_error = graph
            .find_importers(&[PathBuf::from("src/missing.rs")])
            .unwrap_err();
        assert_eq!(missing_error.kind(), io::ErrorKind::NotFound);

        let outside_error = graph.find_importers(&[external_file]).unwrap_err();
        assert_eq!(outside_error.kind(), io::ErrorKind::InvalidInput);
        #[cfg(unix)]
        {
            let link_error = graph.find_importers(&[external_link]).unwrap_err();
            assert_eq!(link_error.kind(), io::ErrorKind::InvalidInput);
        }

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn isolates_multi_project_python_roots_and_prefers_src_layout() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-python-projects");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("services/alpha/src/app")).unwrap();
        fs::create_dir_all(base.join("services/beta/src/app")).unwrap();
        fs::write(
            base.join("services/alpha/pyproject.toml"),
            "[project]\nname = \"alpha\"\n",
        )
        .unwrap();
        fs::write(
            base.join("services/beta/pyproject.toml"),
            "[project]\nname = \"beta\"\n",
        )
        .unwrap();

        let alpha_auth = base.join("services/alpha/src/app/auth.py");
        let beta_auth = base.join("services/beta/src/app/auth.py");
        let alpha_outer_config = base.join("services/alpha/config.py");
        let alpha_src_config = base.join("services/alpha/src/config.py");
        fs::write(&alpha_auth, "def login():\n    pass\n").unwrap();
        fs::write(&beta_auth, "def login():\n    pass\n").unwrap();
        fs::write(&alpha_outer_config, "value = 'outer'\n").unwrap();
        fs::write(&alpha_src_config, "value = 'inner'\n").unwrap();
        fs::write(
            base.join("services/alpha/src/app/main.py"),
            "from app.auth import login\nfrom config import value\n",
        )
        .unwrap();
        fs::write(
            base.join("services/beta/src/app/main.py"),
            "from app.auth import login\n",
        )
        .unwrap();

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let hits = graph
            .find_importers(&[alpha_auth, beta_auth, alpha_outer_config, alpha_src_config])
            .unwrap();
        let summary: Vec<(String, String)> = hits
            .iter()
            .map(|hit| {
                (
                    hit.target.to_string_lossy().into_owned(),
                    hit.caller.to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "services/alpha/src/app/auth.py".into(),
                    "services/alpha/src/app/main.py".into(),
                ),
                (
                    "services/alpha/src/config.py".into(),
                    "services/alpha/src/app/main.py".into(),
                ),
                (
                    "services/beta/src/app/auth.py".into(),
                    "services/beta/src/app/main.py".into(),
                ),
            ]
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn skips_binary_files_deduplicates_targets_and_sorts_hits() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-reference-sort-binary");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();

        let alpha = base.join("src/alpha.py");
        let beta = base.join("src/beta.py");
        fs::write(&alpha, "def alpha():\n    pass\n").unwrap();
        fs::write(&beta, "def beta():\n    pass\n").unwrap();
        fs::write(base.join("src/blob.py"), [0xff_u8, 0xfe, 0x00, 0x80]).unwrap();
        fs::write(
            base.join("src/z_caller.py"),
            "from alpha import alpha\nfrom beta import beta\n",
        )
        .unwrap();
        fs::write(
            base.join("src/a_caller.py"),
            "from beta import beta\nfrom alpha import alpha\nfrom alpha import alpha\n",
        )
        .unwrap();

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let first_order = graph
            .find_importers(&[beta.clone(), alpha.clone(), beta.clone()])
            .unwrap();
        let second_order = graph.find_importers(&[alpha.clone(), beta, alpha]).unwrap();
        assert_eq!(first_order, second_order);

        let summary: Vec<(&str, &str, usize)> = first_order
            .iter()
            .map(|hit| {
                (
                    hit.target.to_str().unwrap(),
                    hit.caller.to_str().unwrap(),
                    hit.line,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("src/alpha.py", "src/a_caller.py", 2),
                ("src/alpha.py", "src/a_caller.py", 3),
                ("src/alpha.py", "src/z_caller.py", 1),
                ("src/beta.py", "src/a_caller.py", 1),
                ("src/beta.py", "src/z_caller.py", 2),
            ]
        );
        let _ = fs::remove_dir_all(&base);
    }
}
