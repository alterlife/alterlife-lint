use tree_sitter::Node;

use crate::languages::Analyzer;
use crate::lint::{AstContext, LintSession, SourcePos};

const VAGUE_IDENTIFIERS: &[&str] = &[
    "data", "result", "item", "val", "tmp", "obj", "info", "stuff", "misc", "ret", "res", "arr",
    "str", "num", "cb", "el", "mgr",
];

const ALLOWED_SINGLE_LETTER_IDS: &[&str] = &["a", "b", "x", "y", "z", "m", "p", "u", "_"];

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
    let pos = SourcePos {
        line: name_node.start_position().row + 1 + ast_ctx.line_offset,
        column: name_node.start_position().column + 1,
    };
    session.emit(
        pos,
        "ticket-test-name",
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
    let pos = SourcePos {
        line: name_node.start_position().row + 1 + ast_ctx.line_offset,
        column: name_node.start_position().column + 1,
    };
    if is_vague_function_name(name) {
        session.emit(
            pos,
            "vague-function-name",
            format!("Function name '{name}' uses generic filler instead of domain action"),
        );
    }
    let is_bool = ast_ctx.analyzer.has_boolean_return(node, ast_ctx.bytes)
        || has_inferred_boolean_return(node, ast_ctx);
    if is_bool && !is_predicate_name(name) {
        session.emit(
            pos,
            "boolean-predicate-name",
            format!("Boolean function '{name}' must read as a predicate (is/has/can/should/...)"),
        );
    }
}

fn has_inferred_boolean_return(fn_node: Node<'_>, ast_ctx: &AstContext<'_>) -> bool {
    if matches!(
        fn_node.kind(),
        "function_item" | "generator_function_declaration"
    ) || fn_node.child_by_field_name("return_type").is_some()
    {
        return false;
    }
    let Some(body) = fn_node.child_by_field_name("body") else {
        return false;
    };
    let syntax = ast_ctx.analyzer.syntax();
    if fn_node.kind() == "arrow_function" && !syntax.is_block(body.kind()) {
        return is_boolean_expr(body, ast_ctx.bytes);
    }
    let mut exprs = Vec::new();
    let mut saw_bare_return = false;
    collect_return_exprs(body, syntax, &mut exprs, &mut saw_bare_return);
    if saw_bare_return || exprs.is_empty() || !has_guaranteed_return_in_body(body, syntax) {
        return false;
    }
    exprs
        .iter()
        .all(|expr| is_boolean_expr(*expr, ast_ctx.bytes))
}

fn collect_return_exprs<'a>(
    node: Node<'a>,
    syntax: &crate::languages::SyntaxKinds,
    out: &mut Vec<Node<'a>>,
    saw_bare_return: &mut bool,
) {
    if syntax.is_function(node.kind()) {
        return;
    }
    if node.kind().starts_with("return_") {
        match node.named_child(0) {
            Some(expr) => out.push(expr),
            None => *saw_bare_return = true,
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_return_exprs(child, syntax, out, saw_bare_return);
    }
}

fn has_guaranteed_return_in_body(body: Node<'_>, syntax: &crate::languages::SyntaxKinds) -> bool {
    let mut cursor = body.walk();
    let Some(last) = body
        .named_children(&mut cursor)
        .filter(|child| !crate::languages::is_comment_kind(child.kind()))
        .last()
    else {
        return false;
    };
    has_guaranteed_return_in_stmt(last, syntax)
}

fn has_guaranteed_return_in_stmt(stmt: Node<'_>, syntax: &crate::languages::SyntaxKinds) -> bool {
    if stmt.kind().starts_with("return_") {
        return stmt.named_child(0).is_some();
    }
    if !matches!(stmt.kind(), "if_statement" | "if_expression") {
        return false;
    }
    let Some(cons) = stmt.child_by_field_name("consequence") else {
        return false;
    };
    let Some(alt) = stmt.child_by_field_name("alternative") else {
        return false;
    };
    let cons_ok = if syntax.is_block(cons.kind()) {
        has_guaranteed_return_in_body(cons, syntax)
    } else {
        has_guaranteed_return_in_stmt(cons, syntax)
    };
    let alt_ok = match alt.kind() {
        "else_clause" | "elif_clause" => alt
            .child_by_field_name("consequence")
            .or_else(|| alt.child_by_field_name("body"))
            .or_else(|| alt.named_child(0))
            .is_some_and(|inner| {
                if syntax.is_block(inner.kind()) {
                    has_guaranteed_return_in_body(inner, syntax)
                } else {
                    has_guaranteed_return_in_stmt(inner, syntax)
                }
            }),
        _ => has_guaranteed_return_in_stmt(alt, syntax),
    };
    cons_ok && alt_ok
}

fn is_boolean_expr(expr: Node<'_>, bytes: &[u8]) -> bool {
    match expr.kind() {
        "true" | "false" | "boolean_literal" | "comparison_operator" | "not_operator" => true,
        "parenthesized_expression" => expr
            .named_child(0)
            .is_some_and(|inner| is_boolean_expr(inner, bytes)),
        "unary_expression" => expr
            .child_by_field_name("operator")
            .and_then(|op| op.utf8_text(bytes).ok())
            .is_some_and(|op| op == "!"),
        "binary_expression" => is_bool_binary(expr, bytes),
        "call_expression" | "call" => is_bool_call(expr, bytes),
        _ => false,
    }
}

fn is_bool_binary(expr: Node<'_>, bytes: &[u8]) -> bool {
    let Some(op) = expr
        .child_by_field_name("operator")
        .and_then(|node| node.utf8_text(bytes).ok())
    else {
        return false;
    };
    if matches!(op, "==" | "===" | "!=" | "!==" | "<" | "<=" | ">" | ">=") {
        return true;
    }
    if matches!(op, "&&" | "||") {
        let left_ok = expr
            .child_by_field_name("left")
            .is_some_and(|n| is_boolean_expr(n, bytes));
        let right_ok = expr
            .child_by_field_name("right")
            .is_some_and(|n| is_boolean_expr(n, bytes));
        return left_ok && right_ok;
    }
    false
}

fn is_bool_call(expr: Node<'_>, bytes: &[u8]) -> bool {
    let Some(callee) = expr.child_by_field_name("function") else {
        return false;
    };
    let name = callee
        .child_by_field_name("field")
        .or_else(|| callee.child_by_field_name("property"))
        .or_else(|| callee.child_by_field_name("attribute"))
        .unwrap_or(callee);
    name.utf8_text(bytes).ok().is_some_and(|method_name| {
        matches!(
            method_name,
            "includes" | "startsWith" | "endsWith" | "isinstance" | "issubclass"
        )
    })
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
            .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_uppercase()))
    })
}

fn is_predicate_name(name: &str) -> bool {
    let clean = name.trim_start_matches('_');
    BOOL_PREDICATE_PREFIXES.iter().any(|prefix| {
        clean.strip_prefix(prefix).is_some_and(|rest| {
            rest.is_empty()
                || rest.starts_with('_')
                || rest.starts_with(|ch: char| ch.is_ascii_uppercase())
        })
    })
}

pub fn check_binding_identifier(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    pos: SourcePos,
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

    if !(ast_ctx.in_tests && name == "tmp_path") && is_transition_name(name) {
        session.emit(
            pos,
            "transition-identifier",
            format!("Identifier '{name}' contains a transition/patch marker"),
        );
    }
    if is_banned_gof_suffix(name) {
        session.emit(
            pos,
            "gof-pattern-name",
            format!("Identifier '{name}' uses banned GoF pattern suffix"),
        );
    }
    if !ast_ctx.in_tests {
        check_identifier_hygiene(node, name, ast_ctx, session);
    }
}

fn check_identifier_hygiene(
    node: Node<'_>,
    name: &str,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    let pos = SourcePos {
        line: node.start_position().row + 1 + ast_ctx.line_offset,
        column: node.start_position().column + 1,
    };
    if VAGUE_IDENTIFIERS.contains(&name) {
        session.emit(
            pos,
            "vague-identifier",
            format!("Vague identifier name '{name}'"),
        );
    }
    if name.len() != 1
        || ALLOWED_SINGLE_LETTER_IDS.contains(&name)
        || is_loop_variable(node, ast_ctx.analyzer)
    {
        return;
    }
    session.emit(
        pos,
        "single-letter-id",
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
    while let Some(rel) = lower[offset..]
        .windows(marker.len())
        .position(|window| window == marker)
    {
        let start = offset + rel;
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
        Some(ch) if ch.is_ascii_digit() => true,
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
    fn infers_boolean_returns_only_when_all_paths_return_booleans() {
        use crate::languages::parse_source;
        use crate::languages::python::PYTHON;
        use crate::languages::script::JAVASCRIPT;

        let py_cases = [
            (
                "def full(x):\n  if x:\n    return False\n  else:\n    return x > 0\n",
                true,
            ),
            ("def partial(x):\n  if x:\n    return True\n", false),
            ("def bare(x):\n  if x:\n    return\n  return True\n", false),
        ];
        for (src, expected) in py_cases {
            let tree = parse_source(&PYTHON, src).unwrap();
            let fn_node = tree.root_node().named_child(0).unwrap();
            let ctx = AstContext {
                analyzer: &PYTHON,
                bytes: src.as_bytes(),
                line_offset: 0,
                in_tests: false,
            };
            assert_eq!(
                has_inferred_boolean_return(fn_node, &ctx),
                expected,
                "{src}"
            );
        }

        let js_gen = "function* gen() { yield true; return true; }\n";
        let g_tree = parse_source(&JAVASCRIPT, js_gen).unwrap();
        let g_ctx = AstContext {
            analyzer: &JAVASCRIPT,
            bytes: js_gen.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        assert!(!has_inferred_boolean_return(
            g_tree.root_node().named_child(0).unwrap(),
            &g_ctx
        ));

        let js_arrow = "const flag = x => x > 0;\n";
        let a_tree = parse_source(&JAVASCRIPT, js_arrow).unwrap();
        let stmt = a_tree.root_node().named_child(0).unwrap();
        let decl = stmt.named_child(0).unwrap();
        let arrow = decl.child_by_field_name("value").unwrap();
        let a_ctx = AstContext {
            analyzer: &JAVASCRIPT,
            bytes: js_arrow.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        assert!(has_inferred_boolean_return(arrow, &a_ctx));
    }
}
