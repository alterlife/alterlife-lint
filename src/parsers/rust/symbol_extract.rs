use tree_sitter::Node;

use crate::parsers::rust::syntax_checks::is_test_module;
use crate::parsers::symbol_sink::{field_text, node_text, IndexSink};

const RUST_SYMBOL_KINDS: &[(&str, &str)] = &[
    ("function_item", "function"),
    ("struct_item", "struct"),
    ("enum_item", "enum"),
    ("trait_item", "trait"),
    ("type_item", "type"),
    ("const_item", "const"),
];

pub(super) fn extract_ast(root: Node<'_>, sink: &mut IndexSink<'_>) {
    visit_rust_node(root, sink);
}

fn visit_rust_node(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if node.kind() == "use_declaration" {
        extract_use_decl(node, sink);
        return;
    }
    if node.kind() == "mod_item" {
        extract_external_mod(node, sink);
    }
    let previous_in_tests = sink.in_tests;
    if is_test_module(node, sink.bytes) {
        sink.in_tests = true;
    }
    if let Some(sym_kind) = rust_symbol_kind(node.kind()) {
        sink.push_named_symbol(node, sym_kind);
    }
    let is_inline_mod = node.kind() == "mod_item" && node.child_by_field_name("body").is_some();
    if is_inline_mod {
        sink.inline_mod_depth += 1;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_rust_node(child, sink);
    }
    if is_inline_mod {
        sink.inline_mod_depth -= 1;
    }
    sink.in_tests = previous_in_tests;
}

fn rust_symbol_kind(node_kind: &str) -> Option<&'static str> {
    RUST_SYMBOL_KINDS
        .iter()
        .find(|&&(raw, _)| raw == node_kind)
        .map(|&(_, mapped)| mapped)
}

fn extract_use_decl(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if let Some(argument) = node.child_by_field_name("argument") {
        let line = node.start_position().row + 1 + sink.line_offset;
        extract_use_tree(argument, sink, "", line);
    }
}

fn extract_external_mod(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if node.child_by_field_name("body").is_some() {
        return;
    }
    if let Some(name) = field_text(node, "name", sink.bytes) {
        let line = node.start_position().row + 1 + sink.line_offset;
        sink.push_mod_decl(name.to_string(), line);
    }
}

fn extract_use_tree(node: Node<'_>, sink: &mut IndexSink<'_>, prefix: &str, line: usize) {
    match node.kind() {
        "scoped_use_list" => extract_scoped_use_list(node, sink, prefix, line),
        "use_list" => extract_use_list(node, sink, prefix, line),
        "use_as_clause" => {
            if let Some(path_node) = node.child_by_field_name("path") {
                extract_use_tree(path_node, sink, prefix, line);
            }
        }
        _ => extract_leaf_use_tree(node, sink, prefix, line),
    }
}

fn extract_leaf_use_tree(node: Node<'_>, sink: &mut IndexSink<'_>, prefix: &str, line: usize) {
    match node.kind() {
        "use_wildcard" => extract_wildcard_use(node, sink, prefix, line),
        "scoped_identifier" => {
            let full = join_rust_path(prefix, node_text(node, sink.bytes).unwrap_or(""));
            push_scoped_import(&full, line, sink);
        }
        "identifier" | "self" | "crate" | "super" => {
            push_leaf_segment(
                node_text(node, sink.bytes).unwrap_or(""),
                prefix,
                line,
                sink,
            );
        }
        _ => {}
    }
}

fn extract_scoped_use_list(node: Node<'_>, sink: &mut IndexSink<'_>, prefix: &str, line: usize) {
    let next_prefix = match field_text(node, "path", sink.bytes) {
        Some(path_part) => join_rust_path(prefix, path_part),
        None => prefix.to_string(),
    };
    if let Some(list) = node.child_by_field_name("list") {
        extract_use_list(list, sink, &next_prefix, line);
    }
}

fn extract_use_list(node: Node<'_>, sink: &mut IndexSink<'_>, prefix: &str, line: usize) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        extract_use_tree(child, sink, prefix, line);
    }
}

fn extract_wildcard_use(node: Node<'_>, sink: &mut IndexSink<'_>, prefix: &str, line: usize) {
    let part = node
        .named_child(0)
        .and_then(|child| node_text(child, sink.bytes))
        .unwrap_or("");
    let module = join_rust_path(prefix, part);
    if !module.is_empty() {
        sink.push_import(module, None, line);
    }
}

fn push_scoped_import(full: &str, line: usize, sink: &mut IndexSink<'_>) {
    if let Some((module, symbol)) = full.rsplit_once("::") {
        sink.push_import(module.to_string(), Some(symbol.to_string()), line);
        return;
    }
    if !full.is_empty() {
        sink.push_import(full.to_string(), None, line);
    }
}

fn push_leaf_segment(segment: &str, prefix: &str, line: usize, sink: &mut IndexSink<'_>) {
    if segment.is_empty() {
        return;
    }
    if segment == "self" {
        if !prefix.is_empty() {
            sink.push_import(prefix.to_string(), None, line);
        }
        return;
    }
    if prefix.is_empty() {
        sink.push_import(segment.to_string(), None, line);
        return;
    }
    sink.push_import(prefix.to_string(), Some(segment.to_string()), line);
}

fn join_rust_path(prefix: &str, suffix: &str) -> String {
    match (prefix.is_empty(), suffix.is_empty()) {
        (true, _) => suffix.to_string(),
        (_, true) => prefix.to_string(),
        (false, false) => format!("{prefix}::{suffix}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_source;
    use crate::parsers::rust::RUST;

    #[test]
    fn extracts_use_trees_mods_and_top_level_rust_symbols() {
        let source = "\
use std::collections::{HashMap, self};
use crate::lint::*;
use anyhow::Result as AnyResult;
mod sibling;
mod inner {
    use self::nested_helper;
    pub fn inner_fn() {}
}
use crate::after;
pub struct Engine;
pub enum Mode { Fast }
pub trait Runner {}
pub type Alias = usize;
pub const LIMIT: usize = 8;
";
        let tree = parse_source(&RUST, source).unwrap();
        let mut sink = IndexSink::new(source.as_bytes(), 0);
        extract_ast(tree.root_node(), &mut sink);

        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "std::collections"
                && import_entry.symbol.as_deref() == Some("HashMap")
                && !import_entry.is_mod_decl
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "std::collections"
                && import_entry.symbol.is_none()
                && !import_entry.is_mod_decl
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "crate::lint"
                && import_entry.symbol.is_none()
                && !import_entry.is_mod_decl
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "anyhow"
                && import_entry.symbol.as_deref() == Some("Result")
                && !import_entry.is_mod_decl
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "sibling"
                && import_entry.is_mod_decl
                && import_entry.inline_mod_depth == 0
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "self"
                && import_entry.symbol.as_deref() == Some("nested_helper")
                && !import_entry.is_mod_decl
                && import_entry.inline_mod_depth == 1
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "crate"
                && import_entry.symbol.as_deref() == Some("after")
                && !import_entry.is_mod_decl
                && import_entry.inline_mod_depth == 0
        }));
        assert!(!sink
            .imports
            .iter()
            .any(|import_entry| import_entry.module == "inner"));
        assert_eq!(sink.symbols.len(), 6);
        assert!(sink.symbols.iter().all(|symbol| symbol.ast_hash.is_empty()));
    }
}
