use tree_sitter::Node;

use crate::parsers::{make_binding_site, BindingSite};

pub(super) fn is_non_value_ref(node: Node<'_>, parent: Node<'_>) -> bool {
    let field = match parent.kind() {
        "attribute" => "attribute",
        "assignment" => "left",
        _ => return false,
    };
    parent
        .child_by_field_name(field)
        .is_some_and(|target| target.id() == node.id())
}

pub(super) fn collect_private_functions(root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
    let mut out = Vec::new();
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        push_private_py_fn(child, bytes, &mut out);
    }
    out
}

fn push_private_py_fn(child: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    if child.kind() != "function_definition" {
        return;
    }
    let Some(site) = child
        .child_by_field_name("name")
        .and_then(|name_node| make_binding_site(name_node, bytes))
    else {
        return;
    };
    if site.name.starts_with('_') && !site.name.starts_with("__") {
        out.push(site);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;

    #[test]
    fn collects_private_python_functions_only() {
        let source = "def _priv_helper():\n    return 1\ndef __dunder__():\n    return 2\ndef public_fn():\n    return 3\n";
        let tree = parse_source(&PYTHON, source).unwrap();
        let functions = collect_private_functions(tree.root_node(), source.as_bytes());
        assert_eq!(functions.len(), 1);
        assert_eq!(functions[0].name, "_priv_helper");
    }
}
