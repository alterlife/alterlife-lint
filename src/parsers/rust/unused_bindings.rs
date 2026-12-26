use tree_sitter::Node;

use crate::parsers::{make_binding_site, BindingSite};

use super::syntax_checks::is_test_module;

pub(super) fn is_non_value_ref(node: Node<'_>, parent: Node<'_>) -> bool {
    matches!(parent.kind(), "field_expression" | "assignment_expression")
        && parent
            .child_by_field_name("field")
            .or_else(|| parent.child_by_field_name("left"))
            .is_some_and(|target| target.id() == node.id())
}

pub(super) fn collect_private_functions(root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
    let mut out = Vec::new();
    collect_module_fns(root, bytes, &mut out);
    out
}

fn has_visibility_modifier(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "visibility_modifier" {
            return true;
        }
    }
    false
}

fn collect_module_fns(container: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        inspect_module_child(child, bytes, out);
    }
}

fn inspect_module_child(child: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    if child.kind() == "mod_item" && !is_test_module(child, bytes) {
        if let Some(body) = child.child_by_field_name("body") {
            collect_module_fns(body, bytes, out);
        }
        return;
    }
    if child.kind() != "function_item" || !is_private_rust_fn(child, bytes) {
        return;
    }
    let Some(site) = child
        .child_by_field_name("name")
        .and_then(|name_node| make_binding_site(name_node, bytes))
    else {
        return;
    };
    if site.name != "main" {
        out.push(site);
    }
}

fn is_private_rust_fn(fn_node: Node<'_>, bytes: &[u8]) -> bool {
    if has_visibility_modifier(fn_node) {
        return false;
    }
    let mut previous = fn_node.prev_sibling();
    while let Some(sibling) = previous {
        if sibling.kind() != "attribute_item" {
            break;
        }
        if sibling.utf8_text(bytes).is_ok_and(|attribute| {
            attribute.contains("test")
                || attribute.contains("bench")
                || attribute.contains("no_mangle")
        }) {
            return false;
        }
        previous = sibling.prev_sibling();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_source;
    use crate::parsers::rust::RUST;

    #[test]
    fn collects_private_rust_functions_skipping_public_and_test_fns() {
        let source = "\
fn dead_helper() {}
#[test]
fn unit_check() {}
pub fn exposed() {}
";
        let tree = parse_source(&RUST, source).unwrap();
        let priv_fns = collect_private_functions(tree.root_node(), source.as_bytes());
        let names: Vec<&str> = priv_fns.iter().map(|site| site.name.as_str()).collect();
        assert_eq!(names, vec!["dead_helper"]);
    }
}
