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
        .is_some_and(|parameter_text| parameter_text == "self" || parameter_text == "cls")
}

pub(super) fn is_cli_stdio_print(node: Node<'_>, bytes: &[u8]) -> bool {
    node.kind() == "call"
        && node
            .child_by_field_name("function")
            .and_then(|fn_node| fn_node.utf8_text(bytes).ok())
            == Some("print")
}

pub(super) fn check_swallowed_error(node: Node<'_>, _bytes: &[u8]) -> Option<&'static str> {
    if node.kind() != "except_clause" {
        return None;
    }
    let mut cursor = node.walk();
    let body = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "block")?;
    let mut body_cursor = body.walk();
    let statements: Vec<Node<'_>> = body
        .named_children(&mut body_cursor)
        .filter(|child| child.kind() != "comment")
        .collect();
    let only_noop = !statements.is_empty()
        && statements.iter().all(|statement| {
            let inner = if statement.kind() == "expression_statement" {
                statement.named_child(0).unwrap_or(*statement)
            } else {
                *statement
            };
            matches!(inner.kind(), "pass_statement" | "ellipsis")
        });
    only_noop.then_some("Empty except handler swallows error")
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
        out.prints += usize::from(is_cli_stdio_print(node, bytes));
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

    #[test]
    fn flags_empty_except_pass_and_ellipsis_but_allows_handlers() {
        let source = "\
def demo(fn):
    try:
        return fn()
    except ValueError:
        pass
    try:
        return fn()
    except TypeError:
        ...
    try:
        return fn()
    except KeyError:
        return None
";
        let tree = parse_source(&PYTHON, source).unwrap();
        let bytes = source.as_bytes();
        let mut hits = 0usize;
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            hits += usize::from(check_swallowed_error(node, bytes).is_some());
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        assert_eq!(hits, 2);
    }
}
