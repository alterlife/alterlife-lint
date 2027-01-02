use tree_sitter::Node;

use crate::parsers::ParserKind;

use super::rename_guards::is_rename_scope_function;

#[derive(Clone, Copy)]
pub struct BindingScope {
    pub scope_start: usize,
    pub scope_end: usize,
    pub available_after: usize,
    pub excluded_start: usize,
    pub excluded_end: usize,
}

impl BindingScope {
    pub fn is_reference_covered(self, start_byte: usize, end_byte: usize) -> bool {
        let inside_scope = start_byte >= self.scope_start && end_byte <= self.scope_end;
        let after_binding = start_byte >= self.available_after;
        let in_excluded = self.excluded_start < self.excluded_end
            && start_byte >= self.excluded_start
            && end_byte <= self.excluded_end;
        inside_scope && after_binding && !in_excluded
    }
}

pub fn compute_binding_scope(
    kind: ParserKind,
    binding_node: Node<'_>,
    body_node: Node<'_>,
) -> Option<BindingScope> {
    match kind {
        ParserKind::Python => compute_python_binding_scope(binding_node, body_node),
        ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript => {
            compute_script_binding_scope(binding_node, body_node)
        }
        ParserKind::Rust => compute_rust_binding_scope(binding_node, body_node),
    }
}

fn compute_python_binding_scope(
    binding_node: Node<'_>,
    body_node: Node<'_>,
) -> Option<BindingScope> {
    let mut current = binding_node;
    while let Some(parent) = current.parent() {
        if let Some(scope) = python_scope_for_root(parent, binding_node, body_node) {
            return Some(scope);
        }
        if parent.id() == body_node.id() {
            break;
        }
        current = parent;
    }
    None
}

fn python_scope_for_root(
    root: Node<'_>,
    binding_node: Node<'_>,
    body_node: Node<'_>,
) -> Option<BindingScope> {
    match root.kind() {
        "for_in_clause" => {
            let comprehension = find_enclosing_kind(
                root,
                body_node,
                &[
                    "list_comprehension",
                    "dictionary_comprehension",
                    "set_comprehension",
                    "generator_expression",
                ],
            )?;
            let excluded_start = first_for_in_start(comprehension).unwrap_or(root.start_byte());
            let excluded_end = root
                .child_by_field_name("right")
                .map_or(root.end_byte(), |node| node.end_byte());
            Some(BindingScope {
                scope_start: comprehension.start_byte(),
                scope_end: comprehension.end_byte(),
                available_after: comprehension.start_byte(),
                excluded_start,
                excluded_end,
            })
        }
        "as_pattern_target" => {
            if let Some(except_node) = find_enclosing_kind(root, body_node, &["except_clause"]) {
                return Some(plain_scope(except_node, binding_node.end_byte()));
            }
            let fn_body = find_enclosing_fn_body(ParserKind::Python, root, body_node);
            let available = root
                .parent()
                .map_or(root.end_byte(), |node| node.end_byte());
            Some(plain_scope(fn_body, available))
        }
        "for_statement" => {
            let fn_body = find_enclosing_fn_body(ParserKind::Python, root, body_node);
            let available = root
                .child_by_field_name("right")
                .map_or(root.end_byte(), |node| node.end_byte());
            Some(plain_scope(fn_body, available))
        }
        "assignment" | "named_expression" => {
            let fn_body = find_enclosing_fn_body(ParserKind::Python, root, body_node);
            Some(plain_scope(fn_body, root.end_byte()))
        }
        _ => None,
    }
}

fn compute_script_binding_scope(
    binding_node: Node<'_>,
    body_node: Node<'_>,
) -> Option<BindingScope> {
    let mut current = binding_node;
    while let Some(parent) = current.parent() {
        if let Some(scope) = script_scope_for_root(parent, body_node) {
            return Some(scope);
        }
        if parent.id() == body_node.id() {
            break;
        }
        current = parent;
    }
    None
}

fn script_scope_for_root(root: Node<'_>, body_node: Node<'_>) -> Option<BindingScope> {
    match root.kind() {
        "variable_declarator" => {
            let is_var = root
                .parent()
                .is_some_and(|parent| parent.kind() == "variable_declaration");
            let scope_node = if is_var {
                find_enclosing_fn_body(ParserKind::TypeScript, root, body_node)
            } else {
                find_enclosing_kind(
                    root,
                    body_node,
                    &["statement_block", "for_statement", "switch_body"],
                )
                .unwrap_or(body_node)
            };
            Some(plain_scope(scope_node, root.end_byte()))
        }
        "for_in_statement" => {
            let available = root
                .child_by_field_name("right")
                .map_or(root.end_byte(), |node| node.end_byte());
            Some(plain_scope(root, available))
        }
        "catch_clause" => {
            let available = root
                .child_by_field_name("body")
                .map_or(root.end_byte(), |node| node.start_byte());
            Some(plain_scope(root, available))
        }
        _ => None,
    }
}

fn compute_rust_binding_scope(binding_node: Node<'_>, body_node: Node<'_>) -> Option<BindingScope> {
    let mut current = binding_node;
    while let Some(parent) = current.parent() {
        if let Some(scope) = rust_scope_for_root(parent, binding_node, body_node) {
            return Some(scope);
        }
        if parent.id() == body_node.id() {
            break;
        }
        current = parent;
    }
    None
}

fn rust_scope_for_root(
    root: Node<'_>,
    binding_node: Node<'_>,
    body_node: Node<'_>,
) -> Option<BindingScope> {
    match root.kind() {
        "let_declaration" => {
            let block = find_enclosing_kind(root, body_node, &["block"]).unwrap_or(body_node);
            Some(plain_scope(block, root.end_byte()))
        }
        "for_expression" => {
            let available = root
                .child_by_field_name("body")
                .map_or(root.end_byte(), |node| node.start_byte());
            Some(plain_scope(root, available))
        }
        "let_condition" => {
            let owner = root.parent()?;
            let scope_node = match owner.kind() {
                "if_expression" => owner.child_by_field_name("consequence")?,
                "while_expression" => owner.child_by_field_name("body")?,
                _ => return None,
            };
            Some(plain_scope(scope_node, root.end_byte()))
        }
        "match_arm" => Some(plain_scope(root, binding_node.end_byte())),
        _ => None,
    }
}

fn first_for_in_start(comprehension: Node<'_>) -> Option<usize> {
    let mut cursor = comprehension.walk();
    let start = comprehension
        .named_children(&mut cursor)
        .find(|child| child.kind() == "for_in_clause")
        .map(|clause| clause.start_byte());
    start
}

fn plain_scope(scope_node: Node<'_>, available_after: usize) -> BindingScope {
    BindingScope {
        scope_start: scope_node.start_byte(),
        scope_end: scope_node.end_byte(),
        available_after,
        excluded_start: 0,
        excluded_end: 0,
    }
}

fn find_enclosing_kind<'a>(start: Node<'a>, limit: Node<'a>, kinds: &[&str]) -> Option<Node<'a>> {
    let mut current = start;
    while let Some(parent) = current.parent() {
        if kinds.contains(&parent.kind()) {
            return Some(parent);
        }
        if parent.id() == limit.id() {
            return kinds.contains(&limit.kind()).then_some(limit);
        }
        current = parent;
    }
    None
}

fn find_enclosing_fn_body<'a>(kind: ParserKind, start: Node<'a>, body_node: Node<'a>) -> Node<'a> {
    let mut current = start;
    while let Some(parent) = current.parent() {
        if parent.id() == body_node.id() {
            return body_node;
        }
        if is_rename_scope_function(kind, parent.kind()) {
            if let Some(inner_body) = parent.child_by_field_name("body") {
                return inner_body;
            }
        }
        current = parent;
    }
    body_node
}
