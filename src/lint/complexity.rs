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
