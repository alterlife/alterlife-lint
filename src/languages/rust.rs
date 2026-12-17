use tree_sitter::{Language, Node};

use crate::index::{field_text, node_text, IndexSink};

use super::{Analyzer, SyntaxKinds};

/// Rust language analyzer: `use`/item extraction, safety checks, `#[cfg(test)]` & bindings.
pub struct Rust;

pub static RUST: Rust = Rust;

pub const RUST_SYNTAX: SyntaxKinds = SyntaxKinds {
    functions: &["function_item", "closure_expression"],
    statements: &[
        "expression_statement",
        "let_declaration",
        "if_expression",
        "for_expression",
        "while_expression",
        "match_expression",
    ],
    branches: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "match_arm",
    ],
    nesting: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "match_expression",
    ],
    exits: &[
        "return_expression",
        "break_expression",
        "continue_expression",
    ],
    blocks: &["block"],
    loops: &["for_expression"],
    logical_operators: &[],
    logical_operator_tokens: &["&&", "||"],
};

const RUST_SYMBOL_KINDS: &[(&str, &str)] = &[
    ("function_item", "function"),
    ("struct_item", "struct"),
    ("enum_item", "enum"),
    ("trait_item", "trait"),
    ("type_item", "type"),
    ("const_item", "const"),
];

impl Analyzer for Rust {
    fn grammar(&self) -> Language {
        tree_sitter_rust::LANGUAGE.into()
    }

    fn syntax(&self) -> &'static SyntaxKinds {
        &RUST_SYNTAX
    }

    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        visit_rust_node(root, sink);
    }

    fn has_boolean_return(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        if let Some(ret_node) = node.child_by_field_name("return_type") {
            return ret_node
                .utf8_text(bytes)
                .ok()
                .is_some_and(|raw| raw.trim().trim_start_matches("->").trim() == "bool");
        }
        node.kind() == "function_item"
            && node
                .utf8_text(bytes)
                .ok()
                .and_then(|raw| raw.split('{').next())
                .is_some_and(|sig| sig.trim_end().ends_with("-> bool"))
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        if parent.kind() == "mut_pattern" {
            return parent
                .named_child(0)
                .is_some_and(|target| target.id() == node.id());
        }
        matches!(
            parent.kind(),
            "let_declaration"
                | "parameter"
                | "function_item"
                | "struct_item"
                | "enum_item"
                | "trait_item"
                | "const_item"
                | "type_item"
        ) && parent
            .child_by_field_name("pattern")
            .or_else(|| parent.child_by_field_name("name"))
            .is_some_and(|target| target.id() == node.id())
    }

    fn is_self_param(&self, param: Node<'_>, _bytes: &[u8]) -> bool {
        param.kind() == "self_parameter"
    }

    fn is_debug_print(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        node.kind() == "macro_invocation"
            && node
                .child_by_field_name("macro")
                .and_then(|mac_node| mac_node.utf8_text(bytes).ok())
                == Some("dbg")
    }

    fn check_safety(&self, node: Node<'_>, bytes: &[u8]) -> Option<(&'static str, &'static str)> {
        if node.kind() == "unsafe_block" {
            return Some(("no-unsafe", "unsafe block is disallowed"));
        }
        if node.kind() == "function_item" && is_unsafe_rust_fn(node, bytes) {
            return Some(("no-unsafe", "unsafe fn is disallowed"));
        }
        if is_unwrap_call(node, bytes) {
            return Some(("no-unwrap", ".unwrap() is disallowed outside tests"));
        }
        None
    }

    fn is_statement_exit_if(&self, node: Node<'_>) -> bool {
        if node.kind() != "if_expression" {
            return false;
        }
        let Some(parent) = node.parent() else {
            return false;
        };
        if parent.kind() == "expression_statement" {
            return true;
        }
        parent.kind() == "block" && node.next_named_sibling().is_some()
    }

    fn is_test_module(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        if node.kind() != "mod_item" {
            return false;
        }
        let mut prev = node.prev_sibling();
        while let Some(sib) = prev {
            if sib.kind() != "attribute_item" {
                break;
            }
            if sib
                .utf8_text(bytes)
                .is_ok_and(|text| text.contains("cfg(test)"))
            {
                return true;
            }
            prev = sib.prev_sibling();
        }
        false
    }
}

fn is_unsafe_rust_fn(node: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = node.walk();
    let is_unsafe = node.children(&mut cursor).any(|child| {
        child.kind() == "function_modifiers"
            && child
                .utf8_text(bytes)
                .is_ok_and(|text| text.contains("unsafe"))
    });
    is_unsafe
}

fn is_unwrap_call(node: Node<'_>, bytes: &[u8]) -> bool {
    if node.kind() != "call_expression" {
        return false;
    }
    let Some(func) = node.child_by_field_name("function") else {
        return false;
    };
    if func.kind() != "field_expression" {
        return false;
    }
    func.child_by_field_name("field")
        .and_then(|field| field.utf8_text(bytes).ok())
        == Some("unwrap")
}

fn visit_rust_node(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if node.kind() == "use_declaration" {
        extract_use_decl(node, sink);
        return;
    }
    if node.kind() == "mod_item" {
        extract_external_mod(node, sink);
    }
    if let Some(sym_kind) = rust_symbol_kind(node.kind()) {
        sink.push_named_symbol(node, sym_kind);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_rust_node(child, sink);
    }
}

fn rust_symbol_kind(node_kind: &str) -> Option<&'static str> {
    RUST_SYMBOL_KINDS
        .iter()
        .find(|&&(raw, _)| raw == node_kind)
        .map(|&(_, mapped)| mapped)
}

fn extract_use_decl(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if let Some(arg) = node.child_by_field_name("argument") {
        let line = node.start_position().row + 1 + sink.line_offset;
        extract_use_tree(arg, sink, "", line);
    }
}

fn extract_external_mod(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if node.child_by_field_name("body").is_some() {
        return;
    }
    if let Some(name) = field_text(node, "name", sink.bytes) {
        let line = node.start_position().row + 1 + sink.line_offset;
        sink.push_import(name.to_string(), None, line);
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

fn push_leaf_segment(seg: &str, prefix: &str, line: usize, sink: &mut IndexSink<'_>) {
    if seg.is_empty() {
        return;
    }
    if seg == "self" {
        if !prefix.is_empty() {
            sink.push_import(prefix.to_string(), None, line);
        }
        return;
    }
    if prefix.is_empty() {
        sink.push_import(seg.to_string(), None, line);
        return;
    }
    sink.push_import(prefix.to_string(), Some(seg.to_string()), line);
}

fn join_rust_path(prefix: &str, suffix: &str) -> String {
    match (prefix.is_empty(), suffix.is_empty()) {
        (true, _) => suffix.to_string(),
        (_, true) => prefix.to_string(),
        (false, false) => format!("{prefix}::{suffix}"),
    }
}
