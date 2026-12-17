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
    if ast_ctx.in_tests {
        return;
    }
    let Some(name_node) = ast_ctx.analyzer.resolve_function_name(node) else {
        return;
    };
    let Ok(name) = name_node.utf8_text(ast_ctx.bytes) else {
        return;
    };
    if is_function_allowlisted(name, session) {
        return;
    }
    emit_function_name_warnings(node, name_node, ast_ctx, session);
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
    if ast_ctx.analyzer.has_boolean_return(node, ast_ctx.bytes) && !is_predicate_name(name) {
        session.emit(
            pos,
            "boolean-predicate-name",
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

    if is_transition_name(name) {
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
