use tree_sitter::Node;

use crate::lint::AstContext;

pub(super) fn visit_ref_idents(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    mut on_ref: impl FnMut(&str),
) {
    if is_macro_format_string(node, ast_ctx) {
        if let Ok(raw) = node.utf8_text(ast_ctx.bytes) {
            for_each_braced_ident(raw, &mut on_ref);
        }
        return;
    }
    if !is_ref_node_kind(node.kind()) {
        return;
    }
    let Some(parent) = node.parent() else {
        return;
    };
    if ast_ctx.analyzer.is_binding_identifier(node, parent)
        || ast_ctx.analyzer.is_non_value_ref(node, parent)
    {
        return;
    }
    if let Ok(name) = node.utf8_text(ast_ctx.bytes) {
        on_ref(name);
    }
}

pub(super) fn collect_param_read_nodes<'a>(param: Node<'a>, out: &mut Vec<Node<'a>>) {
    let default_expression = param
        .child_by_field_name("value")
        .or_else(|| param.child_by_field_name("right"));
    if let Some(default_node) = default_expression {
        out.push(default_node);
    }
    if let Some(pattern) = param
        .child_by_field_name("pattern")
        .or_else(|| param.child_by_field_name("left"))
    {
        collect_pattern_read_nodes(pattern, out);
    } else if default_expression.is_none() {
        collect_pattern_read_nodes(param, out);
    }
}

pub(super) fn collect_pattern_read_nodes<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    match node.kind() {
        "subscript" | "subscript_expression" | "attribute" | "member_expression" => {
            out.push(node);
        }
        "assignment_pattern" | "object_assignment_pattern" => {
            collect_assignment_pattern_reads(node, out);
        }
        "pair_pattern" => collect_pair_pattern_reads(node, out),
        "object_pattern" | "array_pattern" | "pattern_list" | "tuple_pattern" | "list_pattern" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                collect_pattern_read_nodes(child, out);
            }
        }
        _ => {}
    }
}

fn collect_assignment_pattern_reads<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    if let Some(left) = node.child_by_field_name("left") {
        collect_pattern_read_nodes(left, out);
    }
    if let Some(default_value) = node.child_by_field_name("right") {
        out.push(default_value);
    }
}

fn collect_pair_pattern_reads<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    if let Some(key) = node
        .child_by_field_name("key")
        .filter(|child| child.kind() == "computed_property_name")
    {
        out.push(key);
    }
    if let Some(value) = node.child_by_field_name("value") {
        collect_pattern_read_nodes(value, out);
    }
}

fn is_macro_format_string(node: Node<'_>, ast_ctx: &AstContext<'_>) -> bool {
    ast_ctx.analyzer.has_format_string_refs()
        && node.kind() == "string_literal"
        && is_inside_macro(node)
}

fn is_ref_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "type_identifier"
            | "shorthand_field_initializer"
            | "shorthand_property_identifier"
    )
}

fn is_inside_macro(mut node: Node<'_>) -> bool {
    while let Some(parent) = node.parent() {
        if parent.kind() == "macro_invocation" {
            return true;
        }
        node = parent;
    }
    false
}

fn for_each_braced_ident(raw: &str, on_ref: &mut impl FnMut(&str)) {
    let bytes = raw.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'{' {
            index += 1;
            continue;
        }
        if bytes.get(index + 1) == Some(&b'{') {
            index += 2;
            continue;
        }
        let Some(end) = find_closing_brace(bytes, index + 1) else {
            break;
        };
        if let Some(ident) = parse_format_ident(&raw[index + 1..end]) {
            on_ref(ident);
        }
        index = end + 1;
    }
}

fn find_closing_brace(bytes: &[u8], mut index: usize) -> Option<usize> {
    while index < bytes.len() {
        if bytes[index] == b'}' {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn parse_format_ident(inner: &str) -> Option<&str> {
    let base = inner.split(':').next()?.trim();
    let first = base.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    if base
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        Some(base)
    } else {
        None
    }
}
