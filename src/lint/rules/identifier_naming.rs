use tree_sitter::Node;

use crate::lint::bool_return::has_inferred_boolean_return;
use crate::lint::{AstContext, LintSession, SourcePos};
use crate::parsers::Analyzer;

const VAGUE_IDENTIFIERS: &[&str] = &[
    "data", "result", "item", "val", "tmp", "obj", "info", "stuff", "misc", "ret", "res", "arr",
    "str", "num", "cb", "el", "mgr",
];

const ABBREVIATED_IDENTIFIERS: &[&str] = &[
    "diag", "diags", "cfg", "ctx", "msg", "pos", "src", "err", "opt", "alt", "cons", "stmt",
    "stmts", "cond", "blk", "cand", "pat", "kw", "ch", "cp", "rel", "mac", "seg", "sym", "imp",
    "sess", "attr", "comp", "dir", "ext", "cat", "txt", "req", "resp", "env", "cur", "prev",
    "recv", "expr", "decl", "arg", "args", "cnt", "idx", "buf",
];

const ALLOWED_SINGLE_LETTER_IDS: &[&str] = &["_"];

const VAGUE_FUNCTION_EXACT: &[&str] = &[
    "handle",
    "process",
    "manage",
    "helper",
    "helpers",
    "util",
    "utils",
    "misc",
    "do_work",
    "run_helper",
];

const VAGUE_FUNCTION_PREFIXES: &[&str] = &[
    "handle_", "process_", "manage_", "do_", "helper_", "util_", "misc_",
];

const VAGUE_CAMEL_PREFIXES: &[&str] = &["handle", "process", "manage", "do", "helper", "util"];

const BOOL_PREDICATE_PREFIXES: &[&str] = &[
    "is", "has", "can", "should", "needs", "allows", "contains", "matches", "supports", "exists",
    "equals", "starts", "ends", "validate", "check", "verify", "test", "in", "looks",
];

const TRANSITION_PREFIXES: &[&str] = &[
    "old_", "v2_", "temp_", "tmp_", "legacy_", "compat_", "patch_",
];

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
    if name.len() != 1
        || ALLOWED_SINGLE_LETTER_IDS.contains(&name)
        || is_loop_variable(node, ast_ctx.analyzer)
    {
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

fn is_loop_variable(node: Node<'_>, analyzer: &dyn Analyzer) -> bool {
    let syntax = analyzer.syntax();
    let mut current = node.parent();
    while let Some(parent) = current {
        if syntax.is_loop(parent.kind()) {
            return true;
        }
        if syntax.is_function(parent.kind()) {
            break;
        }
        current = parent.parent();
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

const TICKET_TEST_MARKERS: &[&str] = &["issue", "bug", "ticket", "pr", "gh", "jira"];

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
        use crate::config::LintConfig;
        use crate::parsers::parse_source;
        use crate::parsers::rust::RUST;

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
        use crate::config::LintConfig;
        use crate::parsers::parse_source;
        use crate::parsers::python::PYTHON;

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
}
