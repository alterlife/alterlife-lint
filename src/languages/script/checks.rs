use tree_sitter::Node;

pub(super) fn resolve_function_name<'a>(node: Node<'a>) -> Option<Node<'a>> {
    if let Some(name_node) = node.child_by_field_name("name") {
        return Some(name_node);
    }
    if node.kind() == "arrow_function" {
        if let Some(parent) = node.parent() {
            if parent.kind() == "variable_declarator" {
                return parent.child_by_field_name("name");
            }
        }
    }
    None
}

pub(super) fn is_binding_identifier(node: Node<'_>, parent: Node<'_>) -> bool {
    if matches!(parent.kind(), "formal_parameters" | "arrow_function") {
        return parent.kind() == "formal_parameters"
            || parent
                .child_by_field_name("parameter")
                .is_some_and(|target| target.id() == node.id());
    }
    matches!(
        parent.kind(),
        "variable_declarator"
            | "function_declaration"
            | "generator_function_declaration"
            | "method_definition"
            | "class_declaration"
            | "interface_declaration"
            | "type_alias_declaration"
            | "enum_declaration"
            | "required_parameter"
            | "optional_parameter"
    ) && parent
        .child_by_field_name("name")
        .or_else(|| parent.child_by_field_name("pattern"))
        .is_some_and(|target| target.id() == node.id())
}

pub(super) fn is_debug_print(node: Node<'_>, bytes: &[u8]) -> bool {
    node.kind() == "call_expression"
        && node
            .child_by_field_name("function")
            .and_then(|fn_node| fn_node.utf8_text(bytes).ok())
            == Some("console.log")
}
