use tree_sitter::Node;

use crate::parsers::{SafetyFinding, SafetyKind};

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

pub(super) fn is_debug_print(node: Node<'_>, bytes: &[u8]) -> bool {
    macro_name(node, bytes) == Some("dbg")
}

pub(super) fn is_cli_stdio_print(node: Node<'_>, bytes: &[u8]) -> bool {
    matches!(macro_name(node, bytes), Some("println" | "eprintln"))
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

pub(super) fn check_swallowed_error(node: Node<'_>, bytes: &[u8]) -> Option<&'static str> {
    if node.kind() == "expression_statement"
        && node
            .named_child(0)
            .is_some_and(|inner| is_field_call(inner, bytes, "ok"))
    {
        return Some("Discarded .ok() result swallows error");
    }
    None
}

fn macro_name<'a>(node: Node<'_>, bytes: &'a [u8]) -> Option<&'a str> {
    if node.kind() != "macro_invocation" {
        return None;
    }
    node.child_by_field_name("macro")
        .and_then(|mac_node| mac_node.utf8_text(bytes).ok())
}

pub(super) fn check_safety(node: Node<'_>, bytes: &[u8]) -> Option<SafetyFinding> {
    if node.kind() == "unsafe_block" {
        return Some(SafetyFinding {
            kind: SafetyKind::Unsafe,
            message: "unsafe block is disallowed",
        });
    }
    if node.kind() == "function_item" && is_unsafe_rust_fn(node, bytes) {
        return Some(SafetyFinding {
            kind: SafetyKind::Unsafe,
            message: "unsafe fn is disallowed",
        });
    }
    if is_field_call(node, bytes, "unwrap") {
        return Some(SafetyFinding {
            kind: SafetyKind::Unwrap,
            message: ".unwrap() is disallowed outside tests",
        });
    }
    if is_field_call(node, bytes, "expect") {
        return Some(SafetyFinding {
            kind: SafetyKind::Unwrap,
            message: ".expect() panics instead of propagating error",
        });
    }
    None
}

pub(super) fn is_statement_exit_if(node: Node<'_>) -> bool {
    if node.kind() != "if_expression" {
        return false;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    if parent.kind() == "expression_statement" {
        return true;
    }
    parent.kind() == "block" && node.next_named_sibling().is_some()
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
        if sibling
            .utf8_text(bytes)
            .is_ok_and(|text| text.contains("cfg(test)"))
        {
            return true;
        }
        previous = sibling.prev_sibling();
    }
    false
}

fn is_unsafe_rust_fn(node: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = node.walk();
    let is_unsafe = node.children(&mut cursor).any(|child| {
        child.kind() == "function_modifiers"
            && child
                .utf8_text(bytes)
                .is_ok_and(|text| text.contains("unsafe"))
    });
    is_unsafe
}

fn is_field_call(node: Node<'_>, bytes: &[u8], method: &str) -> bool {
    if node.kind() != "call_expression" {
        return false;
    }
    let Some(func) = node.child_by_field_name("function") else {
        return false;
    };
    if func.kind() != "field_expression" {
        return false;
    }
    func.child_by_field_name("field")
        .and_then(|field| field.utf8_text(bytes).ok())
        == Some(method)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_source;
    use crate::parsers::rust::RUST;

    #[derive(Default)]
    struct RustScan {
        safety: Vec<SafetyKind>,
        dbg_count: usize,
        test_mods: usize,
        exit_ifs: usize,
        bool_fns: usize,
        bindings: Vec<String>,
    }

    fn scan(node: Node<'_>, bytes: &[u8], out: &mut RustScan) {
        if let Some(finding) = check_safety(node, bytes) {
            out.safety.push(finding.kind);
        }
        out.dbg_count += usize::from(is_debug_print(node, bytes));
        out.test_mods += usize::from(is_test_module(node, bytes));
        out.exit_ifs += usize::from(is_statement_exit_if(node));
        if node.kind() == "function_item" && has_boolean_return(node, bytes) {
            out.bool_fns += 1;
        }
        if node.kind() == "identifier" {
            if let Some(parent) = node
                .parent()
                .filter(|parent| is_binding_identifier(node, *parent))
            {
                let _ = parent;
                out.bindings
                    .push(node.utf8_text(bytes).unwrap().to_string());
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            scan(child, bytes, out);
        }
    }

    #[test]
    fn detects_rust_safety_cfg_test_bool_returns_and_value_if() {
        let source = "\
pub unsafe fn raw_op() {}
pub fn check_ready(mut flag: bool) -> bool {
    let picked = if flag { return true; } else { false };
    dbg!(picked);
    Some(picked).unwrap()
}
#[cfg(test)]
mod unit_suite {}
";
        let tree = parse_source(&RUST, source).unwrap();
        let mut found = RustScan::default();
        scan(tree.root_node(), source.as_bytes(), &mut found);

        assert!(found.safety.contains(&SafetyKind::Unsafe));
        assert!(found.safety.contains(&SafetyKind::Unwrap));
        assert_eq!(found.dbg_count, 1);
        assert_eq!(found.test_mods, 1);
        assert_eq!(found.exit_ifs, 0);
        assert_eq!(found.bool_fns, 1);
        assert!(found.bindings.contains(&"flag".to_string()));
        assert!(found.bindings.contains(&"picked".to_string()));
    }

    #[test]
    fn checks_allow_attributes_swallowed_ok_expect_and_cli_stdio() {
        let source = "\
#[allow(dead_code)]
#[allow (unused)]
#[cfg_attr(test, allow(clippy::all))]
#[cfg_attr(unix, cfg_attr(test, allow(dead_code)))]
#[disallow(unsafe_code)]
#[doc = \"example: #[allow(dead_code)]\"]
#[serde(alias = \"allow(all)\")]
fn run_checks(raw: &str) {
    println!(\"hi\");
    eprintln!(\"err\");
    raw.parse::<i32>().ok();
    let _ = raw.parse::<i32>().ok();
    let _ = raw.parse::<i32>().expect(\"bad\");
}
";
        let tree = parse_source(&RUST, source).unwrap();
        let bytes = source.as_bytes();
        let mut allows = 0usize;
        let mut swallowed = 0usize;
        let mut unwraps = 0usize;
        let mut stdio = 0usize;
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            allows += usize::from(is_suppressed_attr(node, bytes));
            swallowed += usize::from(check_swallowed_error(node, bytes).is_some());
            unwraps += usize::from(check_safety(node, bytes).is_some());
            stdio += usize::from(is_cli_stdio_print(node, bytes));
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        assert_eq!(allows, 4);
        assert_eq!(swallowed, 1);
        assert_eq!(unwraps, 1);
        assert_eq!(stdio, 2);
    }
}
