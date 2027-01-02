use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use crate::config::LintConfig;
use crate::discover::importer_lookup::ImporterOutput;
use crate::engine::FilePolicy;
use crate::file_discovery::{normalize_match_path, read_utf8_if_text};
use crate::parsers::embedded_scripts::is_markup_extension;
use crate::parsers::{
    is_comment_kind, is_supported_code_file, lint_language_for, parse_source, path_extension,
    resolve_source_units, ParserKind,
};
use crate::reference_graph::{ImporterHit, ReferenceGraph};
use crate::rules::ref_scan::{for_each_braced_ident, is_inside_macro};

use super::ImpactedFile;

pub struct CallerLookupTarget {
    pub lookup_paths: Vec<PathBuf>,
    pub filter_symbols: Option<HashSet<String>>,
}

struct CallerCacheEntry {
    tokens: Option<HashSet<String>>,
    wildcard_reexport_lines: HashSet<usize>,
}

pub fn resolve_off_diff_callers(
    canonical_root: &Path,
    config: &LintConfig,
    excluded_callers: &HashSet<PathBuf>,
    targets: &[CallerLookupTarget],
) -> io::Result<(Vec<ImporterOutput>, Vec<ImpactedFile>)> {
    if targets.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let graph = ReferenceGraph::build(canonical_root, &config.excludes)?;
    let lookup_sets = build_lookup_sets(&graph, targets);
    if lookup_sets.target_paths.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let raw_hits = graph
        .find_importers_for_relative_paths(&lookup_sets.target_paths, &lookup_sets.virtual_files);
    let mut cache: HashMap<PathBuf, CallerCacheEntry> = HashMap::new();
    let mut kept_hits = Vec::new();
    let mut caller_reasons: BTreeMap<PathBuf, &'static str> = BTreeMap::new();
    for hit in raw_hits {
        if excluded_callers.contains(&hit.caller) {
            continue;
        }
        let Some(filter_opt) = lookup_sets.target_filters.get(&hit.target) else {
            continue;
        };
        let Some(reason) =
            evaluate_caller_hit(canonical_root, &hit, filter_opt.as_ref(), &mut cache)
        else {
            continue;
        };
        update_caller_reason(&mut caller_reasons, hit.caller.clone(), reason);
        kept_hits.push(ImporterOutput::from(hit));
    }
    let caller_files = build_caller_impacted_files(canonical_root, config, caller_reasons);
    Ok((kept_hits, caller_files))
}

struct LookupSets {
    target_paths: HashSet<PathBuf>,
    virtual_files: HashSet<PathBuf>,
    target_filters: HashMap<PathBuf, Option<HashSet<String>>>,
}

fn build_lookup_sets(graph: &ReferenceGraph, targets: &[CallerLookupTarget]) -> LookupSets {
    let mut target_paths = HashSet::new();
    let mut virtual_files = HashSet::new();
    let mut target_filters: HashMap<PathBuf, Option<HashSet<String>>> = HashMap::new();
    for target in targets {
        for lookup_path in &target.lookup_paths {
            if !is_supported_code_file(lookup_path) {
                continue;
            }
            target_paths.insert(lookup_path.clone());
            if !graph.has_tracked_file(lookup_path) {
                virtual_files.insert(lookup_path.clone());
            }
            merge_target_filter(
                &mut target_filters,
                lookup_path.clone(),
                &target.filter_symbols,
            );
        }
    }
    LookupSets {
        target_paths,
        virtual_files,
        target_filters,
    }
}

fn merge_target_filter(
    filters: &mut HashMap<PathBuf, Option<HashSet<String>>>,
    path: PathBuf,
    incoming: &Option<HashSet<String>>,
) {
    match filters.get_mut(&path) {
        None => {
            filters.insert(path, incoming.clone());
        }
        Some(existing) => {
            if incoming.is_none() {
                *existing = None;
            } else if let (Some(existing_set), Some(new_set)) = (existing.as_mut(), incoming) {
                existing_set.extend(new_set.iter().cloned());
            }
        }
    }
}

fn evaluate_caller_hit(
    canonical_root: &Path,
    hit: &ImporterHit,
    filter_symbols: Option<&HashSet<String>>,
    cache: &mut HashMap<PathBuf, CallerCacheEntry>,
) -> Option<&'static str> {
    let Some(symbol_set) = filter_symbols else {
        return Some("imports_modified_file");
    };
    if let Some(symbol_name) = hit.symbol.as_deref() {
        if symbol_set.contains(symbol_name) || matches_rust_module_symbol(hit, symbol_set) {
            return Some("imports_changed_symbol");
        }
        if !is_target_module_name(&hit.target, symbol_name) {
            return None;
        }
    }
    let matches_whole_module =
        has_matching_caller_symbol(canonical_root, &hit.caller, hit.line, symbol_set, cache);
    matches_whole_module.then_some("imports_changed_symbol")
}

fn matches_rust_module_symbol(hit: &ImporterHit, symbol_set: &HashSet<String>) -> bool {
    if path_extension(&hit.target) != "rs" {
        return false;
    }
    let segments: Vec<&str> = hit
        .module
        .split("::")
        .filter(|segment| !segment.is_empty())
        .collect();
    let target_module = target_module_stem(&hit.target);
    let start_index = target_module
        .and_then(|name| segments.iter().rposition(|&segment| segment == name))
        .map_or(0, |position| position + 1);
    segments[start_index..]
        .iter()
        .filter(|&&segment| !matches!(segment, "crate" | "self" | "super"))
        .any(|&segment| symbol_set.contains(segment))
}

fn is_target_module_name(target: &Path, symbol_name: &str) -> bool {
    target_module_stem(target).is_some_and(|stem| stem == symbol_name)
}

fn target_module_stem(target: &Path) -> Option<&str> {
    let stem = target.file_stem().and_then(|name| name.to_str())?;
    if matches!(stem, "__init__" | "mod" | "index") {
        return target
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str());
    }
    Some(stem)
}

fn update_caller_reason(
    caller_reasons: &mut BTreeMap<PathBuf, &'static str>,
    caller: PathBuf,
    reason: &'static str,
) {
    match caller_reasons.get_mut(&caller) {
        Some(existing) => {
            if reason == "imports_modified_file" {
                *existing = reason;
            }
        }
        None => {
            caller_reasons.insert(caller, reason);
        }
    }
}

fn build_caller_impacted_files(
    canonical_root: &Path,
    config: &LintConfig,
    caller_reasons: BTreeMap<PathBuf, &'static str>,
) -> Vec<ImpactedFile> {
    caller_reasons
        .into_iter()
        .map(|(caller_rel, reason)| {
            let abs_path = canonical_root.join(&caller_rel);
            let extension = path_extension(&abs_path);
            let is_test = config.resolve_file(&abs_path, &extension).in_tests;
            ImpactedFile {
                path: normalize_match_path(&caller_rel),
                role: "caller".to_string(),
                reason: reason.to_string(),
                is_test,
            }
        })
        .collect()
}

fn has_matching_caller_symbol(
    canonical_root: &Path,
    caller_rel: &Path,
    import_line: usize,
    symbol_set: &HashSet<String>,
    cache: &mut HashMap<PathBuf, CallerCacheEntry>,
) -> bool {
    let entry = cache
        .entry(caller_rel.to_path_buf())
        .or_insert_with(|| scan_caller_file(&canonical_root.join(caller_rel)));
    if entry.wildcard_reexport_lines.contains(&import_line) {
        return true;
    }
    let Some(ref tokens) = entry.tokens else {
        return true;
    };
    symbol_set.iter().any(|symbol| tokens.contains(symbol))
}

fn scan_caller_file(abs_path: &Path) -> CallerCacheEntry {
    if is_markup_extension(&path_extension(abs_path)) {
        return CallerCacheEntry {
            tokens: None,
            wildcard_reexport_lines: HashSet::new(),
        };
    }
    let Ok(Some(source)) = read_utf8_if_text(abs_path) else {
        return CallerCacheEntry {
            tokens: None,
            wildcard_reexport_lines: HashSet::new(),
        };
    };
    let units = resolve_source_units(abs_path, &source);
    if units.is_empty() {
        return CallerCacheEntry {
            tokens: None,
            wildcard_reexport_lines: HashSet::new(),
        };
    }
    let mut scan_state = CallerScanState {
        tokens: HashSet::new(),
        wildcard_reexport_lines: HashSet::new(),
    };
    for unit in units {
        let language = lint_language_for(unit.kind);
        let Some(tree) = parse_source(language, &unit.code) else {
            return CallerCacheEntry {
                tokens: None,
                wildcard_reexport_lines: scan_state.wildcard_reexport_lines,
            };
        };
        if tree.root_node().has_error() {
            return CallerCacheEntry {
                tokens: None,
                wildcard_reexport_lines: scan_state.wildcard_reexport_lines,
            };
        }
        collect_unit_tokens(&unit, tree.root_node(), &mut scan_state);
    }
    CallerCacheEntry {
        tokens: Some(scan_state.tokens),
        wildcard_reexport_lines: scan_state.wildcard_reexport_lines,
    }
}

struct CallerScanState {
    tokens: HashSet<String>,
    wildcard_reexport_lines: HashSet<usize>,
}

fn collect_unit_tokens(
    unit: &crate::parsers::SourceUnit,
    root: tree_sitter::Node<'_>,
    scan_state: &mut CallerScanState,
) {
    let bytes = unit.code.as_bytes();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if is_comment_kind(node.kind()) {
            continue;
        }
        if is_wildcard_reexport(unit.kind, node, bytes) {
            scan_state
                .wildcard_reexport_lines
                .insert(node.start_position().row + 1 + unit.line_offset);
        }
        record_token_node(unit.kind, node, bytes, &mut scan_state.tokens);
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

fn record_token_node(
    kind: ParserKind,
    node: tree_sitter::Node<'_>,
    bytes: &[u8],
    tokens: &mut HashSet<String>,
) {
    if matches!(
        node.kind(),
        "identifier"
            | "property_identifier"
            | "field_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "shorthand_field_identifier"
            | "type_identifier"
    ) {
        if let Ok(text) = node.utf8_text(bytes) {
            tokens.insert(text.to_string());
        }
        return;
    }
    if kind == ParserKind::Rust
        && matches!(node.kind(), "string_literal" | "raw_string_literal")
        && is_inside_macro(node)
    {
        if let Ok(raw) = node.utf8_text(bytes) {
            for_each_braced_ident(raw, &mut |ident| {
                tokens.insert(ident.to_string());
            });
        }
    }
}

fn is_wildcard_reexport(kind: ParserKind, node: tree_sitter::Node<'_>, bytes: &[u8]) -> bool {
    match kind {
        ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript => {
            node.kind() == "export_statement"
                && node.child_by_field_name("source").is_some()
                && node
                    .utf8_text(bytes)
                    .ok()
                    .is_some_and(|text| text.contains('*'))
        }
        ParserKind::Rust => {
            node.kind() == "use_declaration"
                && node
                    .utf8_text(bytes)
                    .ok()
                    .is_some_and(|text| text.trim_start().starts_with("pub") && text.contains('*'))
        }
        ParserKind::Python => false,
    }
}
