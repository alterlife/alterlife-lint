use std::collections::HashSet;

use tree_sitter::Node;

use crate::parsers::ParserKind;
use crate::rules::ref_scan::for_each_braced_ident;

const PYTHON_DYNAMIC_LOOKUPS: &[&str] = &["locals", "vars", "eval", "exec", "dir"];

pub fn is_restricted_rename_identifier(kind: ParserKind, name: &str) -> bool {
    matches!(
        kind,
        ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript
    ) && matches!(name, "arguments" | "eval")
}

pub fn is_rename_scope_function(kind: ParserKind, node_kind: &str) -> bool {
    match kind {
        ParserKind::Python => node_kind == "function_definition",
        ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript => matches!(
            node_kind,
            "function_declaration"
                | "generator_function_declaration"
                | "function_expression"
                | "generator_function"
                | "arrow_function"
                | "method_definition"
        ),
        ParserKind::Rust => matches!(node_kind, "function_item" | "closure_expression"),
    }
}

pub fn is_strict_nested_container(node_kind: &str) -> bool {
    matches!(
        node_kind,
        "class_definition"
            | "class_declaration"
            | "class"
            | "case_pattern"
            | "decorator"
            | "attribute_item"
            | "inner_attribute_item"
            | "macro_definition"
            | "function_item"
            | "impl_item"
            | "const_item"
            | "static_item"
            | "type_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "import_statement"
            | "import_from_statement"
            | "use_declaration"
            | "extern_crate_declaration"
            | "mod_item"
    )
}

pub fn is_rust_pattern_variant_candidate(kind: ParserKind, node: Node<'_>, text: &str) -> bool {
    if kind != ParserKind::Rust {
        return false;
    }
    let starts_upper = text
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_uppercase());
    if !starts_upper {
        return false;
    }
    let mut current = node;
    while let Some(parent) = current.parent() {
        if matches!(
            parent.kind(),
            "match_pattern" | "let_condition" | "let_declaration" | "for_expression"
        ) {
            return true;
        }
        current = parent;
    }
    false
}

pub fn is_inside_nested_param_list(node: Node<'_>) -> bool {
    let mut current = node;
    while let Some(parent) = current.parent() {
        if matches!(
            parent.kind(),
            "parameters" | "formal_parameters" | "lambda_parameters" | "closure_parameters"
        ) {
            return true;
        }
        if matches!(
            parent.kind(),
            "block" | "statement_block" | "module" | "program" | "source_file"
        ) {
            return false;
        }
        current = parent;
    }
    false
}

pub fn is_forbidden_rename_node(kind: ParserKind, node: Node<'_>) -> bool {
    if matches!(
        node.kind(),
        "property_identifier"
            | "field_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "shorthand_field_identifier"
            | "type_identifier"
    ) {
        return true;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    match kind {
        ParserKind::Python => is_python_forbidden_position(node, parent),
        ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript => {
            is_script_forbidden_position(node, parent)
        }
        ParserKind::Rust => is_rust_forbidden_position(node, parent),
    }
}

fn is_python_forbidden_position(node: Node<'_>, parent: Node<'_>) -> bool {
    if is_inside_python_debug_fstring(node) {
        return true;
    }
    match parent.kind() {
        "attribute" => is_field(parent, "attribute", node),
        "keyword_argument" => is_field(parent, "name", node),
        "lambda_parameters" | "keyword_pattern" | "dotted_name" => true,
        _ => false,
    }
}

fn is_inside_python_debug_fstring(node: Node<'_>) -> bool {
    let mut current = node;
    while let Some(parent) = current.parent() {
        if parent.kind() == "interpolation" && has_child_kind(parent, "=") {
            return true;
        }
        if matches!(parent.kind(), "block" | "function_definition" | "module") {
            return false;
        }
        current = parent;
    }
    false
}

fn is_script_forbidden_position(node: Node<'_>, parent: Node<'_>) -> bool {
    match parent.kind() {
        "member_expression" => is_field(parent, "property", node),
        "pair" | "pair_pattern" => is_field(parent, "key", node),
        "shorthand_property_identifier"
        | "shorthand_property_identifier_pattern"
        | "jsx_opening_element"
        | "jsx_closing_element"
        | "jsx_self_closing_element"
        | "jsx_attribute"
        | "jsx_namespace_name"
        | "nested_type_identifier"
        | "nested_identifier"
        | "labeled_statement" => true,
        "arrow_function" => is_field(parent, "parameter", node),
        "function_expression" | "generator_function" => is_field(parent, "name", node),
        _ => false,
    }
}

fn is_rust_forbidden_position(node: Node<'_>, parent: Node<'_>) -> bool {
    match parent.kind() {
        "field_expression" | "field_initializer" => is_field(parent, "field", node),
        "field_pattern" => is_field(parent, "name", node),
        "tuple_struct_pattern" => is_field(parent, "type", node),
        "shorthand_field_initializer"
        | "shorthand_field_identifier"
        | "scoped_identifier"
        | "scoped_type_identifier"
        | "closure_parameters"
        | "attribute"
        | "token_tree"
        | "lifetime"
        | "label"
        | "range_pattern" => true,
        _ => false,
    }
}

fn is_field(parent: Node<'_>, field: &str, node: Node<'_>) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|target| target.id() == node.id())
}

fn has_child_kind(node: Node<'_>, target_kind: &str) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == target_kind);
    found
}

pub fn has_dynamic_scope_lookup(kind: ParserKind, body: Node<'_>, bytes: &[u8]) -> bool {
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        let triggers = match kind {
            ParserKind::Python => is_python_dynamic_lookup(node, bytes),
            ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript => {
                is_script_dynamic_lookup(node, bytes)
            }
            ParserKind::Rust => false,
        };
        if triggers {
            return true;
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    false
}

fn is_python_dynamic_lookup(node: Node<'_>, bytes: &[u8]) -> bool {
    if node.kind() != "call" {
        return false;
    }
    let Some(callee) = node.child_by_field_name("function") else {
        return false;
    };
    let name_node = match callee.kind() {
        "identifier" => Some(callee),
        "attribute" => callee.child_by_field_name("attribute"),
        _ => None,
    };
    name_node
        .and_then(|target| target.utf8_text(bytes).ok())
        .is_some_and(|name| PYTHON_DYNAMIC_LOOKUPS.contains(&name))
}

fn is_script_dynamic_lookup(node: Node<'_>, bytes: &[u8]) -> bool {
    if node.kind() == "with_statement" {
        return true;
    }
    if node.kind() != "call_expression" {
        return false;
    }
    let Some(callee) = node.child_by_field_name("function") else {
        return false;
    };
    let name_node = match callee.kind() {
        "identifier" => Some(callee),
        "member_expression" => callee.child_by_field_name("property"),
        _ => None,
    };
    name_node
        .and_then(|target| target.utf8_text(bytes).ok())
        .is_some_and(|name| name == "eval")
}

pub fn collect_python_scope_decls<'a>(
    body: Node<'a>,
    bytes: &'a [u8],
    disallowed: &mut HashSet<&'a str>,
) {
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "global_statement" | "nonlocal_statement") {
            collect_ident_children(node, bytes, disallowed);
            continue;
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

fn collect_ident_children<'a>(
    statement: Node<'a>,
    bytes: &'a [u8],
    disallowed: &mut HashSet<&'a str>,
) {
    let mut cursor = statement.walk();
    for child in statement.named_children(&mut cursor) {
        if child.kind() == "identifier" {
            if let Ok(name) = child.utf8_text(bytes) {
                disallowed.insert(name);
            }
        }
    }
}

pub fn collect_rust_macro_names(macro_node: Node<'_>, bytes: &[u8], out: &mut HashSet<String>) {
    let mut stack = vec![macro_node];
    while let Some(node) = stack.pop() {
        record_macro_token(node, bytes, out);
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

fn record_macro_token(node: Node<'_>, bytes: &[u8], out: &mut HashSet<String>) {
    if matches!(node.kind(), "identifier" | "type_identifier") {
        if let Ok(text) = node.utf8_text(bytes) {
            out.insert(text.to_string());
        }
        return;
    }
    if matches!(node.kind(), "string_literal" | "raw_string_literal") {
        if let Ok(raw) = node.utf8_text(bytes) {
            for_each_braced_ident(raw, &mut |ident| {
                out.insert(ident.to_string());
            });
        }
    }
}

pub fn collect_subtree_identifiers<'a>(
    root: Node<'a>,
    bytes: &'a [u8],
    out: &mut HashSet<&'a str>,
) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        record_identifier_leaf(node, bytes, out);
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

pub fn collect_lexical_outer_identifiers<'a>(
    file_root: Node<'a>,
    body_node: Node<'a>,
    kind: ParserKind,
    bytes: &'a [u8],
    out: &mut HashSet<&'a str>,
) {
    let ancestor_ids = collect_ancestor_ids(body_node);
    let mut stack = vec![file_root];
    while let Some(node) = stack.pop() {
        if node.id() == body_node.id() {
            continue;
        }
        record_identifier_leaf(node, bytes, out);
        push_outer_scope_children(node, kind, &ancestor_ids, &mut stack);
    }
}

fn collect_ancestor_ids(body_node: Node<'_>) -> HashSet<usize> {
    let mut ids = HashSet::new();
    let mut current = body_node.parent();
    while let Some(ancestor) = current {
        ids.insert(ancestor.id());
        current = ancestor.parent();
    }
    ids
}

fn push_outer_scope_children<'a>(
    node: Node<'a>,
    kind: ParserKind,
    ancestor_ids: &HashSet<usize>,
    stack: &mut Vec<Node<'a>>,
) {
    let skip_body_id =
        if is_rename_scope_function(kind, node.kind()) && !ancestor_ids.contains(&node.id()) {
            node.child_by_field_name("body").map(|body| body.id())
        } else {
            None
        };
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if skip_body_id != Some(child.id()) {
            stack.push(child);
        }
    }
}

pub fn collect_all_file_identifiers<'a>(root: Node<'a>, bytes: &'a [u8]) -> HashSet<&'a str> {
    let mut idents = HashSet::new();
    collect_subtree_identifiers(root, bytes, &mut idents);
    idents
}

fn record_identifier_leaf<'a>(node: Node<'a>, bytes: &'a [u8], out: &mut HashSet<&'a str>) {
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
            out.insert(text);
        }
    }
}
