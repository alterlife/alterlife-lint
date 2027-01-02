use tree_sitter::Node;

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

pub(super) fn is_local_var_binding(node: Node<'_>, parent: Node<'_>) -> bool {
    if node.kind() != "identifier" {
        return false;
    }
    if is_rust_local_root(node, parent) {
        return true;
    }
    is_in_rust_local_pattern(node, parent)
}

fn is_rust_local_root(child: Node<'_>, parent: Node<'_>) -> bool {
    match parent.kind() {
        "let_declaration" | "let_condition" | "for_expression" | "match_arm" => {
            is_field_match(parent, "pattern", child)
        }
        _ => false,
    }
}

fn is_field_match(parent: Node<'_>, field: &str, node: Node<'_>) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|target| target.id() == node.id())
}

fn is_in_rust_local_pattern(node: Node<'_>, first_parent: Node<'_>) -> bool {
    let mut child = node;
    let mut current = first_parent;
    loop {
        if !is_rust_pattern_step(child, current) {
            return false;
        }
        let Some(next_parent) = current.parent() else {
            return false;
        };
        if is_rust_local_root(current, next_parent) {
            return true;
        }
        child = current;
        current = next_parent;
    }
}

fn is_rust_pattern_step(child: Node<'_>, parent: Node<'_>) -> bool {
    match parent.kind() {
        "mut_pattern" | "ref_pattern" | "reference_pattern" | "tuple_pattern" | "slice_pattern"
        | "or_pattern" | "struct_pattern" => true,
        "match_pattern" => !is_field_match(parent, "condition", child),
        "tuple_struct_pattern" => !is_field_match(parent, "type", child),
        "field_pattern" => is_field_match(parent, "pattern", child),
        "captured_pattern" => parent
            .named_child(0)
            .is_some_and(|first| first.id() == child.id()),
        _ => false,
    }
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

pub(super) fn is_test_module(node: Node<'_>, bytes: &[u8]) -> bool {
    if node.kind() != "mod_item" {
        return false;
    }
    let mut previous = node.prev_sibling();
    while let Some(sibling) = previous {
        if sibling.kind() != "attribute_item" {
            break;
        }
        if is_cfg_test_attribute(sibling, bytes) {
            return true;
        }
        previous = sibling.prev_sibling();
    }
    false
}

fn is_cfg_test_attribute(attribute_item: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = attribute_item.walk();
    let Some(attribute) = attribute_item
        .named_children(&mut cursor)
        .find(|child| child.kind() == "attribute")
    else {
        return false;
    };
    let is_cfg = attribute
        .named_child(0)
        .and_then(|child| child.utf8_text(bytes).ok())
        .is_some_and(|name| name == "cfg");
    if !is_cfg {
        return false;
    }
    let Some(arguments) = attribute.child_by_field_name("arguments") else {
        return false;
    };
    if arguments.named_child_count() != 1 {
        return false;
    }
    arguments.named_child(0).is_some_and(|child| {
        child.kind() == "identifier" && child.utf8_text(bytes).ok() == Some("test")
    })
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
#[doc = \"Runs outside cfg(test)\"]
mod doc_prod {}
#[cfg(any(feature = \"prod\", cfg(test)))]
mod composite_prod {}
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

    fn collect_rust_locals_and_kinds(source: &str) -> (Vec<String>, Vec<String>) {
        let tree = parse_source(&RUST, source).unwrap();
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
    fn identifies_rust_local_var_bindings_and_shorthand_node_kinds() {
        let source = "\
struct User { name: String, role: String }
fn run_task(param_one: usize, mut param_two: usize) -> usize {
    let direct_var = param_one + param_two;
    let mut mutable_var = direct_var;
    let (tuple_first, &tuple_second) = (1, &2);
    let [slice_first, slice_second] = [1, 2];
    let User { name: renamed_name, role } = User { name: String::new(), role: String::new() };
    let _built = User { name: renamed_name, role };
    for loop_elem in [1, 2] {
        mutable_var += loop_elem;
    }
    if let Some(if_let_val) = Some(1) {
        mutable_var += if_let_val;
    }
    while let Some(while_val) = None::<usize> {
        mutable_var += while_val;
    }
    match Some(1usize) {
        Some(matched_val @ 1..=5) => mutable_var + matched_val,
        Some(other_val) => other_val,
        None => 0,
    }
}
";
        let (local_bindings, node_kinds) = collect_rust_locals_and_kinds(source);
        assert!(node_kinds
            .iter()
            .any(|kind| kind == "shorthand_field_initializer"));
        assert!(node_kinds
            .iter()
            .any(|kind| kind == "shorthand_field_identifier"));
        assert!(node_kinds.iter().any(|kind| kind == "field_identifier"));
        let expected = [
            "direct_var",
            "mutable_var",
            "tuple_first",
            "tuple_second",
            "slice_first",
            "slice_second",
            "renamed_name",
            "loop_elem",
            "if_let_val",
            "while_val",
            "matched_val",
            "other_val",
        ];
        assert!(expected
            .iter()
            .all(|name| local_bindings.iter().any(|found| found == name)));
        let excluded = ["run_task", "param_one", "param_two", "role", "name"];
        assert!(excluded
            .iter()
            .all(|name| !local_bindings.iter().any(|found| found == name)));
    }
}
