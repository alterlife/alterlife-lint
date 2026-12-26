use tree_sitter::Node;

use super::naming_terms::{
    ABBREVIATED_IDENTIFIERS, ALLOWED_SINGLE_LETTER_IDS, BOOL_PREDICATE_PREFIXES,
    LOOP_REVIEW_SINGLE_LETTER_IDS, TICKET_TEST_MARKERS, TRANSITION_PREFIXES, VAGUE_CAMEL_PREFIXES,
    VAGUE_FUNCTION_EXACT, VAGUE_FUNCTION_PREFIXES, VAGUE_IDENTIFIERS,
};
use crate::lint::bool_return::has_inferred_boolean_return;
use crate::lint::{AstContext, LintSession, SourcePos};
use crate::parsers::Analyzer;

pub fn check_function_name(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    let Some(name_node) = ast_ctx.analyzer.resolve_function_name(node) else {
        return;
    };
    let Ok(name) = name_node.utf8_text(ast_ctx.bytes) else {
        return;
    };
    if is_function_allowlisted(name, session) {
        return;
    }
    if ast_ctx.in_tests {
        check_test_function_name(name_node, name, ast_ctx, session);
        return;
    }
    emit_function_name_warnings(node, name_node, ast_ctx, session);
}

fn check_test_function_name(
    name_node: Node<'_>,
    name: &str,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    if !is_ticket_test_name(name) {
        return;
    }
    let position = SourcePos {
        line: name_node.start_position().row + 1 + ast_ctx.line_offset,
        column: name_node.start_position().column + 1,
    };
    session.emit(
        position,
        "naming/ticket-test",
        format!("Test function '{name}' references a ticket/issue instead of behavior"),
    );
}

fn is_function_allowlisted(name: &str, session: &LintSession<'_>) -> bool {
    session
        .config
        .naming
        .allow_functions
        .iter()
        .any(|allowed| allowed == name)
}

fn emit_function_name_warnings(
    node: Node<'_>,
    name_node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    let Ok(name) = name_node.utf8_text(ast_ctx.bytes) else {
        return;
    };
    let position = SourcePos {
        line: name_node.start_position().row + 1 + ast_ctx.line_offset,
        column: name_node.start_position().column + 1,
    };
    if is_vague_function_name(name) {
        session.emit(
            position,
            "naming/vague-function",
            format!("Function name '{name}' uses generic filler instead of domain action"),
        );
    }
    let is_bool = ast_ctx.analyzer.has_boolean_return(node, ast_ctx.bytes)
        || has_inferred_boolean_return(node, ast_ctx);
    if is_bool && !is_predicate_name(name) {
        session.emit(
            position,
            "naming/boolean-predicate",
            format!("Boolean function '{name}' must read as a predicate (is/has/can/should/...)"),
        );
    }
}

fn is_vague_function_name(name: &str) -> bool {
    let clean = name.trim_start_matches('_');
    if VAGUE_FUNCTION_EXACT.contains(&clean) {
        return true;
    }
    if VAGUE_FUNCTION_PREFIXES
        .iter()
        .any(|prefix| clean.starts_with(prefix))
    {
        return true;
    }
    VAGUE_CAMEL_PREFIXES.iter().any(|prefix| {
        clean
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with(|character: char| character.is_ascii_uppercase()))
    })
}

fn is_predicate_name(name: &str) -> bool {
    let clean = name.trim_start_matches('_');
    BOOL_PREDICATE_PREFIXES.iter().any(|prefix| {
        clean.strip_prefix(prefix).is_some_and(|rest| {
            rest.is_empty()
                || rest.starts_with('_')
                || rest.starts_with(|character: char| character.is_ascii_uppercase())
        })
    })
}

pub fn check_binding_identifier(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    position: SourcePos,
    session: &mut LintSession<'_>,
) {
    let Ok(name) = node.utf8_text(ast_ctx.bytes) else {
        return;
    };
    if session
        .config
        .naming
        .allow_identifiers
        .iter()
        .any(|allowed| allowed == name)
    {
        return;
    }

    if ast_ctx.in_tests && ast_ctx.analyzer.allowed_test_identifiers().contains(&name) {
        return;
    }
    if is_transition_name(name) {
        session.emit(
            position,
            "naming/transition-id",
            format!("Identifier '{name}' contains a transition/patch marker"),
        );
    }
    if is_banned_gof_suffix(name) {
        session.emit(
            position,
            "naming/gof-pattern",
            format!("Identifier '{name}' uses banned GoF pattern suffix"),
        );
    }
    check_identifier_hygiene(node, name, ast_ctx, session);
}

fn check_identifier_hygiene(
    node: Node<'_>,
    name: &str,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    let position = SourcePos {
        line: node.start_position().row + 1 + ast_ctx.line_offset,
        column: node.start_position().column + 1,
    };
    if VAGUE_IDENTIFIERS.contains(&name) {
        session.emit(
            position,
            "naming/vague-id",
            format!("Vague identifier name '{name}'"),
        );
    }
    if ABBREVIATED_IDENTIFIERS.contains(&name) {
        session.emit(
            position,
            "naming/abbreviated-id",
            format!("Abbreviated identifier '{name}' is unclear out of context; spell out the full word or allowlist a repo convention"),
        );
    }
    if name.len() != 1 || ALLOWED_SINGLE_LETTER_IDS.contains(&name) {
        return;
    }
    if LOOP_REVIEW_SINGLE_LETTER_IDS.contains(&name)
        && is_loop_header_variable(node, ast_ctx.analyzer)
    {
        session.emit_review(
            position,
            "naming/single-letter-id",
            format!("Loop variable '{name}' is short; confirm it is clear in context or spell out what it represents"),
        );
        return;
    }
    session.emit(
        position,
        "naming/single-letter-id",
        format!("Single-letter identifier '{name}'"),
    );
}

fn is_transition_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    TRANSITION_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn is_banned_gof_suffix(name: &str) -> bool {
    ["Factory", "Strategy", "Adapter", "Manager", "Helper"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

fn is_loop_header_variable(node: Node<'_>, analyzer: &dyn Analyzer) -> bool {
    let syntax = analyzer.syntax();
    let mut child = node;
    while let Some(parent) = child.parent() {
        if syntax.is_loop(parent.kind()) {
            let in_body = parent
                .child_by_field_name("body")
                .is_some_and(|body| body.id() == child.id());
            let in_alternative = parent
                .child_by_field_name("alternative")
                .is_some_and(|alternative| alternative.id() == child.id());
            return !in_body && !in_alternative;
        }
        if syntax.is_function(parent.kind()) {
            return false;
        }
        child = parent;
    }
    false
}

pub fn is_binding_identifier_node(node: Node<'_>, analyzer: &dyn Analyzer) -> bool {
    if !matches!(
        node.kind(),
        "identifier" | "property_identifier" | "type_identifier"
    ) {
        return false;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    analyzer.is_binding_identifier(node, parent)
}

fn is_ticket_test_name(name: &str) -> bool {
    let raw = name.as_bytes();
    let lower = name.to_ascii_lowercase();
    TICKET_TEST_MARKERS
        .iter()
        .any(|marker| has_marker_with_digits(raw, lower.as_bytes(), marker.as_bytes()))
}

fn has_marker_with_digits(raw: &[u8], lower: &[u8], marker: &[u8]) -> bool {
    let mut offset = 0;
    while let Some(relative_index) = lower[offset..]
        .windows(marker.len())
        .position(|window| window == marker)
    {
        let start = offset + relative_index;
        let boundary = start == 0
            || !raw[start - 1].is_ascii_alphanumeric()
            || raw[start].is_ascii_uppercase();
        if boundary && starts_with_optional_sep_digit(&raw[start + marker.len()..]) {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn starts_with_optional_sep_digit(tail: &[u8]) -> bool {
    match tail.first() {
        Some(byte) if byte.is_ascii_digit() => true,
        Some(b'_' | b'-') => tail.get(1).is_some_and(u8::is_ascii_digit),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{LintConfig, Severity};
    use crate::parsers::ecmascript::TYPESCRIPT;
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;
    use crate::parsers::rust::RUST;

    #[test]
    fn checks_predicate_word_boundaries_vague_verbs_and_banned_names() {
        assert!(is_predicate_name("isActive"));
        assert!(is_predicate_name("has_access"));
        assert!(is_predicate_name("validate"));
        assert!(!is_predicate_name("issue"));
        assert!(!is_predicate_name("fetchStatus"));

        assert!(is_vague_function_name("handleRequest"));
        assert!(is_vague_function_name("process_items"));
        assert!(!is_vague_function_name("parseHeader"));

        assert!(is_transition_name("legacy_token"));
        assert!(!is_transition_name("current_token"));

        assert!(is_banned_gof_suffix("AuthFactory"));
        assert!(!is_banned_gof_suffix("Analyzer"));

        assert!(is_ticket_test_name("test_issue_123"));
        assert!(is_ticket_test_name("testIssue42"));
        assert!(is_ticket_test_name("regression_pr_7"));
        assert!(!is_ticket_test_name("debug_42"));
        assert!(!is_ticket_test_name("issue_token"));
    }

    #[test]
    fn flags_abbreviations_single_letters_and_rust_closures() {
        let config = LintConfig::default();
        let rs_source = "fn run(items: &[i32]) { let _ = items.iter().map(|diag| diag); let _ = items.iter().map(|a| a); let _ = items.iter().map(|mut c| c); let _ = items.iter().map(|&z| z); let _ = items.iter().map(|ref k| k); let _ = items.iter().map(|typed: A| typed); let _ = [(1, 2)].iter().map(|(x, _)| x); }\n";
        let rs_tree = parse_source(&RUST, rs_source).unwrap();
        let rs_resolved = config.resolve_for_path(std::path::Path::new("tests/sample.rs"), "rs");
        let mut rs_session = LintSession::with_resolved(
            &config,
            std::path::Path::new("tests/sample.rs"),
            &rs_resolved,
        );
        let rs_context = AstContext {
            analyzer: &RUST,
            bytes: rs_source.as_bytes(),
            line_offset: 0,
            in_tests: true,
        };
        let mut stack = vec![rs_tree.root_node()];
        while let Some(node) = stack.pop() {
            if is_binding_identifier_node(node, &RUST) {
                let position = SourcePos {
                    line: node.start_position().row + 1,
                    column: node.start_position().column + 1,
                };
                check_binding_identifier(node, &rs_context, position, &mut rs_session);
            }
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        let rs_rules: Vec<(&str, String)> = rs_session
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.rule.as_str(), diagnostic.message.clone()))
            .collect();
        assert!(
            rs_rules
                .iter()
                .any(|(rule, message)| *rule == "naming/abbreviated-id"
                    && message.contains("'diag'")),
            "{rs_rules:?}"
        );
        for single in ["'a'", "'c'", "'x'", "'z'", "'k'"] {
            assert!(
                rs_rules
                    .iter()
                    .any(|(rule, message)| *rule == "naming/single-letter-id"
                        && message.contains(single)),
                "missing {single}: {rs_rules:?}"
            );
        }
        assert!(!rs_rules.iter().any(|(_, message)| message.contains("'A'")));
    }

    #[test]
    fn exempts_tmp_path_only_in_tests_and_flags_abbreviations_in_tests() {
        let config = LintConfig::default();
        let py_source = "def test_case(tmp_path):\n    cfg = tmp_path\n    return cfg\n";
        let py_tree = parse_source(&PYTHON, py_source).unwrap();
        let py_test_resolved =
            config.resolve_for_path(std::path::Path::new("tests/test_case.py"), "py");
        let py_prod_resolved = config.resolve_for_path(std::path::Path::new("app.py"), "py");
        let mut py_test_session = LintSession::with_resolved(
            &config,
            std::path::Path::new("tests/test_case.py"),
            &py_test_resolved,
        );
        let mut py_prod_session =
            LintSession::with_resolved(&config, std::path::Path::new("app.py"), &py_prod_resolved);
        let py_test_context = AstContext {
            analyzer: &PYTHON,
            bytes: py_source.as_bytes(),
            line_offset: 0,
            in_tests: true,
        };
        let py_prod_context = AstContext {
            in_tests: false,
            ..py_test_context
        };
        let mut py_stack = vec![py_tree.root_node()];
        while let Some(node) = py_stack.pop() {
            if is_binding_identifier_node(node, &PYTHON) {
                let position = SourcePos {
                    line: node.start_position().row + 1,
                    column: node.start_position().column + 1,
                };
                check_binding_identifier(node, &py_test_context, position, &mut py_test_session);
                check_binding_identifier(node, &py_prod_context, position, &mut py_prod_session);
            }
            let mut cursor = node.walk();
            py_stack.extend(node.children(&mut cursor));
        }
        assert!(!py_test_session
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("tmp_path")));
        assert!(py_test_session
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.rule == "naming/abbreviated-id"));
        assert!(py_prod_session
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.rule == "naming/transition-id"
                && diagnostic.message.contains("tmp_path")));
    }

    fn collect_binding_diagnostics(
        analyzer: &'static dyn Analyzer,
        path: &str,
        source: &str,
        config: &crate::config::LintConfig,
    ) -> Vec<(crate::config::Severity, String)> {
        let tree = crate::parsers::parse_source(analyzer, source).unwrap();
        let resolved = config.resolve_for_path(std::path::Path::new(path), "");
        let mut session = LintSession::with_resolved(config, std::path::Path::new(path), &resolved);
        let context = AstContext {
            analyzer,
            bytes: source.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            if is_binding_identifier_node(node, analyzer) {
                let position = SourcePos {
                    line: node.start_position().row + 1,
                    column: node.start_position().column + 1,
                };
                check_binding_identifier(node, &context, position, &mut session);
            }
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        session
            .diagnostics
            .into_iter()
            .map(|diagnostic| (diagnostic.severity, diagnostic.message))
            .collect()
    }

    #[test]
    fn emits_review_for_ijk_in_for_headers_only_and_respects_off() {
        let config = LintConfig::default();
        let rs_hits = collect_binding_diagnostics(
            &RUST,
            "loop.rs",
            "fn demo(rows: &[Vec<u8>]) { for i in 0..rows.len() { let a = i; let _ = a; for j in 0..rows[i].len() { let i = j; let _ = i; } } for x in rows { let _ = x; } }\n",
            &config,
        );
        assert!(rs_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Review && message.contains("'i'")));
        assert!(rs_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Review && message.contains("'j'")));
        assert!(rs_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Error && message.contains("'a'")));
        assert!(rs_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Error && message.contains("'i'")));
        assert!(rs_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Error && message.contains("'x'")));

        let py_hits = collect_binding_diagnostics(
            &PYTHON,
            "loop.py",
            "def demo(rows):\n    for k in range(len(rows)):\n        z = k\n    else:\n        i = 0\n",
            &config,
        );
        assert!(py_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Review && message.contains("'k'")));
        assert!(py_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Error && message.contains("'z'")));
        assert!(py_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Error && message.contains("'i'")));

        let ts_hits = collect_binding_diagnostics(
            &TYPESCRIPT,
            "loop.ts",
            "function demo(limit: number): void { for (let i = 0; i < limit; i++) { const q = i; void q; } }\n",
            &config,
        );
        assert!(ts_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Review && message.contains("'i'")));
        assert!(ts_hits
            .iter()
            .any(|(severity, message)| *severity == Severity::Error && message.contains("'q'")));

        let mut off_config = LintConfig::default();
        off_config
            .rules
            .insert("naming/single-letter-id".to_string(), Severity::Off);
        assert!(collect_binding_diagnostics(
            &RUST,
            "loop.rs",
            "fn demo() { for i in 0..2 { let _ = i; } }\n",
            &off_config,
        )
        .is_empty());
    }
}
