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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::parse_source;
    use crate::languages::python::PYTHON;

    #[derive(Default)]
    struct PyScan {
        self_params: usize,
        prints: usize,
        bindings: Vec<String>,
    }

    fn scan(node: Node<'_>, bytes: &[u8], out: &mut PyScan) {
        out.self_params += usize::from(is_self_param(node, bytes));
        out.prints += usize::from(is_debug_print(node, bytes));
        if node.kind() == "identifier"
            && node
                .parent()
                .is_some_and(|parent| is_binding_identifier(node, parent))
        {
            out.bindings
                .push(node.utf8_text(bytes).unwrap().to_string());
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            scan(child, bytes, out);
        }
    }

    #[test]
    fn identifies_python_self_cls_print_and_bindings() {
        let source = "\
class Runner:
    def check_ok(self, count: int, limit: int = 5):
        total = count + limit
        print(total)
";
        let tree = parse_source(&PYTHON, source).unwrap();
        let mut found = PyScan::default();
        scan(tree.root_node(), source.as_bytes(), &mut found);

        assert_eq!(found.self_params, 1);
        assert_eq!(found.prints, 1);
        assert!(found.bindings.contains(&"Runner".to_string()));
        assert!(found.bindings.contains(&"check_ok".to_string()));
        assert!(found.bindings.contains(&"count".to_string()));
        assert!(found.bindings.contains(&"limit".to_string()));
        assert!(found.bindings.contains(&"total".to_string()));
    }
}
