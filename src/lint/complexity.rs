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
    check_nesting_params_returns(node, ast_ctx, pos, session);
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
        let deep = "fn f(a: i32, b: i32, c: i32, d: i32, e: i32) {\n  if a > 0 { if b > 0 { if c > 0 { if d > 0 {} } } }\n}\n";
        let rules = analyze_first_fn(&RUST, deep);
        assert!(rules.contains(&"max-params".to_string()));
        assert!(rules.contains(&"max-nesting".to_string()));

        let with_closure = "fn outer() {\n  let cb = |x: i32| { if x > 0 && x < 9 && x != 3 && x != 4 && x != 5 && x != 6 && x != 7 {} };\n}\n";
        assert!(!analyze_first_fn(&RUST, with_closure).contains(&"max-complexity".to_string()));

        let py_branches = "def pick(code: int, x: int) -> bool:\n  return (code == 1 or code == 2 or code == 3 or code == 4 or code == 5 or code == 6 or code == 7) and x > 0\n";
        assert!(analyze_first_fn(&PYTHON, py_branches).contains(&"max-complexity".to_string()));
    }
}
