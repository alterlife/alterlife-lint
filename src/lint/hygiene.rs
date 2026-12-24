use tree_sitter::Node;

use crate::languages::Analyzer;
use crate::lint::{AstContext, LintSession, SourcePos};

/// Checks comment task markers, banner dividers, commented code, suppressions, narration, and density ratio.
pub fn check_comment(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    pos: SourcePos,
    session: &mut LintSession<'_>,
) {
    let Ok(text) = node.utf8_text(ast_ctx.bytes) else {
        return;
    };
    check_comment_markers(text, pos, session);
    if !ast_ctx.in_tests && is_suppression_comment(text) {
        session.emit(
            pos,
            "no-suppression",
            "Lint or type suppression comment is disallowed outside tests",
        );
    }
    if is_narration_comment(text) {
        session.emit(
            pos,
            "no-narration-comment",
            "Comment narrates process steps or diff history",
        );
    }
}

fn check_comment_markers(text: &str, pos: SourcePos, session: &mut LintSession<'_>) {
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
    let allow_cli_stdio = session.path.file_name().and_then(|s| s.to_str()) == Some("main.rs");
    let is_print = ast_ctx.analyzer.is_debug_print(node, ast_ctx.bytes)
        || (!allow_cli_stdio && ast_ctx.analyzer.is_cli_stdio_print(node, ast_ctx.bytes));
    if !ast_ctx.in_tests && is_print {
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

fn is_suppression_comment(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    [
        "@ts-ignore",
        "@ts-expect-error",
        "@ts-nocheck",
        "eslint-disable",
        "noqa",
        "type: ignore",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn is_doc_comment(raw: &str) -> bool {
    raw.starts_with("///")
        || raw.starts_with("//!")
        || raw.starts_with("/**")
        || raw.starts_with("/*!")
}

fn is_narration_comment(raw: &str) -> bool {
    if is_doc_comment(raw) {
        return false;
    }
    let inner = raw.trim_start_matches(['/', '#', '*', ' ']).trim();
    let lower = inner.to_ascii_lowercase();
    let process_prefix = ["first ", "then ", "next ", "now ", "step "]
        .iter()
        .any(|prefix| lower.starts_with(prefix));
    if process_prefix {
        return true;
    }
    [
        "changed to ",
        "changed from ",
        "updated to ",
        "updated from ",
        "moved from ",
        "moved to ",
        "renamed from ",
        "renamed to ",
        "switched to ",
        "switched from ",
        "migrated from ",
        "migrated to ",
        "added for ",
        "removed for ",
        "fix for ",
        "fixes #",
        "previously ",
        "used to ",
        "per review",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::LintConfig;
    use crate::languages::parse_source;
    use crate::languages::python::PYTHON;

    use super::*;

    #[test]
    fn flags_commented_code_and_urls_and_enforces_ratio() {
        assert!(looks_like_commented_code("// fn dead_code() {}"));
        assert!(looks_like_commented_code("# def dead():"));
        assert!(!looks_like_commented_code("// https://example.com/a(b);"));

        let cfg = LintConfig::default();
        let mut session = LintSession::new(&cfg, Path::new("ratio.py"));
        let source = "x = 1\n".repeat(20);
        check_comment_ratio(&source, 4, 0, &mut session);
        assert_eq!(session.diagnostics.len(), 1);
        assert_eq!(session.diagnostics[0].rule, "max-comment-ratio");

        assert!(is_suppression_comment("// @ts-ignore"));
        assert!(is_suppression_comment("# noqa: F401"));
        assert!(is_narration_comment("// First fetch user"));
        assert!(is_narration_comment("// changed to batch API"));
        assert!(!is_narration_comment("/// First line of doc"));
    }

    #[test]
    fn flags_redundant_boolean_and_else_after_return_even_in_tests() {
        let source = "def test_flow(flag):\n  if flag == True:\n    return 1\n  else:\n    print(flag)\n    return 2\n";
        let tree = parse_source(&PYTHON, source).unwrap();
        let cfg = LintConfig::default();
        let mut session = LintSession::new(&cfg, Path::new("tests/flow.py"));
        let ast_ctx = AstContext {
            analyzer: &PYTHON,
            bytes: source.as_bytes(),
            line_offset: 0,
            in_tests: true,
        };
        walk_check(tree.root_node(), &ast_ctx, &mut session);

        let rules: Vec<&str> = session
            .diagnostics
            .iter()
            .map(|d| d.rule.as_str())
            .collect();
        assert!(rules.contains(&"no-redundant-boolean"));
        assert!(rules.contains(&"no-else-after-return"));
        assert!(!rules.contains(&"no-debug-print"));
    }

    fn walk_check(node: Node<'_>, ast_ctx: &AstContext<'_>, session: &mut LintSession<'_>) {
        let pos = SourcePos { line: 1, column: 1 };
        check_terse_patterns(node, ast_ctx, pos, session);
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            walk_check(child, ast_ctx, session);
        }
    }
}
