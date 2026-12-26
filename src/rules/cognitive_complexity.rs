use tree_sitter::Node;

use crate::parsers::{is_comment_kind, SyntaxKinds};

struct CognitiveWalk<'a> {
    syntax: &'a SyntaxKinds,
    bytes: &'a [u8],
    total: usize,
}

pub(super) fn compute_cognitive_complexity(
    body: Node<'_>,
    syntax: &SyntaxKinds,
    bytes: &[u8],
) -> usize {
    let mut walk = CognitiveWalk {
        syntax,
        bytes,
        total: 0,
    };
    walk_cognitive(body, 0, None, &mut walk);
    walk.total
}

fn walk_cognitive(
    node: Node<'_>,
    nesting: usize,
    previous_operator: Option<&str>,
    walk: &mut CognitiveWalk<'_>,
) {
    if walk.syntax.is_function(node.kind()) {
        return;
    }
    if let Some(operator) = logical_op_token(node, walk.syntax, walk.bytes) {
        if previous_operator != Some(operator) {
            walk.total += 1;
        }
        walk_children_cognitive(node, nesting, Some(operator), walk);
        return;
    }
    if is_if_node(node.kind()) {
        visit_if_cognitive(node, nesting, walk);
        return;
    }
    let adds_nesting = is_cognitive_nesting_branch(node.kind());
    if adds_nesting {
        walk.total += 1 + nesting;
    }
    walk_children_cognitive(node, nesting + usize::from(adds_nesting), None, walk);
}

fn visit_if_cognitive(node: Node<'_>, nesting: usize, walk: &mut CognitiveWalk<'_>) {
    let is_else_if = node
        .parent()
        .is_some_and(|parent| parent.kind() == "else_clause" || is_if_alternative(parent, node));
    walk.total += if is_else_if { 1 } else { 1 + nesting };
    if node.kind() == "if_statement" && has_python_clauses(node) {
        visit_python_if(node, nesting, walk);
        return;
    }
    if let Some(condition) = node.child_by_field_name("condition") {
        walk_cognitive(condition, nesting, None, walk);
    }
    if let Some(consequence) = node.child_by_field_name("consequence") {
        walk_cognitive(consequence, nesting + 1, None, walk);
    }
    if let Some(alternative) = node.child_by_field_name("alternative") {
        visit_else_alternative(alternative, nesting, walk);
    }
}

fn has_python_clauses(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(child.kind(), "elif_clause" | "else_clause") {
            return child.child_by_field_name("consequence").is_some()
                || child.child_by_field_name("body").is_some();
        }
    }
    false
}

fn visit_python_if(node: Node<'_>, nesting: usize, walk: &mut CognitiveWalk<'_>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "elif_clause" => {
                walk.total += 1;
                if let Some(condition) = child.child_by_field_name("condition") {
                    walk_cognitive(condition, nesting, None, walk);
                }
                if let Some(consequence) = child.child_by_field_name("consequence") {
                    walk_cognitive(consequence, nesting + 1, None, walk);
                }
            }
            "else_clause" => {
                walk.total += 1;
                walk_children_cognitive(child, nesting + 1, None, walk);
            }
            _ => {
                let is_condition = node
                    .child_by_field_name("condition")
                    .is_some_and(|condition| condition.id() == child.id());
                walk_cognitive(
                    child,
                    if is_condition { nesting } else { nesting + 1 },
                    None,
                    walk,
                );
            }
        }
    }
}

fn visit_else_alternative(alternative: Node<'_>, nesting: usize, walk: &mut CognitiveWalk<'_>) {
    if is_if_node(alternative.kind()) {
        walk_cognitive(alternative, nesting, None, walk);
        return;
    }
    if alternative.kind() == "else_clause" {
        let mut cursor = alternative.walk();
        let inner_if = alternative
            .named_children(&mut cursor)
            .find(|child| !is_comment_kind(child.kind()))
            .filter(|child| is_if_node(child.kind()));
        if let Some(nested_if) = inner_if {
            walk_cognitive(nested_if, nesting, None, walk);
            return;
        }
        walk.total += 1;
        walk_children_cognitive(alternative, nesting + 1, None, walk);
        return;
    }
    walk_cognitive(alternative, nesting + 1, None, walk);
}

fn is_if_alternative(parent: Node<'_>, child: Node<'_>) -> bool {
    is_if_node(parent.kind())
        && parent
            .child_by_field_name("alternative")
            .is_some_and(|alternative| alternative.id() == child.id())
}

fn walk_children_cognitive(
    node: Node<'_>,
    nesting: usize,
    previous_operator: Option<&str>,
    walk: &mut CognitiveWalk<'_>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_cognitive(child, nesting, previous_operator, walk);
    }
}

fn is_if_node(kind: &str) -> bool {
    matches!(kind, "if_expression" | "if_statement")
}

fn is_cognitive_nesting_branch(kind: &str) -> bool {
    matches!(
        kind,
        "for_expression"
            | "for_statement"
            | "for_in_statement"
            | "while_expression"
            | "while_statement"
            | "match_expression"
            | "switch_statement"
            | "catch_clause"
            | "except_clause"
            | "ternary_expression"
            | "conditional_expression"
    )
}

fn logical_op_token<'a>(node: Node<'_>, syntax: &SyntaxKinds, bytes: &'a [u8]) -> Option<&'a str> {
    if syntax.logical_operators.contains(&node.kind()) {
        return node
            .child_by_field_name("operator")
            .and_then(|op_node| op_node.utf8_text(bytes).ok());
    }
    if syntax.logical_operator_tokens.is_empty() || node.kind() != "binary_expression" {
        return None;
    }
    let operator = node
        .child_by_field_name("operator")
        .and_then(|op_node| op_node.utf8_text(bytes).ok())?;
    syntax
        .logical_operator_tokens
        .contains(&operator)
        .then_some(operator)
}
