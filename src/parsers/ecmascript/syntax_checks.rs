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
    if parent.kind() == "for_in_statement" {
        let mut cursor = parent.walk();
        let declares_binding = parent
            .children(&mut cursor)
            .any(|child| matches!(child.kind(), "const" | "let" | "var"));
        return declares_binding
            && node.kind() == "identifier"
            && parent
                .child_by_field_name("left")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::ecmascript::JAVASCRIPT;
    use crate::parsers::parse_source;

    #[test]
    fn resolves_arrow_names_and_bindings() {
        let source = "const computeSum = value => value + 1;\n";
        let tree = parse_source(&JAVASCRIPT, source).unwrap();
        let bytes = source.as_bytes();
        let mut arrows = Vec::new();
        let mut bindings = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "arrow_function" {
                if let Some(name) = resolve_function_name(node) {
                    arrows.push(name.utf8_text(bytes).unwrap().to_string());
                }
            }
            if node.kind() == "identifier"
                && node
                    .parent()
                    .is_some_and(|parent| is_binding_identifier(node, parent))
            {
                bindings.push(node.utf8_text(bytes).unwrap().to_string());
            }
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        assert_eq!(arrows, vec!["computeSum"]);
        assert!(bindings.contains(&"computeSum".to_string()));
        assert!(bindings.contains(&"value".to_string()));
    }
}
