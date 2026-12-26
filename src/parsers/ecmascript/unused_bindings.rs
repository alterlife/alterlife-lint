use tree_sitter::Node;

use crate::parsers::{make_binding_site, BindingSite};

pub(super) fn is_non_value_ref(node: Node<'_>, parent: Node<'_>) -> bool {
    let field = match parent.kind() {
        "member_expression" => "property",
        "assignment_expression" => "left",
        "pair" => "key",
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
        match child.kind() {
            "function_declaration" | "generator_function_declaration" => {
                push_private_fn_name(child.child_by_field_name("name"), bytes, &mut out);
            }
            "lexical_declaration" | "variable_declaration" => {
                collect_top_arrow_fns(child, bytes, &mut out);
            }
            _ => {}
        }
    }
    out
}

fn collect_top_arrow_fns(declaration: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let mut cursor = declaration.walk();
    for child in declaration.named_children(&mut cursor) {
        if child.kind() != "variable_declarator" {
            continue;
        }
        let is_fn = child
            .child_by_field_name("value")
            .is_some_and(|rhs| matches!(rhs.kind(), "arrow_function" | "function_expression"));
        if is_fn {
            push_private_fn_name(child.child_by_field_name("name"), bytes, out);
        }
    }
}

fn push_private_fn_name(node: Option<Node<'_>>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let Some(name_node) = node.filter(|candidate| candidate.kind() == "identifier") else {
        return;
    };
    if let Some(site) = make_binding_site(name_node, bytes) {
        if !matches!(site.name.as_str(), "main" | "getStaticPaths" | "load") {
            out.push(site);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::ecmascript::TYPESCRIPT;
    use crate::parsers::parse_source;

    #[test]
    fn collects_private_script_functions_only() {
        let source = "function deadFn() {}\nexport function exportedFn() {}\n";
        let tree = parse_source(&TYPESCRIPT, source).unwrap();
        let priv_fns: Vec<String> = collect_private_functions(tree.root_node(), source.as_bytes())
            .into_iter()
            .map(|site| site.name)
            .collect();
        assert_eq!(priv_fns, vec!["deadFn"]);
    }
}
