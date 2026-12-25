use tree_sitter::Node;

use crate::parsers::{make_binding_site, BindingSite};

use super::syntax_checks::is_test_module;

pub(super) fn is_hoisted_decl(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "function_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "type_item"
            | "const_item"
            | "use_declaration"
    )
}

pub(super) fn is_non_value_ref(node: Node<'_>, parent: Node<'_>) -> bool {
    matches!(parent.kind(), "field_expression" | "assignment_expression")
        && parent
            .child_by_field_name("field")
            .or_else(|| parent.child_by_field_name("left"))
            .is_some_and(|target| target.id() == node.id())
}

pub(super) fn collect_fn_param_bindings(fn_node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
    let mut out = Vec::new();
    if let Some(params) = fn_node.child_by_field_name("parameters") {
        collect_param_bindings(params, bytes, &mut out);
    }
    out
}

pub(super) fn collect_decl_bindings(node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
    if node.kind() != "let_declaration" {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(pattern) = node.child_by_field_name("pattern") {
        push_pattern_bindings(pattern, bytes, &mut out);
    }
    out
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

fn collect_param_bindings(params: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let mut cursor = params.walk();
    for child in params.named_children(&mut cursor) {
        if child.kind() == "self_parameter" {
            continue;
        }
        let pattern = if child.kind() == "parameter" {
            child.child_by_field_name("pattern")
        } else {
            Some(child)
        };
        if let Some(pattern_node) = pattern {
            push_pattern_bindings(pattern_node, bytes, out);
        }
    }
}

fn push_pattern_bindings(pattern: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    match pattern.kind() {
        "identifier" => push_identifier_binding(pattern, bytes, out),
        "mut_pattern" | "tuple_pattern" | "reference_pattern" | "ref_pattern" => {
            push_nested_pattern_bindings(pattern, None, bytes, out);
        }
        "tuple_struct_pattern" => {
            let type_id = pattern.child_by_field_name("type").map(|node| node.id());
            push_nested_pattern_bindings(pattern, type_id, bytes, out);
        }
        _ => {}
    }
}

fn push_identifier_binding(pattern: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let Some(site) = make_binding_site(pattern, bytes) else {
        return;
    };
    if !site.name.starts_with('_') {
        out.push(site);
    }
}

fn push_nested_pattern_bindings(
    pattern: Node<'_>,
    skip_id: Option<usize>,
    bytes: &[u8],
    out: &mut Vec<BindingSite>,
) {
    let mut cursor = pattern.walk();
    for child in pattern.named_children(&mut cursor) {
        if child.kind() != "mutable_specifier" && Some(child.id()) != skip_id {
            push_pattern_bindings(child, bytes, out);
        }
    }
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
    fn collects_local_bindings_skipping_underscores_and_self() {
        let source = "\
impl Engine {
    fn step(&self, active: i32, _ignored: i32) {
        let mut local_x = active;
        let _discard = local_x;
    }
}
fn dead_helper() {}
pub fn exposed() {}
";
        let tree = parse_source(&RUST, source).unwrap();
        let root = tree.root_node();
        let bytes = source.as_bytes();

        let priv_fns = collect_private_functions(root, bytes);
        let names: Vec<&str> = priv_fns.iter().map(|site| site.name.as_str()).collect();
        assert_eq!(names, vec!["dead_helper"]);

        let fn_node = find_fn(root, "step", bytes).unwrap();
        let params = collect_fn_param_bindings(fn_node, bytes);
        assert_eq!(params[0].name, "active");
        let decl_names: Vec<String> = find_lets(fn_node)
            .into_iter()
            .flat_map(|declaration| collect_decl_bindings(declaration, bytes))
            .map(|site| site.name)
            .collect();
        assert_eq!(decl_names, vec!["local_x"]);
    }

    fn find_lets<'a>(node: Node<'a>) -> Vec<Node<'a>> {
        let mut out = Vec::new();
        if node.kind() == "let_declaration" {
            out.push(node);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            out.extend(find_lets(child));
        }
        out
    }

    fn find_fn<'a>(node: Node<'a>, target: &str, bytes: &[u8]) -> Option<Node<'a>> {
        if node.kind() == "function_item"
            && node
                .child_by_field_name("name")
                .and_then(|name_node| name_node.utf8_text(bytes).ok())
                == Some(target)
        {
            return Some(node);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if let Some(found) = find_fn(child, target, bytes) {
                return Some(found);
            }
        }
        None
    }
}
