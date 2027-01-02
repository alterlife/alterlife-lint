use std::collections::{BTreeMap, HashMap};

use tree_sitter::Node;

use crate::parsers::symbol_sink::{field_text, node_text};

use super::ast_compare::{is_node_slice_equal_modulo_comments, non_comment_children};
use super::symbols::{ExtractState, ExtractedSymbol, RustTestMod, SymbolKey};
use super::ChangedSymbol;

pub fn extract_rust_unit<'a>(root: Node<'a>, state: &mut ExtractState<'a>) {
    let mut pub_use_aliases: HashMap<String, Vec<String>> = HashMap::new();
    let scope = RustScope {
        prefix: None,
        in_private_mod: false,
    };
    extract_rust_container(root, &scope, state, &mut pub_use_aliases);
    apply_rust_pub_use_aliases(&mut state.out.symbols, &pub_use_aliases);
}

struct RustScope<'a> {
    prefix: Option<&'a str>,
    in_private_mod: bool,
}

fn extract_rust_container<'a>(
    container: Node<'a>,
    scope: &RustScope<'_>,
    state: &mut ExtractState<'a>,
    pub_use_aliases: &mut HashMap<String, Vec<String>>,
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
        visit_rust_item(child, item_nodes, scope, state, pub_use_aliases);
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
    scope: &RustScope<'_>,
    state: &mut ExtractState<'a>,
    pub_use_aliases: &mut HashMap<String, Vec<String>>,
) {
    if node.kind() == "mod_item" {
        visit_rust_mod(node, item_nodes, scope, state, pub_use_aliases);
        return;
    }
    if node.kind() == "impl_item" {
        visit_rust_impl(node, item_nodes, scope, state);
        return;
    }
    if node.kind() == "use_declaration" && !state.in_tests && has_visibility_modifier(node) {
        collect_pub_use_aliases(node, state.bytes, pub_use_aliases);
    }
    if push_rust_named_symbol(node, &item_nodes, scope, state).is_some() {
        return;
    }
    if !state.in_tests {
        state.out.module_items.extend(item_nodes);
    }
}

fn push_rust_named_symbol<'a>(
    node: Node<'a>,
    item_nodes: &[Node<'a>],
    scope: &RustScope<'_>,
    state: &mut ExtractState<'a>,
) -> Option<()> {
    let kind_label = rust_symbol_kind(node.kind())?;
    let name = field_text(node, "name", state.bytes)?;
    let is_private_prod =
        !state.in_tests && (scope.in_private_mod || !has_visibility_modifier(node));
    let extra_caller_symbols = if state.in_tests {
        Vec::new()
    } else {
        inline_mod_segments(scope.prefix)
    };
    state.out.symbols.push(ExtractedSymbol {
        key: SymbolKey {
            container: scope.prefix.map(str::to_string),
            name: name.to_string(),
            kind: kind_label.to_string(),
            in_tests: state.in_tests,
        },
        line: node.start_position().row + 1 + state.line_offset,
        nodes: item_nodes.to_vec(),
        extra_caller_symbols,
        declaration_tag: None,
        broadens_to_module_callers: is_private_prod,
    });
    Some(())
}

fn visit_rust_mod<'a>(
    mod_node: Node<'a>,
    item_nodes: Vec<Node<'a>>,
    scope: &RustScope<'_>,
    state: &mut ExtractState<'a>,
    pub_use_aliases: &mut HashMap<String, Vec<String>>,
) {
    let is_test_mod = state.in_tests || state.language.is_test_module(mod_node, state.bytes);
    let mod_name = field_text(mod_node, "name", state.bytes).unwrap_or("mod");
    let next_prefix = match scope.prefix {
        Some(prefix) => format!("{prefix}::{mod_name}"),
        None => mod_name.to_string(),
    };
    let next_scope = RustScope {
        prefix: Some(&next_prefix),
        in_private_mod: scope.in_private_mod || !has_visibility_modifier(mod_node),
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
            extract_rust_container(body, &next_scope, state, pub_use_aliases);
            state.in_tests = prev_in_tests;
        }
        return;
    }
    if let Some(body) = mod_node.child_by_field_name("body") {
        record_rust_item_header(mod_node, body, item_nodes, state);
        extract_rust_container(body, &next_scope, state, pub_use_aliases);
    } else {
        state.out.module_items.extend(item_nodes);
    }
}

fn visit_rust_impl<'a>(
    impl_node: Node<'a>,
    item_nodes: Vec<Node<'a>>,
    scope: &RustScope<'_>,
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
        extra_callers.extend(inline_mod_segments(scope.prefix));
        if let Some(node) = type_node {
            collect_rust_type_identifiers(node, state.bytes, &mut extra_callers);
        }
        if let Some(node) = trait_node {
            collect_rust_type_identifiers(node, state.bytes, &mut extra_callers);
        }
    }
    let impl_label =
        build_impl_container_label(scope.prefix, target_type.as_deref(), trait_name.as_deref());
    let impl_context = ImplMemberContext {
        impl_label: &impl_label,
        extra_callers: &extra_callers,
        broadens_in_private_mod: !state.in_tests && scope.in_private_mod,
        is_inherent: trait_node.is_none(),
    };
    let members_kind = extract_rust_impl_members(body, &impl_context, state);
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

struct ImplMemberContext<'a> {
    impl_label: &'a str,
    extra_callers: &'a [String],
    broadens_in_private_mod: bool,
    is_inherent: bool,
}

fn extract_rust_impl_members<'a>(
    body: Node<'a>,
    impl_context: &ImplMemberContext<'_>,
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
                let broadens = !state.in_tests
                    && (impl_context.broadens_in_private_mod
                        || (impl_context.is_inherent && !has_visibility_modifier(child)));
                state.out.symbols.push(ExtractedSymbol {
                    key: SymbolKey {
                        container: Some(impl_context.impl_label.to_string()),
                        name: name.to_string(),
                        kind: "function".to_string(),
                        in_tests: state.in_tests,
                    },
                    line: child.start_position().row + 1 + state.line_offset,
                    nodes,
                    extra_caller_symbols: impl_context.extra_callers.to_vec(),
                    declaration_tag: None,
                    broadens_to_module_callers: broadens,
                });
                continue;
            }
        }
        members_kind = ImplMembersKind::HasNonFunctionMembers;
    }
    members_kind
}

fn has_visibility_modifier(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let visible = node
        .children(&mut cursor)
        .any(|child| child.kind() == "visibility_modifier");
    visible
}

fn collect_pub_use_aliases(
    use_decl: Node<'_>,
    bytes: &[u8],
    pub_use_aliases: &mut HashMap<String, Vec<String>>,
) {
    let mut stack = vec![use_decl];
    while let Some(node) = stack.pop() {
        if node.kind() == "use_as_clause" {
            record_use_as_alias(node, bytes, pub_use_aliases);
            continue;
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

fn record_use_as_alias(
    clause: Node<'_>,
    bytes: &[u8],
    pub_use_aliases: &mut HashMap<String, Vec<String>>,
) {
    let Some(path_text) = field_text(clause, "path", bytes) else {
        return;
    };
    let Some(alias_text) = field_text(clause, "alias", bytes) else {
        return;
    };
    let Some(target_leaf) = path_text
        .rsplit("::")
        .next()
        .filter(|part| !part.is_empty())
    else {
        return;
    };
    pub_use_aliases
        .entry(target_leaf.to_string())
        .or_default()
        .push(alias_text.to_string());
}

fn apply_rust_pub_use_aliases(
    symbols: &mut [ExtractedSymbol<'_>],
    pub_use_aliases: &HashMap<String, Vec<String>>,
) {
    if pub_use_aliases.is_empty() {
        return;
    }
    for symbol in symbols {
        if symbol.key.in_tests {
            continue;
        }
        let mut matched_aliases = Vec::new();
        if let Some(aliases) = pub_use_aliases.get(&symbol.key.name) {
            matched_aliases.extend(aliases.iter().cloned());
        }
        for caller_name in &symbol.extra_caller_symbols {
            if let Some(aliases) = pub_use_aliases.get(caller_name) {
                matched_aliases.extend(aliases.iter().cloned());
            }
        }
        symbol.extra_caller_symbols.extend(matched_aliases);
    }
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
