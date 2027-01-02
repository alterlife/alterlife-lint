use std::collections::BTreeMap;

use tree_sitter::Node;

use crate::parsers::symbol_sink::{field_text, node_text};

use super::ast_compare::{is_node_slice_equal_modulo_comments, non_comment_children};
use super::symbols::{ExtractState, ExtractedSymbol, RustTestMod, SymbolKey};
use super::ChangedSymbol;

pub fn extract_rust_container<'a>(
    container: Node<'a>,
    scope_prefix: Option<&str>,
    state: &mut ExtractState<'a>,
) {
    let mut pending_attrs: Vec<Node<'a>> = Vec::new();
    for child in non_comment_children(container) {
        if child.kind() == "attribute_item" {
            pending_attrs.push(child);
            continue;
        }
        if matches!(child.kind(), "{" | "}") {
            pending_attrs.clear();
            continue;
        }
        let mut item_nodes = std::mem::take(&mut pending_attrs);
        item_nodes.push(child);
        visit_rust_item(child, item_nodes, scope_prefix, state);
    }
    if !state.in_tests {
        state.out.module_items.extend(pending_attrs);
    }
}

pub struct TestModSlice<'a> {
    pub mods: &'a [RustTestMod<'a>],
    pub bytes: &'a [u8],
}

pub fn append_changed_rust_test_mods(
    relative_path: &str,
    before: &TestModSlice<'_>,
    after: &TestModSlice<'_>,
    changed_symbols: &mut Vec<ChangedSymbol>,
) {
    let before_map = group_test_mods(before.mods);
    let after_map = group_test_mods(after.mods);
    let mut names = BTreeMap::new();
    for name in before_map.keys().chain(after_map.keys()) {
        names.insert(name.clone(), ());
    }
    for name in names.into_keys() {
        let before_group = before_map.get(&name).map(Vec::as_slice).unwrap_or(&[]);
        let after_group = after_map.get(&name).map(Vec::as_slice).unwrap_or(&[]);
        if is_test_mod_group_equal(before_group, before.bytes, after_group, after.bytes) {
            continue;
        }
        let line = after_group
            .first()
            .or_else(|| before_group.first())
            .map_or(1, |entry| entry.line);
        changed_symbols.push(ChangedSymbol {
            path: relative_path.to_string(),
            name,
            kind: "mod".to_string(),
            line,
            in_tests: true,
        });
    }
}

fn is_test_mod_group_equal(
    before_group: &[&RustTestMod<'_>],
    before_bytes: &[u8],
    after_group: &[&RustTestMod<'_>],
    after_bytes: &[u8],
) -> bool {
    before_group.len() == after_group.len()
        && before_group
            .iter()
            .zip(after_group.iter())
            .all(|(left, right)| {
                is_node_slice_equal_modulo_comments(
                    &left.nodes,
                    before_bytes,
                    &right.nodes,
                    after_bytes,
                )
            })
}

fn group_test_mods<'a>(mods: &'a [RustTestMod<'a>]) -> BTreeMap<String, Vec<&'a RustTestMod<'a>>> {
    let mut grouped: BTreeMap<String, Vec<&'a RustTestMod<'a>>> = BTreeMap::new();
    for entry in mods {
        grouped.entry(entry.name.clone()).or_default().push(entry);
    }
    grouped
}

fn visit_rust_item<'a>(
    node: Node<'a>,
    item_nodes: Vec<Node<'a>>,
    scope_prefix: Option<&str>,
    state: &mut ExtractState<'a>,
) {
    if node.kind() == "mod_item" {
        visit_rust_mod(node, item_nodes, scope_prefix, state);
        return;
    }
    if node.kind() == "impl_item" {
        visit_rust_impl(node, item_nodes, scope_prefix, state);
        return;
    }
    if let Some(kind_label) = rust_symbol_kind(node.kind()) {
        if let Some(name) = field_text(node, "name", state.bytes) {
            let extra_caller_symbols = if state.in_tests {
                Vec::new()
            } else {
                inline_mod_segments(scope_prefix)
            };
            state.out.symbols.push(ExtractedSymbol {
                key: SymbolKey {
                    container: scope_prefix.map(str::to_string),
                    name: name.to_string(),
                    kind: kind_label.to_string(),
                    in_tests: state.in_tests,
                },
                line: node.start_position().row + 1 + state.line_offset,
                nodes: item_nodes,
                extra_caller_symbols,
                declaration_tag: None,
                is_default_export: false,
            });
            return;
        }
    }
    if !state.in_tests {
        state.out.module_items.extend(item_nodes);
    }
}

fn visit_rust_mod<'a>(
    mod_node: Node<'a>,
    item_nodes: Vec<Node<'a>>,
    scope_prefix: Option<&str>,
    state: &mut ExtractState<'a>,
) {
    let is_test_mod = state.in_tests || state.language.is_test_module(mod_node, state.bytes);
    let mod_name = field_text(mod_node, "name", state.bytes).unwrap_or("mod");
    let next_scope = match scope_prefix {
        Some(prefix) => format!("{prefix}::{mod_name}"),
        None => mod_name.to_string(),
    };
    if is_test_mod {
        state.out.rust_test_mods.push(RustTestMod {
            name: mod_name.to_string(),
            line: mod_node.start_position().row + 1 + state.line_offset,
            nodes: item_nodes,
        });
        if let Some(body) = mod_node.child_by_field_name("body") {
            let prev_in_tests = state.in_tests;
            state.in_tests = true;
            extract_rust_container(body, Some(&next_scope), state);
            state.in_tests = prev_in_tests;
        }
        return;
    }
    if let Some(body) = mod_node.child_by_field_name("body") {
        record_rust_item_header(mod_node, body, item_nodes, state);
        extract_rust_container(body, Some(&next_scope), state);
    } else {
        state.out.module_items.extend(item_nodes);
    }
}

fn visit_rust_impl<'a>(
    impl_node: Node<'a>,
    item_nodes: Vec<Node<'a>>,
    scope_prefix: Option<&str>,
    state: &mut ExtractState<'a>,
) {
    let type_node = impl_node.child_by_field_name("type");
    let trait_node = impl_node.child_by_field_name("trait");
    let target_type = type_node.and_then(|node| extract_rust_base_type_name(node, state.bytes));
    let trait_name = trait_node.and_then(|node| extract_rust_base_type_name(node, state.bytes));
    let Some(body) = impl_node.child_by_field_name("body") else {
        if !state.in_tests {
            state.out.module_items.extend(item_nodes);
        }
        return;
    };
    let mut extra_callers = Vec::new();
    if !state.in_tests {
        extra_callers.extend(inline_mod_segments(scope_prefix));
        if let Some(node) = type_node {
            collect_rust_type_identifiers(node, state.bytes, &mut extra_callers);
        }
        if let Some(node) = trait_node {
            collect_rust_type_identifiers(node, state.bytes, &mut extra_callers);
        }
    }
    let impl_label =
        build_impl_container_label(scope_prefix, target_type.as_deref(), trait_name.as_deref());
    let members_kind = extract_rust_impl_members(body, &impl_label, &extra_callers, state);
    if !state.in_tests {
        let is_fail_closed =
            members_kind == ImplMembersKind::HasNonFunctionMembers || target_type.is_none();
        if is_fail_closed {
            state.out.module_items.extend(item_nodes);
        } else {
            record_rust_item_header(impl_node, body, item_nodes, state);
        }
    }
}

fn record_rust_item_header<'a>(
    item_node: Node<'a>,
    body: Node<'a>,
    mut item_nodes: Vec<Node<'a>>,
    state: &mut ExtractState<'a>,
) {
    item_nodes.pop();
    for child in non_comment_children(item_node) {
        if child.id() != body.id() {
            item_nodes.push(child);
        }
    }
    state.out.module_items.extend(item_nodes);
}

fn build_impl_container_label(
    scope_prefix: Option<&str>,
    target_type: Option<&str>,
    trait_name: Option<&str>,
) -> String {
    let base = match (trait_name, target_type) {
        (Some(resolved_trait), Some(resolved_type)) => {
            format!("impl<{resolved_trait} for {resolved_type}>")
        }
        (None, Some(resolved_type)) => format!("impl<{resolved_type}>"),
        _ => "impl".to_string(),
    };
    match scope_prefix {
        Some(prefix) => format!("{prefix}::{base}"),
        None => base,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImplMembersKind {
    FunctionsOnly,
    HasNonFunctionMembers,
}

fn extract_rust_impl_members<'a>(
    body: Node<'a>,
    impl_label: &str,
    extra_callers: &[String],
    state: &mut ExtractState<'a>,
) -> ImplMembersKind {
    let mut pending_attrs: Vec<Node<'a>> = Vec::new();
    let mut members_kind = ImplMembersKind::FunctionsOnly;
    for child in non_comment_children(body) {
        if child.kind() == "attribute_item" {
            pending_attrs.push(child);
            continue;
        }
        if matches!(child.kind(), "{" | "}") {
            pending_attrs.clear();
            continue;
        }
        let mut nodes = std::mem::take(&mut pending_attrs);
        nodes.push(child);
        if child.kind() == "function_item" {
            if let Some(name) = field_text(child, "name", state.bytes) {
                state.out.symbols.push(ExtractedSymbol {
                    key: SymbolKey {
                        container: Some(impl_label.to_string()),
                        name: name.to_string(),
                        kind: "function".to_string(),
                        in_tests: state.in_tests,
                    },
                    line: child.start_position().row + 1 + state.line_offset,
                    nodes,
                    extra_caller_symbols: extra_callers.to_vec(),
                    declaration_tag: None,
                    is_default_export: false,
                });
                continue;
            }
        }
        members_kind = ImplMembersKind::HasNonFunctionMembers;
    }
    members_kind
}

fn collect_rust_type_identifiers(root: Node<'_>, bytes: &[u8], out: &mut Vec<String>) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "type_identifier" {
            if let Some(name) = node_text(node, bytes) {
                out.push(name.to_string());
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

fn extract_rust_base_type_name(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    match node.kind() {
        "type_identifier" | "identifier" => node_text(node, bytes).map(str::to_string),
        "generic_type" | "reference_type" => node
            .child_by_field_name("type")
            .and_then(|inner| extract_rust_base_type_name(inner, bytes)),
        "scoped_type_identifier" => node
            .child_by_field_name("name")
            .and_then(|inner| extract_rust_base_type_name(inner, bytes)),
        _ => None,
    }
}

fn inline_mod_segments(scope_prefix: Option<&str>) -> Vec<String> {
    let Some(prefix) = scope_prefix else {
        return Vec::new();
    };
    prefix
        .split("::")
        .filter(|segment| !segment.is_empty())
        .map(str::to_string)
        .collect()
}

fn rust_symbol_kind(node_kind: &str) -> Option<&'static str> {
    match node_kind {
        "function_item" => Some("function"),
        "struct_item" => Some("struct"),
        "enum_item" => Some("enum"),
        "trait_item" => Some("trait"),
        "type_item" => Some("type"),
        "const_item" => Some("const"),
        _ => None,
    }
}
