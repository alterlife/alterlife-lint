use tree_sitter::Node;

use crate::lint::chains::max_call_chain_depth;
use crate::lint::{AstContext, LintSession, SourcePos};
use crate::parsers::{Analyzer, SyntaxKinds};

/// Measures function body lines, statements, cyclomatic complexity, nesting, parameters, and returns.
pub fn check_function_limits(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    position: SourcePos,
    session: &mut LintSession<'_>,
) {
    let syntax = ast_ctx.analyzer.syntax();
    let body_node = node.child_by_field_name("body").unwrap_or(node);
    let limits = &session.config.limits;

    let active_lines = count_active_lines(body_node, ast_ctx.analyzer, ast_ctx.bytes);
    if active_lines > limits.max_function_lines {
        session.emit(
            position,
            "complexity/max-function-lines",
            format!(
                "Function body has {active_lines} lines (max {})",
                limits.max_function_lines
            ),
        );
    }
    let statement_count = count_statements(body_node, syntax);
    if statement_count > limits.max_statements {
        session.emit(
            position,
            "complexity/max-statements",
            format!(
                "Function has {statement_count} statements (max {})",
                limits.max_statements
            ),
        );
    }
    let complexity = 1 + count_branches(body_node, syntax, ast_ctx.bytes);
    if complexity > limits.max_complexity {
        session.emit(
            position,
            "complexity/max-cyclomatic",
            format!(
                "Cyclomatic complexity is {complexity} (max {})",
                limits.max_complexity
            ),
        );
    }
    let cognitive = compute_cognitive_complexity(body_node, syntax, ast_ctx.bytes);
    if cognitive > limits.max_cognitive_complexity {
        session.emit(
            position,
            "complexity/max-cognitive",
            format!(
                "Cognitive complexity is {cognitive} (max {})",
                limits.max_cognitive_complexity
            ),
        );
    }
    check_nesting_params_returns(node, ast_ctx, position, session);
    let max_chain = max_call_chain_depth(body_node, syntax);
    if max_chain > limits.max_chain_depth {
        session.emit(
            position,
            "complexity/max-chain-depth",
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
    position: SourcePos,
    session: &mut LintSession<'_>,
) {
    let syntax = ast_ctx.analyzer.syntax();
    let body_node = fn_node.child_by_field_name("body").unwrap_or(fn_node);
    let limits = &session.config.limits;
    let nesting = max_control_nesting(body_node, syntax, 0);
    if nesting > limits.max_nesting {
        session.emit(
            position,
            "complexity/max-nesting",
            format!(
                "Control flow nesting depth is {nesting} (max {})",
                limits.max_nesting
            ),
        );
    }
    let params = count_params(fn_node, ast_ctx.analyzer, ast_ctx.bytes);
    if params > limits.max_params {
        session.emit(
            position,
            "complexity/max-params",
            format!(
                "Function has {params} parameters (max {})",
                limits.max_params
            ),
        );
    }
    let returns = count_returns(body_node, syntax);
    if returns > limits.max_returns {
        session.emit(
            position,
            "complexity/max-returns",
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
            .find(|child| !crate::parsers::is_comment_kind(child.kind()))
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::LintConfig;
    use crate::parsers::python::PYTHON;
    use crate::parsers::rust::RUST;
    use crate::parsers::{parse_source, Analyzer};

    use super::*;

    fn analyze_first_fn(analyzer: &'static dyn Analyzer, source: &str) -> Vec<String> {
        let tree = parse_source(analyzer, source).unwrap();
        let root = tree.root_node();
        let fn_node = find_first_fn(root, analyzer.syntax()).unwrap();
        let config = LintConfig::default();
        let mut session = LintSession::new(&config, Path::new("demo.rs"));
        let ast_ctx = AstContext {
            analyzer,
            bytes: source.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        let position = SourcePos { line: 1, column: 1 };
        check_function_limits(fn_node, &ast_ctx, position, &mut session);
        session
            .diagnostics
            .into_iter()
            .map(|diagnostic| diagnostic.rule)
            .collect()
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
        assert!(rules.contains(&"complexity/max-params".to_string()));
        assert!(rules.contains(&"complexity/max-nesting".to_string()));

        let with_closure = "fn outer() {\n  let cb = |x: i32| { if x > 0 && x < 9 && x != 3 && x != 4 && x != 5 && x != 6 && x != 7 {} };\n}\n";
        assert!(!analyze_first_fn(&RUST, with_closure)
            .contains(&"complexity/max-cyclomatic".to_string()));

        let py_branches = "def pick(code: int, x: int) -> bool:\n  return (code == 1 or code == 2 or code == 3 or code == 4 or code == 5 or code == 6 or code == 7 or code == 8 or code == 9 or code == 10) and x > 0\n";
        assert!(analyze_first_fn(&PYTHON, py_branches)
            .contains(&"complexity/max-cyclomatic".to_string()));
    }

    #[test]
    fn scores_flat_else_if_and_python_elif_else_without_double_counting() {
        let rs_flat = "fn pick(a: bool, b: bool) { if a {} else /* comment */ if b {} else {} }\n";
        let rs_tree = parse_source(&RUST, rs_flat).unwrap();
        let rs_body = find_first_fn(rs_tree.root_node(), RUST.syntax())
            .unwrap()
            .child_by_field_name("body")
            .unwrap();
        assert_eq!(
            compute_cognitive_complexity(rs_body, RUST.syntax(), rs_flat.as_bytes()),
            3
        );

        let rs_else_nested =
            "fn f(a: bool, b: bool, c: bool) { if a { if b {} } else { if c {} } }\n";
        let nested_tree = parse_source(&RUST, rs_else_nested).unwrap();
        let nested_body = find_first_fn(nested_tree.root_node(), RUST.syntax())
            .unwrap()
            .child_by_field_name("body")
            .unwrap();
        assert_eq!(
            compute_cognitive_complexity(nested_body, RUST.syntax(), rs_else_nested.as_bytes()),
            6
        );

        let py_src = "def f(a, b, x, y):\n  if a:\n    pass\n  elif b:\n    if x:\n      pass\n  else:\n    if y:\n      pass\n";
        let py_tree = parse_source(&PYTHON, py_src).unwrap();
        let py_body = find_first_fn(py_tree.root_node(), PYTHON.syntax())
            .unwrap()
            .child_by_field_name("body")
            .unwrap();
        assert_eq!(
            compute_cognitive_complexity(py_body, PYTHON.syntax(), py_src.as_bytes()),
            7
        );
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
        assert!(analyze_first_fn(&RUST, tangled).contains(&"complexity/max-cognitive".to_string()));

        let chained = "fn pipe(xs: Vec<i32>) { xs.iter().copied().filter(|x| *x > 0).map(|x| x + 1).rev().collect::<Vec<_>>(); }\n";
        assert!(
            analyze_first_fn(&RUST, chained).contains(&"complexity/max-chain-depth".to_string())
        );

        let chain_prop = "function f(xs) { return xs.a().b().c().d().e().f().length; }\n";
        let js_tree = parse_source(&crate::parsers::ecmascript::JAVASCRIPT, chain_prop).unwrap();
        let js_body = find_first_fn(
            js_tree.root_node(),
            crate::parsers::ecmascript::JAVASCRIPT.syntax(),
        )
        .unwrap()
        .child_by_field_name("body")
        .unwrap();
        assert_eq!(
            max_call_chain_depth(js_body, crate::parsers::ecmascript::JAVASCRIPT.syntax()),
            6
        );
    }
}
