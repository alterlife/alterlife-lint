use tree_sitter::Node;

use crate::lint::{AstContext, LintSession, SourcePos};
use crate::parsers::Analyzer;

/// Checks comment task markers, banner dividers, commented code, suppressions, narration, and density ratio.
pub fn check_comment(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    position: SourcePos,
    session: &mut LintSession<'_>,
) {
    let Ok(text) = node.utf8_text(ast_ctx.bytes) else {
        return;
    };
    check_comment_markers(text, position, session);
    if !ast_ctx.in_tests && is_suppression_comment(text) {
        session.emit(
            position,
            "hygiene/no-suppression",
            "Lint or type suppression comment is disallowed outside tests",
        );
    }
    if is_narration_comment(text) {
        session.emit(
            position,
            "hygiene/no-narration-comment",
            "Comment narrates process steps or diff history",
        );
    }
}

fn check_comment_markers(text: &str, position: SourcePos, session: &mut LintSession<'_>) {
    let upper = text.to_ascii_uppercase();
    if contains_marker_word(&upper, "TODO") || contains_marker_word(&upper, "FIXME") {
        session.emit(
            position,
            "hygiene/no-todo",
            "TODO/FIXME comment left in source",
        );
    }
    let trimmed = text.trim_start_matches(['/', '#', '*', ' ']).trim();
    if (trimmed.starts_with("---") || trimmed.starts_with("===")) && trimmed.len() >= 6 {
        session.emit(
            position,
            "hygiene/section-divider",
            "Section divider comment should be removed",
        );
    }
    if looks_like_commented_code(text) {
        session.emit(
            position,
            "hygiene/no-commented-code",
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
            "hygiene/max-comment-ratio",
            format!("Comment density is {pct}% ({comment_lines}/{active} lines, max {max_pct}%)"),
        );
    }
}

/// Checks debug print invocations, redundant `else` after exit, and redundant boolean comparisons.
pub fn check_terse_patterns(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    position: SourcePos,
    session: &mut LintSession<'_>,
) {
    if !ast_ctx.in_tests {
        if ast_ctx.analyzer.is_debug_print(node, ast_ctx.bytes) {
            session.emit(
                position,
                "hygiene/no-debug-print",
                "Debug print found outside tests",
            );
        } else if ast_ctx.analyzer.is_cli_stdio_print(node, ast_ctx.bytes)
            && !is_allowed_cli_stdio(session.path, node, ast_ctx.bytes)
        {
            session.emit(
                position,
                "hygiene/no-debug-print",
                "Stdout/stderr print found outside CLI entrypoint",
            );
        }
    }
    if is_else_after_return(node, ast_ctx.analyzer) {
        session.emit(
            position,
            "hygiene/no-else-after-return",
            "Redundant else branch after early exit",
        );
    }
    if is_redundant_bool_check(node, ast_ctx.bytes) {
        session.emit(
            position,
            "hygiene/no-redundant-boolean",
            "Redundant boolean literal or conditional return",
        );
    }
}

fn contains_marker_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(offset, _)| {
        let before_ok = offset == 0 || !text.as_bytes()[offset - 1].is_ascii_alphanumeric();
        let after_offset = offset + word.len();
        let after_ok =
            after_offset >= text.len() || !text.as_bytes()[after_offset].is_ascii_alphanumeric();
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
    if code_prefixes
        .iter()
        .any(|keyword| inner.starts_with(keyword))
    {
        return true;
    }
    let has_block_tail = matches!(inner.chars().last(), Some(';') | Some('{'));
    inner == "}" || (has_block_tail && inner.contains('('))
}

fn is_allowed_cli_stdio(path: &std::path::Path, node: Node<'_>, bytes: &[u8]) -> bool {
    let extension = path.extension().and_then(|file_ext| file_ext.to_str());
    match extension {
        Some("rs") => is_rust_cli_entrypoint(path),
        Some("py") => is_inside_python_main(node, bytes),
        _ => false,
    }
}

fn is_rust_cli_entrypoint(path: &std::path::Path) -> bool {
    let parts: Vec<&str> = path
        .components()
        .filter(|component| !matches!(component, std::path::Component::CurDir))
        .filter_map(|component| component.as_os_str().to_str())
        .collect();
    let is_build_script = parts.last() == Some(&"build.rs") && !parts.contains(&"src");
    parts == ["main.rs"]
        || is_build_script
        || parts.ends_with(&["src", "main.rs"])
        || is_cargo_bin_entry(&parts)
        || is_cargo_example_entry(&parts)
}

fn is_cargo_bin_entry(parts: &[&str]) -> bool {
    let direct_bin = parts.len() >= 3 && parts[parts.len() - 3..parts.len() - 1] == ["src", "bin"];
    let nested_bin = parts.len() >= 4
        && parts[parts.len() - 4..parts.len() - 2] == ["src", "bin"]
        && parts.last() == Some(&"main.rs");
    direct_bin || nested_bin
}

fn is_cargo_example_entry(parts: &[&str]) -> bool {
    let direct_example = parts.len() >= 2
        && parts[parts.len() - 2] == "examples"
        && parts.get(parts.len().wrapping_sub(3)) != Some(&"src");
    let nested_example = parts.len() >= 3
        && parts[parts.len() - 3] == "examples"
        && parts.last() == Some(&"main.rs")
        && parts.get(parts.len().wrapping_sub(4)) != Some(&"src");
    direct_example || nested_example
}

fn is_inside_python_main(node: Node<'_>, bytes: &[u8]) -> bool {
    let mut current = node.parent();
    while let Some(parent) = current {
        if parent.kind() == "function_definition" {
            return parent
                .child_by_field_name("name")
                .and_then(|name| name.utf8_text(bytes).ok())
                == Some("main");
        }
        current = parent.parent();
    }
    false
}

fn is_suppression_comment(raw: &str) -> bool {
    if is_doc_comment(raw) {
        return false;
    }
    let body = raw.trim_start_matches(['/', '#', '*', ' ']).trim();
    let lower = body.to_ascii_lowercase();
    let ts_or_eslint = [
        "@ts-ignore",
        "@ts-expect-error",
        "@ts-nocheck",
        "eslint-disable",
    ]
    .iter()
    .any(|marker| lower.starts_with(marker));
    if ts_or_eslint {
        return true;
    }
    has_directive_prefix(&lower, "noqa") || has_directive_prefix(&lower, "type: ignore")
}

fn has_directive_prefix(lower: &str, directive: &str) -> bool {
    lower
        .strip_prefix(directive)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '[', ' ', '\t']))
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
    if is_numbered_step_prefix(&lower) {
        return true;
    }
    [
        "changed to ",
        "changed from ",
        "renamed from ",
        "renamed to ",
        "switched from ",
        "switched to ",
        "migrated from ",
        "migrated to ",
        "fix for ",
        "fixes #",
        "per review",
    ]
    .iter()
    .any(|phrase| contains_phrase_with_boundary(&lower, phrase))
}

fn contains_phrase_with_boundary(text: &str, phrase: &str) -> bool {
    let mut search_from = 0;
    while let Some(relative_index) = text[search_from..].find(phrase) {
        let start = search_from + relative_index;
        let has_boundary = start == 0 || !text.as_bytes()[start - 1].is_ascii_alphanumeric();
        if has_boundary {
            return true;
        }
        search_from = start + 1;
    }
    false
}

fn is_numbered_step_prefix(lower: &str) -> bool {
    lower.strip_prefix("step ").is_some_and(|rest| {
        rest.chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
    })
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
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;

    use super::*;

    #[test]
    fn flags_commented_code_and_urls_and_enforces_ratio() {
        assert!(looks_like_commented_code("// fn dead_code() {}"));
        assert!(looks_like_commented_code("# def dead():"));
        assert!(!looks_like_commented_code("// https://example.com/a(b);"));

        let config = LintConfig::default();
        let mut session = LintSession::new(&config, Path::new("ratio.py"));
        let source = "x = 1\n".repeat(20);
        check_comment_ratio(&source, 4, 0, &mut session);
        assert_eq!(session.diagnostics.len(), 1);
        assert_eq!(session.diagnostics[0].rule, "hygiene/max-comment-ratio");
    }

    #[test]
    fn checks_comment_suppressions_narration_and_test_exemptions() {
        let source = "\
# noqa: F401
# type: ignore[misc]
# Step 1: fetch batch
# changed to batch API
# First byte is a version tag
# Key used to sign webhook payloads
# explains why eslint-disable is banned
";
        let tree = parse_source(&PYTHON, source).unwrap();
        let config = LintConfig::default();
        let mut prod = LintSession::new(&config, Path::new("app.py"));
        let mut test_session = LintSession::new(&config, Path::new("tests/test_app.py"));
        let prod_ctx = AstContext {
            analyzer: &PYTHON,
            bytes: source.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        let test_ctx = AstContext {
            in_tests: true,
            ..prod_ctx
        };
        let mut cursor = tree.root_node().walk();
        for child in tree.root_node().children(&mut cursor) {
            if child.kind() == "comment" {
                let position = SourcePos {
                    line: child.start_position().row + 1,
                    column: 1,
                };
                check_comment(child, &prod_ctx, position, &mut prod);
                check_comment(child, &test_ctx, position, &mut test_session);
            }
        }
        let prod_rules: Vec<(&str, usize)> = prod
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.rule.as_str(), diagnostic.line))
            .collect();
        assert_eq!(
            prod_rules,
            vec![
                ("hygiene/no-suppression", 1),
                ("hygiene/no-suppression", 2),
                ("hygiene/no-narration-comment", 3),
                ("hygiene/no-narration-comment", 4),
            ]
        );
        assert!(!test_session
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.rule == "hygiene/no-suppression"));
    }

    #[test]
    fn recognizes_cli_entrypoints_and_narration_word_boundaries() {
        assert!(!is_narration_comment("// prefix for relative paths"));
        assert!(!is_narration_comment("// unchanged to avoid churn"));
        assert!(!is_narration_comment("// proper review required"));
        assert!(is_rust_cli_entrypoint(Path::new("./main.rs")));
        assert!(is_rust_cli_entrypoint(Path::new("src/main.rs")));
        assert!(is_rust_cli_entrypoint(Path::new("src/bin/tool.rs")));
        assert!(is_rust_cli_entrypoint(Path::new("src/bin/tool/main.rs")));
        assert!(is_rust_cli_entrypoint(Path::new("build.rs")));
        assert!(is_rust_cli_entrypoint(Path::new("examples/demo.rs")));
        assert!(is_rust_cli_entrypoint(Path::new("examples/demo/main.rs")));
        assert!(is_rust_cli_entrypoint(Path::new("/repo/examples/demo.rs")));
        assert!(is_rust_cli_entrypoint(Path::new(
            "crates/foo/examples/demo.rs"
        )));
        assert!(!is_rust_cli_entrypoint(Path::new("src/build.rs")));
        assert!(!is_rust_cli_entrypoint(Path::new("src/sub/main.rs")));
        assert!(!is_rust_cli_entrypoint(Path::new("src/examples/lib.rs")));
    }

    #[test]
    fn allows_python_print_in_main_and_flags_helpers() {
        let config = LintConfig::default();
        let py_main = "def main():\n  print('ok')\ndef helper():\n  print('bad')\n";
        let main_tree = parse_source(&PYTHON, py_main).unwrap();
        let mut main_session = LintSession::new(&config, Path::new("cli.py"));
        let main_ctx = AstContext {
            analyzer: &PYTHON,
            bytes: py_main.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        walk_check(main_tree.root_node(), &main_ctx, &mut main_session);
        assert_eq!(main_session.diagnostics.len(), 1);
        assert_eq!(main_session.diagnostics[0].rule, "hygiene/no-debug-print");
    }

    #[test]
    fn flags_redundant_boolean_and_else_after_return_even_in_tests() {
        let source = "def test_flow(flag):\n  if flag == True:\n    return 1\n  else:\n    print(flag)\n    return 2\n";
        let tree = parse_source(&PYTHON, source).unwrap();
        let config = LintConfig::default();
        let mut session = LintSession::new(&config, Path::new("tests/flow.py"));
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
            .map(|diagnostic| diagnostic.rule.as_str())
            .collect();
        assert!(rules.contains(&"hygiene/no-redundant-boolean"));
        assert!(rules.contains(&"hygiene/no-else-after-return"));
        assert!(!rules.contains(&"hygiene/no-debug-print"));
    }

    fn walk_check(node: Node<'_>, ast_ctx: &AstContext<'_>, session: &mut LintSession<'_>) {
        let position = SourcePos { line: 1, column: 1 };
        check_terse_patterns(node, ast_ctx, position, session);
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            walk_check(child, ast_ctx, session);
        }
    }
}
