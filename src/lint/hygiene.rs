use tree_sitter::Node;

use crate::languages::Analyzer;
use crate::lint::{AstContext, LintSession, SourcePos};

/// Checks comment task markers, banner dividers, commented code, and density ratio.
pub fn check_comment(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    pos: SourcePos,
    session: &mut LintSession<'_>,
) {
    let Ok(text) = node.utf8_text(ast_ctx.bytes) else {
        return;
    };
    let upper = text.to_ascii_uppercase();
    if contains_marker_word(&upper, "TODO") || contains_marker_word(&upper, "FIXME") {
        session.emit(pos, "no-todo", "TODO/FIXME comment left in source");
    }
    let trimmed = text.trim_start_matches(['/', '#', '*', ' ']).trim();
    if (trimmed.starts_with("---") || trimmed.starts_with("===")) && trimmed.len() >= 6 {
        session.emit(
            pos,
            "section-divider-comment",
            "Section divider comment should be removed",
        );
    }
    if looks_like_commented_code(text) {
        session.emit(
            pos,
            "no-commented-code",
            "Commented-out code should be deleted",
        );
    }
}

pub fn check_comment_ratio(
    source: &str,
    comment_lines: usize,
    line_offset: usize,
    session: &mut LintSession<'_>,
) {
    let active = source
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    if active < 20 {
        return;
    }
    let pct = (comment_lines * 100) / active;
    let max_pct = session.config.limits.max_comment_pct;
    if pct > max_pct {
        session.emit(
            SourcePos {
                line: 1 + line_offset,
                column: 1,
            },
            "max-comment-ratio",
            format!("Comment density is {pct}% ({comment_lines}/{active} lines, max {max_pct}%)"),
        );
    }
}

/// Checks debug print invocations, redundant `else` after exit, and redundant boolean comparisons.
pub fn check_terse_patterns(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    pos: SourcePos,
    session: &mut LintSession<'_>,
) {
    if ast_ctx.analyzer.is_debug_print(node, ast_ctx.bytes) {
        session.emit(pos, "no-debug-print", "Debug print found outside tests");
    }
    if is_else_after_return(node, ast_ctx.analyzer) {
        session.emit(
            pos,
            "no-else-after-return",
            "Redundant else branch after early exit",
        );
    }
    if is_redundant_bool_check(node, ast_ctx.bytes) {
        session.emit(
            pos,
            "no-redundant-boolean",
            "Redundant boolean literal or conditional return",
        );
    }
}

fn contains_marker_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(idx, _)| {
        let before_ok = idx == 0 || !text.as_bytes()[idx - 1].is_ascii_alphanumeric();
        let after_idx = idx + word.len();
        let after_ok =
            after_idx >= text.len() || !text.as_bytes()[after_idx].is_ascii_alphanumeric();
        before_ok && after_ok
    })
}

fn looks_like_commented_code(raw: &str) -> bool {
    let inner = raw.trim_start_matches(['/', '#', '*', ' ']).trim();
    if inner.is_empty() {
        return false;
    }
    if inner.starts_with("http://") || inner.starts_with("https://") {
        return false;
    }
    let code_prefixes = [
        "fn ", "pub fn ", "def ", "const ", "let ", "import ", "export ", "return ", "if (",
        "for (",
    ];
    if code_prefixes.iter().any(|kw| inner.starts_with(kw)) {
        return true;
    }
    let has_block_tail = matches!(inner.chars().last(), Some(';') | Some('{'));
    inner == "}" || (has_block_tail && inner.contains('('))
}

fn is_else_after_return(node: Node<'_>, analyzer: &dyn Analyzer) -> bool {
    if !analyzer.is_statement_exit_if(node) {
        return false;
    }
    let Some(consequence) = node.child_by_field_name("consequence") else {
        return false;
    };
    node.child_by_field_name("alternative").is_some()
        && is_block_ending_with_exit(consequence, analyzer)
}

fn is_block_ending_with_exit(consequence: Node<'_>, analyzer: &dyn Analyzer) -> bool {
    let syntax = analyzer.syntax();
    if !syntax.is_block(consequence.kind()) {
        return is_exit_stmt(consequence, analyzer);
    }
    let mut cursor = consequence.walk();
    let Some(last_stmt) = consequence.named_children(&mut cursor).last() else {
        return false;
    };
    is_exit_stmt(last_stmt, analyzer)
}

fn is_exit_stmt(node: Node<'_>, analyzer: &dyn Analyzer) -> bool {
    if analyzer.syntax().is_exit(node.kind()) {
        return true;
    }
    if node.kind() == "expression_statement" {
        return node
            .named_child(0)
            .is_some_and(|child| is_exit_stmt(child, analyzer));
    }
    false
}

fn is_redundant_bool_check(node: Node<'_>, bytes: &[u8]) -> bool {
    if !matches!(node.kind(), "binary_expression" | "comparison_operator") {
        return false;
    }
    let mut cursor = node.walk();
    let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
    let has_eq_op = children.iter().any(|child| {
        matches!(
            child.utf8_text(bytes).unwrap_or(""),
            "==" | "===" | "!=" | "!=="
        )
    });
    let has_bool_literal = children
        .iter()
        .any(|child| matches!(child.kind(), "true" | "false" | "boolean_literal"));
    has_eq_op && has_bool_literal
}
