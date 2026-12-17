use tree_sitter::Node;

pub(super) fn is_binding_identifier(node: Node<'_>, parent: Node<'_>) -> bool {
    if parent.kind() == "parameters" {
        return true;
    }
    if parent.kind() == "typed_parameter" {
        return parent
            .named_child(0)
            .is_some_and(|target| target.id() == node.id());
    }
    if parent.kind() == "assignment" {
        return parent
            .child_by_field_name("left")
            .is_some_and(|target| target.id() == node.id());
    }
    matches!(
        parent.kind(),
        "function_definition"
            | "class_definition"
            | "default_parameter"
            | "typed_default_parameter"
    ) && parent
        .child_by_field_name("name")
        .is_some_and(|target| target.id() == node.id())
}

pub(super) fn is_self_param(param: Node<'_>, bytes: &[u8]) -> bool {
    param
        .utf8_text(bytes)
        .ok()
        .is_some_and(|txt| txt == "self" || txt == "cls")
}

pub(super) fn is_debug_print(node: Node<'_>, bytes: &[u8]) -> bool {
    node.kind() == "call"
        && node
            .child_by_field_name("function")
            .and_then(|fn_node| fn_node.utf8_text(bytes).ok())
            == Some("print")
}
