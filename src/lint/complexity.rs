use tree_sitter::Node;

use crate::languages::{Analyzer, SyntaxKinds};
use crate::lint::{AstContext, LintSession, SourcePos};

/// Measures function body lines, statements, cyclomatic complexity, nesting, parameters, and returns.
pub fn check_function_limits(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    pos: SourcePos,
    session: &mut LintSession<'_>,
) {
    let syntax = ast_ctx.analyzer.syntax();
    let body_node = node.child_by_field_name("body").unwrap_or(node);
    let limits = &session.config.limits;

    let active_lines = count_active_lines(body_node, ast_ctx.analyzer, ast_ctx.bytes);
    if active_lines > limits.max_function_lines {
        session.emit(
            pos,
            "max-function-lines",
            format!(
                "Function body has {active_lines} lines (max {})",
                limits.max_function_lines
            ),
        );
    }
    let stmts = count_statements(body_node, syntax);
    if stmts > limits.max_statements {
        session.emit(
            pos,
            "max-statements",
            format!(
                "Function has {stmts} statements (max {})",
                limits.max_statements
            ),
        );
    }
    let complexity = 1 + count_branches(body_node, syntax, ast_ctx.bytes);
    if complexity > limits.max_complexity {
        session.emit(
            pos,
            "max-complexity",
            format!(
                "Cyclomatic complexity is {complexity} (max {})",
                limits.max_complexity
            ),
        );
    }
    let cognitive = compute_cognitive_complexity(body_node, syntax, ast_ctx.bytes);
    if cognitive > limits.max_cognitive_complexity {
        session.emit(
            pos,
            "max-cognitive-complexity",
            format!(
                "Cognitive complexity is {cognitive} (max {})",
                limits.max_cognitive_complexity
            ),
        );
    }
    check_nesting_params_returns(node, ast_ctx, pos, session);
    let max_chain = max_call_chain_depth(body_node, syntax);
    if max_chain > limits.max_chain_depth {
        session.emit(
            pos,
            "max-chain-depth",
            format!(
                "Call chain depth is {max_chain} (max {})",
                limits.max_chain_depth
            ),
        );
    }
}

fn check_nesting_params_returns(
    fn_node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    pos: SourcePos,
    session: &mut LintSession<'_>,
) {
    let syntax = ast_ctx.analyzer.syntax();
    let body_node = fn_node.child_by_field_name("body").unwrap_or(fn_node);
    let limits = &session.config.limits;
    let nesting = max_control_nesting(body_node, syntax, 0);
    if nesting > limits.max_nesting {
        session.emit(
            pos,
            "max-nesting",
            format!(
                "Control flow nesting depth is {nesting} (max {})",
                limits.max_nesting
            ),
        );
    }
    let params = count_params(fn_node, ast_ctx.analyzer, ast_ctx.bytes);
    if params > limits.max_params {
        session.emit(
            pos,
            "max-params",
            format!(
                "Function has {params} parameters (max {})",
                limits.max_params
            ),
        );
    }
    let returns = count_returns(body_node, syntax);
    if returns > limits.max_returns {
        session.emit(
            pos,
            "max-returns",
            format!(
                "Function has {returns} return statements (max {})",
                limits.max_returns
            ),
        );
    }
}

fn count_active_lines(node: Node<'_>, analyzer: &dyn Analyzer, bytes: &[u8]) -> usize {
    let Ok(text) = node.utf8_text(bytes) else {
        return 0;
    };
    text.lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !analyzer.is_line_comment(trimmed)
        })
        .count()
}

fn count_statements(node: Node<'_>, syntax: &SyntaxKinds) -> usize {
    let mut count = usize::from(syntax.is_statement(node.kind()));
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if syntax.is_function(child.kind()) {
            continue;
        }
        count += count_statements(child, syntax);
    }
    count
}

fn count_branches(node: Node<'_>, syntax: &SyntaxKinds, bytes: &[u8]) -> usize {
    let is_logical = is_logical_op_node(node, syntax, bytes);
    let mut branches = usize::from(syntax.is_branch(node.kind()) || is_logical);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if syntax.is_function(child.kind()) {
            continue;
        }
        branches += count_branches(child, syntax, bytes);
    }
    branches
}

fn is_logical_op_node(node: Node<'_>, syntax: &SyntaxKinds, bytes: &[u8]) -> bool {
    if syntax.logical_operators.contains(&node.kind()) {
        return true;
    }
    if syntax.logical_operator_tokens.is_empty() || node.kind() != "binary_expression" {
        return false;
    }
    node.child_by_field_name("operator")
        .and_then(|op_node| op_node.utf8_text(bytes).ok())
        .is_some_and(|op| syntax.logical_operator_tokens.contains(&op))
}

fn max_control_nesting(node: Node<'_>, syntax: &SyntaxKinds, depth: usize) -> usize {
    let next_depth = if syntax.is_nesting(node.kind()) {
        depth + 1
    } else {
        depth
    };
    let mut max_seen = next_depth;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if syntax.is_function(child.kind()) {
            continue;
        }
        max_seen = max_seen.max(max_control_nesting(child, syntax, next_depth));
    }
    max_seen
}

fn count_params(node: Node<'_>, analyzer: &dyn Analyzer, bytes: &[u8]) -> usize {
    if node.child_by_field_name("parameter").is_some()
        && node.child_by_field_name("parameters").is_none()
    {
        return 1;
    }
    let Some(params) = node.child_by_field_name("parameters") else {
        return 0;
    };
    let mut count = 0;
    let mut cursor = params.walk();
    for child in params.named_children(&mut cursor) {
        if !analyzer.is_self_param(child, bytes) {
            count += 1;
        }
    }
    count
}

fn count_returns(node: Node<'_>, syntax: &SyntaxKinds) -> usize {
    let mut count = usize::from(syntax.is_exit(node.kind()) && node.kind().starts_with("return_"));
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if syntax.is_function(child.kind()) {
            continue;
        }
        count += count_returns(child, syntax);
    }
    count
}

struct CognitiveWalk<'a> {
    syntax: &'a SyntaxKinds,
    bytes: &'a [u8],
    total: usize,
}

fn compute_cognitive_complexity(body: Node<'_>, syntax: &SyntaxKinds, bytes: &[u8]) -> usize {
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
    prev_op: Option<&str>,
    walk: &mut CognitiveWalk<'_>,
) {
    if walk.syntax.is_function(node.kind()) {
        return;
    }
    if let Some(op) = logical_op_token(node, walk.syntax, walk.bytes) {
        if prev_op != Some(op) {
            walk.total += 1;
        }
        walk_children_cognitive(node, nesting, Some(op), walk);
        return;
    }
    if is_if_node(node.kind()) {
        visit_if_cognitive(node, nesting, walk);
        return;
    }
    if is_flat_else_clause(node.kind()) {
        walk.total += 1;
        walk_children_cognitive(node, nesting + 1, None, walk);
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
    if let Some(cond) = node.child_by_field_name("condition") {
        walk_cognitive(cond, nesting, None, walk);
    }
    if let Some(cons) = node.child_by_field_name("consequence") {
        walk_cognitive(cons, nesting + 1, None, walk);
    }
    if let Some(alt) = node.child_by_field_name("alternative") {
        let alt_nesting = if is_else_if_child(alt) {
            nesting
        } else {
            nesting + 1
        };
        walk_cognitive(alt, alt_nesting, None, walk);
    }
    if node.kind() == "if_statement" {
        visit_python_elif_else(node, nesting, walk);
    }
}

fn visit_python_elif_else(node: Node<'_>, nesting: usize, walk: &mut CognitiveWalk<'_>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "elif_clause" {
            walk.total += 1;
            walk_children_cognitive(child, nesting + 1, None, walk);
        }
    }
}

fn is_if_alternative(parent: Node<'_>, child: Node<'_>) -> bool {
    is_if_node(parent.kind())
        && parent
            .child_by_field_name("alternative")
            .is_some_and(|alt| alt.id() == child.id())
}

fn is_else_if_child(alt: Node<'_>) -> bool {
    if is_if_node(alt.kind()) {
        return true;
    }
    alt.kind() == "else_clause"
        && alt
            .named_child(0)
            .is_some_and(|inner| is_if_node(inner.kind()))
}

fn walk_children_cognitive(
    node: Node<'_>,
    nesting: usize,
    prev_op: Option<&str>,
    walk: &mut CognitiveWalk<'_>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_cognitive(child, nesting, prev_op, walk);
    }
}

fn is_if_node(kind: &str) -> bool {
    matches!(kind, "if_expression" | "if_statement")
}

fn is_flat_else_clause(kind: &str) -> bool {
    kind == "else_clause"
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
    let op = node
        .child_by_field_name("operator")
        .and_then(|op_node| op_node.utf8_text(bytes).ok())?;
    syntax.logical_operator_tokens.contains(&op).then_some(op)
}

fn max_call_chain_depth(body: Node<'_>, syntax: &SyntaxKinds) -> usize {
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
        let Some(recv) = callee
            .child_by_field_name("value")
            .or_else(|| callee.child_by_field_name("object"))
        else {
            break;
        };
        node = recv;
    }
    depth
}

fn is_call_node(kind: &str) -> bool {
    matches!(kind, "call_expression" | "call")
}

fn is_callee_receiver(node: Node<'_>) -> bool {
    node.parent().is_some_and(|parent| {
        matches!(
            parent.kind(),
            "field_expression" | "member_expression" | "attribute"
        )
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::LintConfig;
    use crate::languages::python::PYTHON;
    use crate::languages::rust::RUST;
    use crate::languages::{parse_source, Analyzer};

    use super::*;

    fn analyze_first_fn(analyzer: &'static dyn Analyzer, source: &str) -> Vec<String> {
        let tree = parse_source(analyzer, source).unwrap();
        let root = tree.root_node();
        let fn_node = find_first_fn(root, analyzer.syntax()).unwrap();
        let cfg = LintConfig::default();
        let mut session = LintSession::new(&cfg, Path::new("demo.rs"));
        let ast_ctx = AstContext {
            analyzer,
            bytes: source.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        let pos = SourcePos { line: 1, column: 1 };
        check_function_limits(fn_node, &ast_ctx, pos, &mut session);
        session.diagnostics.into_iter().map(|d| d.rule).collect()
    }

    fn find_first_fn<'a>(node: Node<'a>, syntax: &SyntaxKinds) -> Option<Node<'a>> {
        if syntax.is_function(node.kind()) {
            return Some(node);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if let Some(found) = find_first_fn(child, syntax) {
                return Some(found);
            }
        }
        None
    }

    #[test]
    fn flags_nesting_params_and_complexity_but_stops_at_nested_closures() {
        let deep = "fn f(a: i32, b: i32, c: i32, d: i32, e: i32, g: i32) {\n  if a > 0 { if b > 0 { if c > 0 { if d > 0 {} } } }\n}\n";
        let rules = analyze_first_fn(&RUST, deep);
        assert!(rules.contains(&"max-params".to_string()));
        assert!(rules.contains(&"max-nesting".to_string()));

        let with_closure = "fn outer() {\n  let cb = |x: i32| { if x > 0 && x < 9 && x != 3 && x != 4 && x != 5 && x != 6 && x != 7 {} };\n}\n";
        assert!(!analyze_first_fn(&RUST, with_closure).contains(&"max-complexity".to_string()));

        let py_branches = "def pick(code: int, x: int) -> bool:\n  return (code == 1 or code == 2 or code == 3 or code == 4 or code == 5 or code == 6 or code == 7) and x > 0\n";
        assert!(!analyze_first_fn(&PYTHON, py_branches).contains(&"max-complexity".to_string()));
    }

    #[test]
    fn flags_cognitive_complexity_and_deep_method_chains() {
        let tangled = "\
fn tangled(a: bool, b: bool, c: bool, d: bool) {
    if a || b {
        for _ in 0..2 {
            if b {
                while c {
                    if d { let _ = 1; }
                }
            }
        }
    }
}
";
        assert!(analyze_first_fn(&RUST, tangled).contains(&"max-cognitive-complexity".to_string()));

        let chained = "fn pipe(xs: Vec<i32>) { xs.iter().copied().filter(|x| *x > 0).map(|x| x + 1).rev().collect::<Vec<_>>(); }\n";
        assert!(analyze_first_fn(&RUST, chained).contains(&"max-chain-depth".to_string()));
    }
}
