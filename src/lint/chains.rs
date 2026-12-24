use tree_sitter::Node;

use crate::languages::SyntaxKinds;

pub(super) fn max_call_chain_depth(body: Node<'_>, syntax: &SyntaxKinds) -> usize {
    let mut max_seen = 0usize;
    walk_call_chains(body, syntax, &mut max_seen);
    max_seen
}

fn walk_call_chains(node: Node<'_>, syntax: &SyntaxKinds, max_seen: &mut usize) {
    if syntax.is_function(node.kind()) {
        return;
    }
    if is_call_node(node.kind()) && !is_callee_receiver(node) {
        *max_seen = (*max_seen).max(call_chain_len(node));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_call_chains(child, syntax, max_seen);
    }
}

fn call_chain_len(mut node: Node<'_>) -> usize {
    let mut depth = 0usize;
    while is_call_node(node.kind()) {
        let Some(raw_callee) = node.child_by_field_name("function") else {
            break;
        };
        let callee = if raw_callee.kind() == "generic_function" {
            raw_callee
                .child_by_field_name("function")
                .unwrap_or(raw_callee)
        } else {
            raw_callee
        };
        if !matches!(
            callee.kind(),
            "field_expression" | "member_expression" | "attribute"
        ) {
            break;
        }
        depth += 1;
        let Some(receiver) = callee
            .child_by_field_name("value")
            .or_else(|| callee.child_by_field_name("object"))
        else {
            break;
        };
        node = receiver;
    }
    depth
}

fn is_call_node(kind: &str) -> bool {
    matches!(kind, "call_expression" | "call")
}

fn is_callee_receiver(node: Node<'_>) -> bool {
    let Some(member) = node.parent() else {
        return false;
    };
    if !matches!(
        member.kind(),
        "field_expression" | "member_expression" | "attribute"
    ) {
        return false;
    }
    let Some(mut parent) = member.parent() else {
        return false;
    };
    if parent.kind() == "generic_function" {
        let Some(call_parent) = parent.parent() else {
            return false;
        };
        parent = call_parent;
    }
    is_call_node(parent.kind())
        && parent
            .child_by_field_name("function")
            .is_some_and(|callee| {
                callee.id() == member.id()
                    || callee
                        .child_by_field_name("function")
                        .is_some_and(|inner| inner.id() == member.id())
            })
}
