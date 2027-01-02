use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;

use tree_sitter::{Node, Tree};

use crate::parsers::embedded_scripts::{extract_embedded_units_with_spans, is_markup_extension};
use crate::parsers::{
    is_comment_kind, lint_language_for, parse_source, path_extension,
    resolve_source_units_with_parser, ParserKind, SourceUnit,
};

use super::local_rename::is_pure_local_rename;
use super::symbols::{diff_unit_symbols, ParsedUnitRef, UnitSymbolDiff};
use super::ChangedSymbol;

pub enum SourceClassification {
    CommentsOrFormatting,
    LocalRename,
    ParseError,
    UnsupportedFile,
    AstChanged(AstChangeDetail),
}

pub struct AstChangeDetail {
    pub changed_symbols: Vec<ChangedSymbol>,
    pub extra_caller_symbols: HashSet<String>,
    pub module_level_changed: bool,
    pub only_inline_rust_tests_changed: bool,
}

pub fn classify_source_change(
    relative_path: &str,
    before_text: &str,
    after_text: &str,
    parser_override: Option<ParserKind>,
    file_in_tests: bool,
) -> SourceClassification {
    let path = Path::new(relative_path);
    let extension = path_extension(path);
    if parser_override.is_none() && is_markup_extension(&extension) {
        return classify_embedded_markup(
            relative_path,
            &extension,
            before_text,
            after_text,
            file_in_tests,
        );
    }
    let before_units = resolve_source_units_with_parser(path, before_text, parser_override);
    let after_units = resolve_source_units_with_parser(path, after_text, parser_override);
    if before_units.is_empty() && after_units.is_empty() {
        return SourceClassification::UnsupportedFile;
    }
    classify_unit_pairs(relative_path, &before_units, &after_units, file_in_tests)
}

fn classify_embedded_markup(
    relative_path: &str,
    extension: &str,
    before_text: &str,
    after_text: &str,
    file_in_tests: bool,
) -> SourceClassification {
    let before_spans = extract_embedded_units_with_spans(extension, before_text);
    let after_spans = extract_embedded_units_with_spans(extension, after_text);
    if before_spans.is_empty() && after_spans.is_empty() {
        return SourceClassification::AstChanged(fail_closed_ast_change());
    }
    let markup_unchanged =
        is_non_script_markup_equal(before_text, &before_spans, after_text, &after_spans);
    let before_units: Vec<SourceUnit> = before_spans.into_iter().map(|(unit, _)| unit).collect();
    let after_units: Vec<SourceUnit> = after_spans.into_iter().map(|(unit, _)| unit).collect();
    if !markup_unchanged {
        return classify_markup_with_changed_template(
            relative_path,
            &before_units,
            &after_units,
            file_in_tests,
        );
    }
    classify_unit_pairs(relative_path, &before_units, &after_units, file_in_tests)
}

fn classify_markup_with_changed_template(
    relative_path: &str,
    before_units: &[SourceUnit],
    after_units: &[SourceUnit],
    file_in_tests: bool,
) -> SourceClassification {
    if !is_unit_slice_syntactically_valid(before_units)
        || !is_unit_slice_syntactically_valid(after_units)
    {
        return SourceClassification::ParseError;
    }
    let mut detail =
        match classify_unit_pairs(relative_path, before_units, after_units, file_in_tests) {
            SourceClassification::AstChanged(inner) => inner,
            SourceClassification::ParseError
            | SourceClassification::CommentsOrFormatting
            | SourceClassification::LocalRename
            | SourceClassification::UnsupportedFile => fail_closed_ast_change(),
        };
    detail.module_level_changed = true;
    detail.only_inline_rust_tests_changed = false;
    SourceClassification::AstChanged(detail)
}

fn is_unit_slice_syntactically_valid(units: &[SourceUnit]) -> bool {
    units.iter().all(|unit| {
        let language = lint_language_for(unit.kind);
        parse_source(language, &unit.code).is_some_and(|tree| !tree.root_node().has_error())
    })
}

fn fail_closed_ast_change() -> AstChangeDetail {
    AstChangeDetail {
        changed_symbols: Vec::new(),
        extra_caller_symbols: HashSet::new(),
        module_level_changed: true,
        only_inline_rust_tests_changed: false,
    }
}

fn is_non_script_markup_equal(
    before_text: &str,
    before_spans: &[(SourceUnit, Range<usize>)],
    after_text: &str,
    after_spans: &[(SourceUnit, Range<usize>)],
) -> bool {
    if before_spans.len() != after_spans.len() {
        return false;
    }
    let mut before_cursor = 0usize;
    let mut after_cursor = 0usize;
    for ((_, before_range), (_, after_range)) in before_spans.iter().zip(after_spans.iter()) {
        if before_text[before_cursor..before_range.start]
            != after_text[after_cursor..after_range.start]
        {
            return false;
        }
        before_cursor = before_range.end;
        after_cursor = after_range.end;
    }
    before_text[before_cursor..] == after_text[after_cursor..]
}

fn classify_unit_pairs(
    relative_path: &str,
    before_units: &[SourceUnit],
    after_units: &[SourceUnit],
    file_in_tests: bool,
) -> SourceClassification {
    let Some(parsed_pairs) = parse_unit_pairs(before_units, after_units) else {
        return SourceClassification::ParseError;
    };
    let mut any_differed = false;
    let mut all_local_renames = true;
    for pair in &parsed_pairs {
        let same_ast = is_node_equal_modulo_comments(
            pair.before_tree.root_node(),
            pair.before_unit.code.as_bytes(),
            pair.after_tree.root_node(),
            pair.after_unit.code.as_bytes(),
        );
        if same_ast {
            continue;
        }
        any_differed = true;
        let is_rename = is_pure_local_rename(
            pair.before_unit.kind,
            &pair.before_tree,
            pair.before_unit.code.as_bytes(),
            &pair.after_tree,
            pair.after_unit.code.as_bytes(),
        );
        if !is_rename {
            all_local_renames = false;
        }
    }
    if !any_differed {
        return SourceClassification::CommentsOrFormatting;
    }
    if all_local_renames {
        return SourceClassification::LocalRename;
    }
    SourceClassification::AstChanged(collect_ast_change_detail(
        relative_path,
        &parsed_pairs,
        file_in_tests,
    ))
}

struct ParsedUnitPair<'a> {
    before_unit: &'a SourceUnit,
    after_unit: &'a SourceUnit,
    before_tree: Tree,
    after_tree: Tree,
}

fn parse_unit_pairs<'a>(
    before_units: &'a [SourceUnit],
    after_units: &'a [SourceUnit],
) -> Option<Vec<ParsedUnitPair<'a>>> {
    if before_units.len() != after_units.len() {
        return None;
    }
    let mut pairs = Vec::with_capacity(before_units.len());
    for (before_unit, after_unit) in before_units.iter().zip(after_units.iter()) {
        if before_unit.kind != after_unit.kind {
            return None;
        }
        let language = lint_language_for(before_unit.kind);
        let before_tree = parse_source(language, &before_unit.code)?;
        let after_tree = parse_source(language, &after_unit.code)?;
        if before_tree.root_node().has_error() || after_tree.root_node().has_error() {
            return None;
        }
        pairs.push(ParsedUnitPair {
            before_unit,
            after_unit,
            before_tree,
            after_tree,
        });
    }
    Some(pairs)
}

fn collect_ast_change_detail(
    relative_path: &str,
    parsed_pairs: &[ParsedUnitPair<'_>],
    file_in_tests: bool,
) -> AstChangeDetail {
    let mut changed_symbols = Vec::new();
    let mut extra_caller_symbols = HashSet::new();
    let mut module_level_changed = false;
    let mut all_rust = !parsed_pairs.is_empty();
    for pair in parsed_pairs {
        if pair.before_unit.kind != ParserKind::Rust {
            all_rust = false;
        }
        let before_ref = ParsedUnitRef {
            unit: pair.before_unit,
            tree: &pair.before_tree,
        };
        let after_ref = ParsedUnitRef {
            unit: pair.after_unit,
            tree: &pair.after_tree,
        };
        let UnitSymbolDiff {
            changed_symbols: unit_symbols,
            extra_caller_symbols: unit_extra,
            module_level_changed: unit_mod_changed,
        } = diff_unit_symbols(relative_path, &before_ref, &after_ref, file_in_tests);
        changed_symbols.extend(unit_symbols);
        extra_caller_symbols.extend(unit_extra);
        if unit_mod_changed {
            module_level_changed = true;
        }
    }
    let only_inline_rust_tests_changed = all_rust
        && !file_in_tests
        && !module_level_changed
        && !changed_symbols.is_empty()
        && changed_symbols.iter().all(|symbol| symbol.in_tests);
    AstChangeDetail {
        changed_symbols,
        extra_caller_symbols,
        module_level_changed,
        only_inline_rust_tests_changed,
    }
}

const TRAILING_COMMA_FORMATTING_KINDS: &[&str] = &[
    "parameters",
    "argument_list",
    "list",
    "dictionary",
    "set",
    "import_from_statement",
    "formal_parameters",
    "arguments",
    "object",
    "object_type",
    "named_imports",
    "export_clause",
    "enum_body",
    "field_declaration_list",
    "enum_variant_list",
    "field_initializer_list",
    "use_list",
    "match_block",
    "array_expression",
];

const ANGLE_TRAILING_COMMA_KINDS: &[&str] = &["type_parameters", "type_arguments"];

pub fn non_comment_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let mut children: Vec<Node<'_>> = node
        .children(&mut cursor)
        .filter(|child| !is_comment_kind(child.kind()))
        .collect();
    strip_trailing_formatting_comma(node.kind(), &mut children);
    children
}

fn strip_trailing_formatting_comma(parent_kind: &str, children: &mut Vec<Node<'_>>) {
    if parent_kind == "where_clause" {
        let len = children.len();
        if len >= 3 && children[len - 1].kind() == "," && children[len - 2].kind() != "," {
            children.pop();
        }
        return;
    }
    let len = children.len();
    if len < 4 {
        return;
    }
    let matches_closer = is_trailing_comma_closer(parent_kind, children[len - 1].kind());
    let prev_is_comma = children[len - 2].kind() == ",";
    let before_comma_is_item = !matches!(children[len - 3].kind(), "," | "(" | "[" | "{" | "<");
    if matches_closer && prev_is_comma && before_comma_is_item {
        children.remove(len - 2);
    }
}

fn is_trailing_comma_closer(parent_kind: &str, last_kind: &str) -> bool {
    if TRAILING_COMMA_FORMATTING_KINDS.contains(&parent_kind) {
        return matches!(last_kind, ")" | "]" | "}");
    }
    ANGLE_TRAILING_COMMA_KINDS.contains(&parent_kind) && last_kind == ">"
}

pub fn is_node_equal_modulo_comments(
    before_root: Node<'_>,
    before_bytes: &[u8],
    after_root: Node<'_>,
    after_bytes: &[u8],
) -> bool {
    let mut stack = vec![(before_root, after_root)];
    while let Some((before_node, after_node)) = stack.pop() {
        if before_node.kind() != after_node.kind() {
            return false;
        }
        let before_children = non_comment_children(before_node);
        let after_children = non_comment_children(after_node);
        if before_children.len() != after_children.len() {
            return false;
        }
        if before_children.is_empty() {
            if !is_empty_or_matching_leaf(before_node, before_bytes, after_node, after_bytes) {
                return false;
            }
            continue;
        }
        for pair in before_children.into_iter().zip(after_children) {
            stack.push(pair);
        }
    }
    true
}

pub fn is_node_slice_equal_modulo_comments(
    before_nodes: &[Node<'_>],
    before_bytes: &[u8],
    after_nodes: &[Node<'_>],
    after_bytes: &[u8],
) -> bool {
    if before_nodes.len() != after_nodes.len() {
        return false;
    }
    before_nodes
        .iter()
        .zip(after_nodes.iter())
        .all(|(&before_node, &after_node)| {
            is_node_equal_modulo_comments(before_node, before_bytes, after_node, after_bytes)
        })
}

fn is_empty_or_matching_leaf(
    before_node: Node<'_>,
    before_bytes: &[u8],
    after_node: Node<'_>,
    after_bytes: &[u8],
) -> bool {
    if before_node.child_count() > 0 || after_node.child_count() > 0 {
        return true;
    }
    before_node.utf8_text(before_bytes).ok() == after_node.utf8_text(after_bytes).ok()
}
