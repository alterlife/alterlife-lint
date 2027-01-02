use tree_sitter::Node;

use crate::parsers::LintLanguage;

pub(super) fn visit_ref_idents(
    node: Node<'_>,
    language: &dyn LintLanguage,
    bytes: &[u8],
    mut on_ref: impl FnMut(&str),
) {
    if is_macro_format_string(node, language) {
        if let Ok(raw) = node.utf8_text(bytes) {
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
    if language.is_binding_identifier(node, parent) || language.is_non_value_ref(node, parent) {
        return;
    }
    if let Ok(name) = node.utf8_text(bytes) {
        on_ref(name);
    }
}

fn is_macro_format_string(node: Node<'_>, language: &dyn LintLanguage) -> bool {
    language.has_format_string_refs() && node.kind() == "string_literal" && is_inside_macro(node)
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

pub(crate) fn is_inside_macro(mut node: Node<'_>) -> bool {
    while let Some(parent) = node.parent() {
        if parent.kind() == "macro_invocation" {
            return true;
        }
        node = parent;
    }
    false
}

pub(crate) fn for_each_braced_ident(raw: &str, on_ref: &mut impl FnMut(&str)) {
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
