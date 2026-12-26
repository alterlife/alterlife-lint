use tree_sitter::Node;

use crate::lint::{AstContext, LintSession, SourcePos};

/// Checks comment task markers, commented code, suppressions, and narration.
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
    if looks_like_commented_code(text) {
        session.emit(
            position,
            "hygiene/no-commented-code",
            "Commented-out code should be deleted",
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::LintConfig;
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;

    use super::*;

    #[test]
    fn flags_commented_code_and_skips_urls() {
        assert!(looks_like_commented_code("// fn dead_code() {}"));
        assert!(looks_like_commented_code("# def dead():"));
        assert!(!looks_like_commented_code("// https://example.com/a(b);"));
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
        let prod_resolved = config.resolve_for_path(Path::new("app.py"), "py");
        let test_resolved = config.resolve_for_path(Path::new("tests/test_app.py"), "py");
        let mut prod = LintSession::with_resolved(&config, Path::new("app.py"), &prod_resolved);
        let mut test_session =
            LintSession::with_resolved(&config, Path::new("tests/test_app.py"), &test_resolved);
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
    fn respects_narration_word_boundaries() {
        assert!(!is_narration_comment("// prefix for relative paths"));
        assert!(!is_narration_comment("// unchanged to avoid churn"));
        assert!(!is_narration_comment("// proper review required"));
    }
}
