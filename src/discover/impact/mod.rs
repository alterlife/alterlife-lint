mod ast_compare;
mod binding_scope;
mod callers;
mod git;
mod local_rename;
mod rename_guards;
mod rust_symbols;
mod symbols;

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::LintConfig;
use crate::discover::importer_lookup::ImporterOutput;
use crate::engine::{FilePolicy, RuleCatalog};
use crate::parsers::path_extension;
use crate::reference_graph::canonicalize_root;

use ast_compare::{classify_source_change, AstChangeDetail, SourceClassification};
use callers::{resolve_off_diff_callers, CallerLookupTarget};
use git::{
    collect_diff_entries, collect_untracked_files, read_git_blob, resolve_commit,
    resolve_repo_prefix, GitChangeKind, GitDiffEntry,
};

const REGULAR_MODES: &[&str] = &["100644", "100755"];

pub struct ImpactOptions<'a> {
    pub root: &'a Path,
    pub base: &'a str,
    pub head: Option<&'a str>,
    pub uncommitted: bool,
    pub config_path: Option<&'a Path>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImpactReport {
    pub base: String,
    pub head: Option<String>,
    pub uncommitted: bool,
    pub changed_symbols: Vec<ChangedSymbol>,
    pub impacted_files: Vec<ImpactedFile>,
    pub non_impacted_files: Vec<NonImpactedFile>,
    pub off_diff_callers: Vec<ImporterOutput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedSymbol {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub line: usize,
    pub in_tests: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImpactedFile {
    pub path: String,
    pub role: String,
    pub reason: String,
    pub is_test: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NonImpactedFile {
    pub path: String,
    pub reason: String,
}

struct AnalysisAccumulator {
    seen_diff_paths: HashSet<PathBuf>,
    impacted_modified_paths: HashSet<PathBuf>,
    changed_symbols: Vec<ChangedSymbol>,
    impacted_files: Vec<ImpactedFile>,
    non_impacted_files: Vec<NonImpactedFile>,
    caller_targets: Vec<CallerLookupTarget>,
}

impl AnalysisAccumulator {
    fn new() -> Self {
        Self {
            seen_diff_paths: HashSet::new(),
            impacted_modified_paths: HashSet::new(),
            changed_symbols: Vec::new(),
            impacted_files: Vec::new(),
            non_impacted_files: Vec::new(),
            caller_targets: Vec::new(),
        }
    }
}

pub fn run_impact(options: &ImpactOptions<'_>) -> io::Result<String> {
    let canonical_root = canonicalize_root(options.root)?;
    let repo_prefix = resolve_repo_prefix(&canonical_root)?;
    let base_sha = resolve_commit(&canonical_root, options.base)?;
    let head_sha = if options.uncommitted {
        None
    } else {
        let head_ref = options.head.unwrap_or("HEAD");
        Some(resolve_commit(&canonical_root, head_ref)?)
    };
    let config = load_impact_config(&canonical_root, options.config_path)?;
    let diff_entries = collect_diff_entries(
        &canonical_root,
        &base_sha,
        head_sha.as_deref(),
        repo_prefix.as_deref(),
    )?;
    let untracked = if options.uncommitted {
        collect_untracked_files(&canonical_root, repo_prefix.as_deref())?
    } else {
        Vec::new()
    };
    let context = ImpactRunContext {
        canonical_root: &canonical_root,
        config: &config,
        uncommitted: options.uncommitted,
    };
    let mut accumulator = AnalysisAccumulator::new();
    for entry in &diff_entries {
        analyze_diff_entry(entry, &context, &mut accumulator)?;
    }
    for untracked_path in &untracked {
        analyze_untracked_path(untracked_path, &canonical_root, &config, &mut accumulator);
    }
    let (mut off_diff_callers, caller_files) = resolve_off_diff_callers(
        &canonical_root,
        &config,
        &accumulator.impacted_modified_paths,
        &accumulator.caller_targets,
    )?;
    let caller_path_set: HashSet<String> = caller_files
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    accumulator
        .non_impacted_files
        .retain(|entry| !caller_path_set.contains(&entry.path));
    accumulator.impacted_files.extend(caller_files);
    sort_report_sections(
        &mut accumulator.changed_symbols,
        &mut accumulator.impacted_files,
        &mut accumulator.non_impacted_files,
        &mut off_diff_callers,
    );
    let report = ImpactReport {
        base: base_sha,
        head: head_sha,
        uncommitted: options.uncommitted,
        changed_symbols: accumulator.changed_symbols,
        impacted_files: accumulator.impacted_files,
        non_impacted_files: accumulator.non_impacted_files,
        off_diff_callers,
    };
    serde_json::to_string(&report).map_err(io::Error::other)
}

fn load_impact_config(canonical_root: &Path, config_path: Option<&Path>) -> io::Result<LintConfig> {
    let builtin_rules = crate::rules::builtin_rules();
    let catalog = RuleCatalog::from_rules(&builtin_rules);
    let (mut config, _) = LintConfig::load(
        config_path,
        None,
        std::slice::from_ref(&canonical_root.to_path_buf()),
        &catalog,
    )?;
    config.base_dir = Some(canonical_root.to_path_buf());
    Ok(config)
}

struct ImpactRunContext<'a> {
    canonical_root: &'a Path,
    config: &'a LintConfig,
    uncommitted: bool,
}

fn analyze_diff_entry(
    entry: &GitDiffEntry,
    context: &ImpactRunContext<'_>,
    accumulator: &mut AnalysisAccumulator,
) -> io::Result<()> {
    accumulator
        .seen_diff_paths
        .insert(PathBuf::from(&entry.path));
    if let Some(ref prior) = entry.prior_path {
        accumulator.seen_diff_paths.insert(PathBuf::from(prior));
    }
    let is_test = is_test_diff_entry(entry, context.canonical_root, context.config);
    if has_non_regular_mode(entry) {
        push_modified_impact(entry, "non_regular_file", is_test, accumulator);
        return Ok(());
    }
    if entry.kind != GitChangeKind::Modified {
        push_modified_impact(entry, "file_structure", is_test, accumulator);
        return Ok(());
    }
    if entry.prior_mode != entry.next_mode {
        push_modified_impact(entry, "mode_changed", is_test, accumulator);
        return Ok(());
    }
    analyze_modified_regular_file(entry, context, is_test, accumulator)
}

fn analyze_modified_regular_file(
    entry: &GitDiffEntry,
    context: &ImpactRunContext<'_>,
    is_test: bool,
    accumulator: &mut AnalysisAccumulator,
) -> io::Result<()> {
    if context.uncommitted && is_non_regular_on_disk(&context.canonical_root.join(&entry.path)) {
        push_modified_impact(entry, "non_regular_file", is_test, accumulator);
        return Ok(());
    }
    let before_bytes = read_git_blob(context.canonical_root, &entry.prior_oid)?;
    let after_bytes = if context.uncommitted {
        fs::read(context.canonical_root.join(&entry.path))?
    } else {
        read_git_blob(context.canonical_root, &entry.next_oid)?
    };
    if before_bytes == after_bytes {
        accumulator.non_impacted_files.push(NonImpactedFile {
            path: entry.path.clone(),
            reason: "unchanged".to_string(),
        });
        return Ok(());
    }
    let (Some(before_text), Some(after_text)) = (
        decode_utf8_if_text(&before_bytes),
        decode_utf8_if_text(&after_bytes),
    ) else {
        push_modified_impact(entry, "binary_file", is_test, accumulator);
        return Ok(());
    };
    let abs_path = context.canonical_root.join(&entry.path);
    let plan = context
        .config
        .resolve_file(&abs_path, &path_extension(&abs_path));
    apply_source_classification(
        entry,
        classify_source_change(
            &entry.path,
            before_text,
            after_text,
            plan.parser_override,
            plan.in_tests,
        ),
        plan.in_tests,
        accumulator,
    );
    Ok(())
}

fn apply_source_classification(
    entry: &GitDiffEntry,
    classification: SourceClassification,
    file_in_tests: bool,
    accumulator: &mut AnalysisAccumulator,
) {
    match classification {
        SourceClassification::CommentsOrFormatting => {
            accumulator.non_impacted_files.push(NonImpactedFile {
                path: entry.path.clone(),
                reason: "comments_or_formatting".to_string(),
            });
        }
        SourceClassification::LocalRename => {
            accumulator.non_impacted_files.push(NonImpactedFile {
                path: entry.path.clone(),
                reason: "local_rename".to_string(),
            });
        }
        SourceClassification::ParseError => {
            push_modified_impact(entry, "parse_error", file_in_tests, accumulator);
        }
        SourceClassification::UnsupportedFile => {
            push_modified_impact(entry, "unsupported_file", file_in_tests, accumulator);
        }
        SourceClassification::AstChanged(detail) => {
            record_ast_changed_file(entry, detail, file_in_tests, accumulator);
        }
    }
}

fn record_ast_changed_file(
    entry: &GitDiffEntry,
    detail: AstChangeDetail,
    file_in_tests: bool,
    accumulator: &mut AnalysisAccumulator,
) {
    let effective_is_test = file_in_tests || detail.only_inline_rust_tests_changed;
    let caller_filter = build_caller_filter(&detail, file_in_tests);
    accumulator.changed_symbols.extend(detail.changed_symbols);
    accumulator.impacted_files.push(ImpactedFile {
        path: entry.path.clone(),
        role: "modified".to_string(),
        reason: "ast_changed".to_string(),
        is_test: effective_is_test,
    });
    if detail.only_inline_rust_tests_changed {
        return;
    }
    accumulator
        .impacted_modified_paths
        .insert(PathBuf::from(&entry.path));
    accumulator.caller_targets.push(CallerLookupTarget {
        lookup_paths: vec![PathBuf::from(&entry.path)],
        filter_symbols: caller_filter,
    });
}

fn build_caller_filter(detail: &AstChangeDetail, file_in_tests: bool) -> Option<HashSet<String>> {
    if detail.module_level_changed {
        return None;
    }
    let mut names: HashSet<String> = detail
        .changed_symbols
        .iter()
        .filter(|symbol| file_in_tests || !symbol.in_tests)
        .map(|symbol| symbol.name.clone())
        .collect();
    names.extend(detail.extra_caller_symbols.iter().cloned());
    if names.is_empty() {
        None
    } else {
        Some(names)
    }
}

fn analyze_untracked_path(
    relative_path: &str,
    canonical_root: &Path,
    config: &LintConfig,
    accumulator: &mut AnalysisAccumulator,
) {
    let relative = PathBuf::from(relative_path);
    if !accumulator.seen_diff_paths.insert(relative.clone()) {
        return;
    }
    let abs_path = canonical_root.join(&relative);
    let reason = if is_non_regular_on_disk(&abs_path) {
        "non_regular_file"
    } else {
        "file_structure"
    };
    let is_test = config
        .resolve_file(&abs_path, &path_extension(&abs_path))
        .in_tests;
    accumulator.impacted_modified_paths.insert(relative.clone());
    accumulator.impacted_files.push(ImpactedFile {
        path: relative_path.to_string(),
        role: "modified".to_string(),
        reason: reason.to_string(),
        is_test,
    });
    accumulator.caller_targets.push(CallerLookupTarget {
        lookup_paths: vec![relative],
        filter_symbols: None,
    });
}

fn push_modified_impact(
    entry: &GitDiffEntry,
    reason: &str,
    is_test: bool,
    accumulator: &mut AnalysisAccumulator,
) {
    let current = PathBuf::from(&entry.path);
    accumulator.impacted_modified_paths.insert(current.clone());
    accumulator.impacted_files.push(ImpactedFile {
        path: entry.path.clone(),
        role: "modified".to_string(),
        reason: reason.to_string(),
        is_test,
    });
    let mut lookup_paths = vec![current];
    if let Some(ref prior) = entry.prior_path {
        let prior_path = PathBuf::from(prior);
        accumulator
            .impacted_modified_paths
            .insert(prior_path.clone());
        lookup_paths.push(prior_path);
    }
    accumulator.caller_targets.push(CallerLookupTarget {
        lookup_paths,
        filter_symbols: None,
    });
}

fn is_test_diff_entry(entry: &GitDiffEntry, canonical_root: &Path, config: &LintConfig) -> bool {
    let abs_path = canonical_root.join(&entry.path);
    let current_is_test = config
        .resolve_file(&abs_path, &path_extension(&abs_path))
        .in_tests;
    if let Some(ref prior) = entry.prior_path {
        let prior_abs = canonical_root.join(prior);
        let prior_is_test = config
            .resolve_file(&prior_abs, &path_extension(&prior_abs))
            .in_tests;
        return current_is_test && prior_is_test;
    }
    current_is_test
}

fn has_non_regular_mode(entry: &GitDiffEntry) -> bool {
    if entry.kind == GitChangeKind::TypeChanged {
        return true;
    }
    let prior_bad =
        entry.prior_mode != "000000" && !REGULAR_MODES.contains(&entry.prior_mode.as_str());
    let next_bad =
        entry.next_mode != "000000" && !REGULAR_MODES.contains(&entry.next_mode.as_str());
    prior_bad || next_bad
}

fn is_non_regular_on_disk(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(metadata) => metadata.file_type().is_symlink() || !metadata.file_type().is_file(),
        Err(_) => true,
    }
}

fn decode_utf8_if_text(bytes: &[u8]) -> Option<&str> {
    if bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

fn sort_report_sections(
    changed_symbols: &mut Vec<ChangedSymbol>,
    impacted_files: &mut Vec<ImpactedFile>,
    non_impacted_files: &mut Vec<NonImpactedFile>,
    off_diff_callers: &mut Vec<ImporterOutput>,
) {
    changed_symbols.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.line.cmp(&right.line))
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.in_tests.cmp(&right.in_tests))
    });
    changed_symbols.dedup();
    impacted_files.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.role.cmp(&right.role))
            .then_with(|| left.reason.cmp(&right.reason))
    });
    impacted_files.dedup();
    non_impacted_files.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.reason.cmp(&right.reason))
    });
    non_impacted_files.dedup();
    off_diff_callers.sort_by(|left, right| {
        left.target
            .cmp(&right.target)
            .then_with(|| left.caller.cmp(&right.caller))
            .then_with(|| left.line.cmp(&right.line))
            .then_with(|| left.module.cmp(&right.module))
            .then_with(|| left.symbol.cmp(&right.symbol))
    });
    off_diff_callers.dedup();
}
