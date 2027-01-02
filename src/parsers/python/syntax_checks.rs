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
    if matches!(parent.kind(), "assignment" | "for_statement") {
        return parent
            .child_by_field_name("left")
            .is_some_and(|target| target.id() == node.id());
    }
    if is_python_pattern_kind(parent.kind()) {
        return node.kind() == "identifier" && is_for_left_pattern(parent);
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

fn is_python_pattern_kind(kind: &str) -> bool {
    matches!(
        kind,
        "pattern_list" | "tuple_pattern" | "list_pattern" | "list_splat_pattern"
    )
}

fn is_for_left_pattern(node: Node<'_>) -> bool {
    let mut child = node;
    while let Some(parent) = child.parent() {
        if parent.kind() == "for_statement" {
            return parent
                .child_by_field_name("left")
                .is_some_and(|left| left.id() == child.id());
        }
        if !is_python_pattern_kind(parent.kind()) {
            return false;
        }
        child = parent;
    }
    false
}

pub(super) fn is_local_var_binding(node: Node<'_>, parent: Node<'_>) -> bool {
    if node.kind() != "identifier" {
        return false;
    }
    if parent.kind() == "named_expression" {
        return is_field_match(parent, "name", node);
    }
    if parent.kind() == "as_pattern_target" {
        return true;
    }
    if is_left_target_root(parent.kind())
        && is_field_match(parent, "left", node)
        && !is_class_body_assignment(parent)
    {
        return true;
    }
    if is_python_pattern_kind(parent.kind()) {
        return is_local_binding_pattern(parent);
    }
    false
}

fn is_class_body_assignment(assignment: Node<'_>) -> bool {
    if assignment.kind() != "assignment" {
        return false;
    }
    let Some(statement) = assignment.parent() else {
        return false;
    };
    let Some(block) = statement.parent() else {
        return false;
    };
    block.kind() == "block"
        && block
            .parent()
            .is_some_and(|owner| owner.kind() == "class_definition")
}

fn is_field_match(parent: Node<'_>, field: &str, node: Node<'_>) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|target| target.id() == node.id())
}

fn is_left_target_root(kind: &str) -> bool {
    matches!(kind, "assignment" | "for_statement" | "for_in_clause")
}

fn is_local_binding_pattern(node: Node<'_>) -> bool {
    let mut child = node;
    while let Some(parent) = child.parent() {
        if is_left_target_root(parent.kind()) {
            return is_field_match(parent, "left", child) && !is_class_body_assignment(parent);
        }
        if parent.kind() == "as_pattern_target" {
            return true;
        }
        if !is_python_pattern_kind(parent.kind()) {
            return false;
        }
        child = parent;
    }
    false
}

pub(super) fn is_self_param(param: Node<'_>, bytes: &[u8]) -> bool {
    param
        .utf8_text(bytes)
        .ok()
        .is_some_and(|parameter_text| parameter_text == "self" || parameter_text == "cls")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;

    #[test]
    fn identifies_python_self_cls_and_bindings() {
        let source = "\
class Runner:
    def check_ok(self, count: int, limit: int = 5):
        total = count + limit
        return total
";
        let tree = parse_source(&PYTHON, source).unwrap();
        let bytes = source.as_bytes();
        let mut self_params = 0usize;
        let mut bindings = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            self_params += usize::from(is_self_param(node, bytes));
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
        assert_eq!(self_params, 1);
        assert!(bindings.contains(&"Runner".to_string()));
        assert!(bindings.contains(&"check_ok".to_string()));
        assert!(bindings.contains(&"count".to_string()));
        assert!(bindings.contains(&"limit".to_string()));
        assert!(bindings.contains(&"total".to_string()));
    }

    fn collect_python_locals_and_kinds(source: &str) -> (Vec<String>, Vec<String>) {
        let tree = parse_source(&PYTHON, source).unwrap();
        assert!(!tree.root_node().has_error());
        let bytes = source.as_bytes();
        let mut local_bindings = Vec::new();
        let mut node_kinds = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            node_kinds.push(node.kind().to_string());
            if node.kind() == "identifier"
                && node
                    .parent()
                    .is_some_and(|parent| is_local_var_binding(node, parent))
            {
                local_bindings.push(node.utf8_text(bytes).unwrap().to_string());
            }
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        (local_bindings, node_kinds)
    }

    #[test]
    fn identifies_python_local_var_bindings_and_excludes_params_and_attrs() {
        let source = "\
def run_job(param_a: int, param_b: int = 1, *var_args, **kw_args):
    global shared_global
    nonlocal outer_var
    direct = param_a + param_b
    first_item, (second_item, *rest_items) = [1, 2, 3]
    for loop_var in [1, 2]:
        pass
    squared = [comp_var * 2 for comp_var in [1, 2]]
    with open('x') as file_handle:
        pass
    try:
        if (walrus_val := len(direct)):
            pass
    except ValueError as exc_alias:
        pass
    holder.attr_target = 1
    holder[sub_key] = 2
    def inner_fn(inner_param):
        return inner_param
    class InnerClass:
        pass
    call_fn(kw_name=direct)
";
        let (local_bindings, node_kinds) = collect_python_locals_and_kinds(source);
        assert!(node_kinds.iter().any(|kind| kind == "as_pattern_target"));
        assert!(node_kinds.iter().any(|kind| kind == "keyword_argument"));
        let expected = [
            "direct",
            "first_item",
            "second_item",
            "rest_items",
            "loop_var",
            "squared",
            "comp_var",
            "file_handle",
            "walrus_val",
            "exc_alias",
        ];
        assert!(expected
            .iter()
            .all(|name| local_bindings.iter().any(|found| found == name)));
        let excluded = [
            "run_job",
            "param_a",
            "param_b",
            "var_args",
            "kw_args",
            "shared_global",
            "outer_var",
            "attr_target",
            "sub_key",
            "inner_fn",
            "inner_param",
            "InnerClass",
            "kw_name",
        ];
        assert!(excluded
            .iter()
            .all(|name| !local_bindings.iter().any(|found| found == name)));
    }
}
