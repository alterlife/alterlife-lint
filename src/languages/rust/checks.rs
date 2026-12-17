use tree_sitter::Node;

pub(super) fn has_boolean_return(node: Node<'_>, bytes: &[u8]) -> bool {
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

pub(super) fn is_binding_identifier(node: Node<'_>, parent: Node<'_>) -> bool {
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

pub(super) fn is_debug_print(node: Node<'_>, bytes: &[u8]) -> bool {
    node.kind() == "macro_invocation"
        && node
            .child_by_field_name("macro")
            .and_then(|mac_node| mac_node.utf8_text(bytes).ok())
            == Some("dbg")
}

pub(super) fn check_safety(node: Node<'_>, bytes: &[u8]) -> Option<(&'static str, &'static str)> {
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

pub(super) fn is_statement_exit_if(node: Node<'_>) -> bool {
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

pub(super) fn is_test_module(node: Node<'_>, bytes: &[u8]) -> bool {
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
