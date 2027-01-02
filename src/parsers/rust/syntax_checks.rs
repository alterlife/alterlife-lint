use tree_sitter::Node;

use crate::parsers::is_comment_kind;

pub(super) fn has_boolean_return(node: Node<'_>, bytes: &[u8]) -> bool {
    if let Some(ret_node) = node.child_by_field_name("return_type") {
        return ret_node
            .utf8_text(bytes)
            .ok()
            .is_some_and(|raw| raw.trim().trim_start_matches("->").trim() == "bool");
    }
    node.kind() == "function_item"
        && node
            .utf8_text(bytes)
            .ok()
            .and_then(|raw| raw.split('{').next())
            .is_some_and(|sig| sig.trim_end().ends_with("-> bool"))
}

pub(super) fn is_binding_identifier(node: Node<'_>, parent: Node<'_>) -> bool {
    if matches!(
        parent.kind(),
        "closure_parameters"
            | "mut_pattern"
            | "tuple_pattern"
            | "reference_pattern"
            | "ref_pattern"
    ) {
        return node.kind() == "identifier";
    }
    if parent.kind() == "tuple_struct_pattern" {
        return node.kind() == "identifier"
            && parent
                .child_by_field_name("type")
                .is_none_or(|type_node| type_node.id() != node.id());
    }
    matches!(
        parent.kind(),
        "let_declaration"
            | "let_condition"
            | "for_expression"
            | "parameter"
            | "function_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "const_item"
            | "type_item"
    ) && parent
        .child_by_field_name("pattern")
        .or_else(|| parent.child_by_field_name("name"))
        .is_some_and(|target| target.id() == node.id())
}

pub(super) fn is_suppressed_attr(node: Node<'_>, bytes: &[u8]) -> bool {
    if !matches!(node.kind(), "attribute_item" | "inner_attribute_item") {
        return false;
    }
    let mut cursor = node.walk();
    let Some(attribute) = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "attribute")
    else {
        return false;
    };
    is_allow_attribute(attribute, bytes)
}

fn is_allow_attribute(attribute: Node<'_>, bytes: &[u8]) -> bool {
    let Some(name) = attribute
        .named_child(0)
        .and_then(|child| child.utf8_text(bytes).ok())
    else {
        return false;
    };
    name == "allow" || (name == "cfg_attr" && has_allow_in_cfg_attr(attribute, bytes))
}

fn has_allow_in_cfg_attr(attribute: Node<'_>, bytes: &[u8]) -> bool {
    let Some(arguments) = attribute.child_by_field_name("arguments") else {
        return false;
    };
    has_allow_in_token_tree(arguments, bytes)
}

fn has_allow_in_token_tree(arguments: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = arguments.walk();
    let children: Vec<Node<'_>> = arguments.named_children(&mut cursor).collect();
    children.windows(2).any(|pair| {
        if pair[0].kind() != "identifier" || pair[1].kind() != "token_tree" {
            return false;
        }
        match pair[0].utf8_text(bytes).ok() {
            Some("allow") => true,
            Some("cfg_attr") => has_allow_in_token_tree(pair[1], bytes),
            _ => false,
        }
    })
}

pub(crate) fn is_test_module(node: Node<'_>, bytes: &[u8]) -> bool {
    if node.kind() != "mod_item" {
        return false;
    }
    let mut previous = node.prev_sibling();
    while let Some(sibling) = previous {
        if is_comment_kind(sibling.kind()) {
            previous = sibling.prev_sibling();
            continue;
        }
        if sibling.kind() != "attribute_item" {
            break;
        }
        if is_cfg_test_attribute_item(sibling, bytes) {
            return true;
        }
        previous = sibling.prev_sibling();
    }
    false
}

pub(crate) fn is_test_module_attribute(node: Node<'_>, bytes: &[u8]) -> bool {
    if node.kind() != "attribute_item" {
        return false;
    }
    let mut next = node.next_sibling();
    while let Some(sibling) = next {
        if is_comment_kind(sibling.kind()) || sibling.kind() == "attribute_item" {
            next = sibling.next_sibling();
            continue;
        }
        return is_test_module(sibling, bytes);
    }
    false
}

fn is_cfg_test_attribute_item(attribute_item: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = attribute_item.walk();
    let Some(attribute) = attribute_item
        .named_children(&mut cursor)
        .find(|child| child.kind() == "attribute")
    else {
        return false;
    };
    let Some(name) = attribute
        .named_child(0)
        .and_then(|child| child.utf8_text(bytes).ok())
    else {
        return false;
    };
    if name != "cfg" {
        return false;
    }
    let Some(arguments) = attribute.child_by_field_name("arguments") else {
        return false;
    };
    is_cfg_test_token_tree(arguments, bytes)
}

fn is_cfg_test_token_tree(token_tree: Node<'_>, bytes: &[u8]) -> bool {
    let tokens = meaningful_tree_tokens(token_tree);
    if tokens.len() == 1 {
        return is_test_identifier(tokens[0], bytes);
    }
    if tokens.len() == 2
        && tokens[0].kind() == "identifier"
        && tokens[0].utf8_text(bytes).ok() == Some("all")
        && tokens[1].kind() == "token_tree"
    {
        return has_all_test_predicate(tokens[1], bytes);
    }
    false
}

fn has_all_test_predicate(inner_tree: Node<'_>, bytes: &[u8]) -> bool {
    let tokens = meaningful_tree_tokens(inner_tree);
    tokens
        .split(|token| token.kind() == ",")
        .any(|segment| segment.len() == 1 && is_test_identifier(segment[0], bytes))
}

fn meaningful_tree_tokens(token_tree: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = token_tree.walk();
    token_tree
        .children(&mut cursor)
        .filter(|child| !matches!(child.kind(), "(" | ")") && !is_comment_kind(child.kind()))
        .collect()
}

fn is_test_identifier(node: Node<'_>, bytes: &[u8]) -> bool {
    node.kind() == "identifier" && node.utf8_text(bytes).ok() == Some("test")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_source;
    use crate::parsers::rust::RUST;

    #[test]
    fn detects_cfg_test_bool_returns_and_bindings() {
        let source = "\
pub fn check_ready(mut flag: bool) -> bool {
    let picked = flag;
    picked
}
#[cfg(test)]
mod unit_suite {}
";
        let tree = parse_source(&RUST, source).unwrap();
        let bytes = source.as_bytes();
        let mut test_mods = 0usize;
        let mut bool_fns = 0usize;
        let mut bindings = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            test_mods += usize::from(is_test_module(node, bytes));
            if node.kind() == "function_item" && has_boolean_return(node, bytes) {
                bool_fns += 1;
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
        assert_eq!(test_mods, 1);
        assert_eq!(bool_fns, 1);
        assert!(bindings.contains(&"flag".to_string()));
        assert!(bindings.contains(&"picked".to_string()));
    }

    #[test]
    fn checks_allow_and_nested_cfg_attr_attributes() {
        let source = "\
#[allow(dead_code)]
#[allow (unused)]
#[cfg_attr(test, allow(clippy::all))]
#[cfg_attr(unix, cfg_attr(test, allow(dead_code)))]
#[disallow(unsafe_code)]
#[doc = \"example: #[allow(dead_code)]\"]
#[serde(alias = \"allow(all)\")]
fn run_checks() {}
";
        let tree = parse_source(&RUST, source).unwrap();
        let bytes = source.as_bytes();
        let mut allows = 0usize;
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            allows += usize::from(is_suppressed_attr(node, bytes));
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        assert_eq!(allows, 4);
    }

    #[test]
    fn distinguishes_cfg_test_modules_from_negated_or_doc_attributes() {
        let source = "\
#[cfg(test)]
// comment between attr and mod
mod direct_tests {}

#[cfg(all(test, unix))]
mod all_tests {}

#[cfg(not(test))]
mod non_test_prod {}

#[cfg(any(test, unix))]
mod shared_prod {}

#[cfg(all(not(test), unix))]
mod negated_all_prod {}

#[doc = \"cfg(test)\"]
mod doc_only_prod {}
";
        let tree = parse_source(&RUST, source).unwrap();
        let bytes = source.as_bytes();
        let mut detected_mods = Vec::new();
        let mut detected_attributes = 0usize;
        let mut cursor = tree.root_node().walk();
        for child in tree.root_node().children(&mut cursor) {
            if is_test_module(child, bytes) {
                let name = child
                    .child_by_field_name("name")
                    .unwrap()
                    .utf8_text(bytes)
                    .unwrap();
                detected_mods.push(name.to_string());
            }
            if is_test_module_attribute(child, bytes) {
                detected_attributes += 1;
            }
        }
        assert_eq!(detected_mods, vec!["direct_tests", "all_tests"]);
        assert_eq!(detected_attributes, 2);
    }
}
