use std::collections::HashSet;

use tree_sitter::Node;

use crate::languages::is_comment_kind;
use crate::lint::scope::ScopeTracker;
use crate::lint::{AstContext, LintSession, SourcePos};

/// Checks a block for statements appearing after an unconditional exit (`return`/`throw`/`raise`/`break`/`continue`).
pub fn check_unreachable_in_block(
    block: Node<'_>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    let syntax = ast_ctx.analyzer.syntax();
    let mut saw_exit = false;
    let mut cursor = block.walk();

    for child in block.named_children(&mut cursor) {
        if is_comment_kind(child.kind()) || ast_ctx.analyzer.is_hoisted_decl(child) {
            continue;
        }
        if saw_exit {
            session.emit(
                SourcePos {
                    line: child.start_position().row + 1 + ast_ctx.line_offset,
                    column: child.start_position().column + 1,
                },
                "unreachable-code",
                "Statement is unreachable after exit",
            );
            return;
        }
        saw_exit = is_exit_statement(child, syntax);
    }
}

/// Checks a function for unused local variables and unused non-`_` parameters using lexical scopes.
pub fn check_unused_locals(
    fn_node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    let Some(body) = fn_node.child_by_field_name("body") else {
        return;
    };
    let params = ast_ctx
        .analyzer
        .collect_param_bindings(fn_node, ast_ctx.bytes);
    let excluded = ast_ctx
        .analyzer
        .excluded_local_names(fn_node, ast_ctx.bytes);
    let mut tracker = ScopeTracker::new(ast_ctx.analyzer.allows_same_scope_shadowing(), excluded);
    tracker.push_frame(true);
    for site in params {
        tracker.declare(site);
    }
    walk_scoped_node(body, ast_ctx, &mut tracker, session, true);
    tracker.pop_frame(ast_ctx.line_offset, session);
}

fn walk_scoped_node(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    tracker: &mut ScopeTracker,
    session: &mut LintSession<'_>,
    is_root_body: bool,
) {
    let analyzer = ast_ctx.analyzer;
    if !is_root_body && analyzer.syntax().is_function(node.kind()) {
        visit_nested_fn_scope(node, ast_ctx, tracker, session);
        return;
    }
    if let Some(val_field) = analyzer.decl_value_field(node.kind()) {
        if let Some(rhs) = node.child_by_field_name(val_field) {
            walk_scoped_node(rhs, ast_ctx, tracker, session, false);
        }
        for site in analyzer.collect_decl_bindings(node, ast_ctx.bytes) {
            tracker.declare(site);
        }
        return;
    }
    if !is_root_body && analyzer.is_scope_boundary(node.kind()) {
        tracker.push_frame(true);
        walk_scoped_children(node, ast_ctx, tracker, session);
        tracker.pop_frame(ast_ctx.line_offset, session);
        return;
    }
    record_scoped_ref(node, ast_ctx, tracker);
    walk_scoped_children(node, ast_ctx, tracker, session);
}

fn visit_nested_fn_scope(
    fn_node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    tracker: &mut ScopeTracker,
    session: &mut LintSession<'_>,
) {
    let Some(body) = fn_node.child_by_field_name("body") else {
        return;
    };
    tracker.push_frame(false);
    for site in ast_ctx
        .analyzer
        .collect_param_bindings(fn_node, ast_ctx.bytes)
    {
        tracker.declare(site);
    }
    walk_scoped_node(body, ast_ctx, tracker, session, true);
    tracker.pop_frame(ast_ctx.line_offset, session);
}

fn walk_scoped_children(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    tracker: &mut ScopeTracker,
    session: &mut LintSession<'_>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_scoped_node(child, ast_ctx, tracker, session, false);
    }
}

fn record_scoped_ref(node: Node<'_>, ast_ctx: &AstContext<'_>, tracker: &mut ScopeTracker) {
    if is_macro_format_string(node, ast_ctx) {
        if let Ok(raw) = node.utf8_text(ast_ctx.bytes) {
            let mut braced = HashSet::new();
            extract_braced_idents(raw, &mut braced);
            for ident in braced {
                tracker.mark_used(&ident);
            }
        }
        return;
    }
    if !is_ref_node_kind(node.kind()) {
        return;
    }
    let Some(parent) = node.parent() else {
        return;
    };
    if ast_ctx.analyzer.is_binding_identifier(node, parent)
        || ast_ctx.analyzer.is_non_value_ref(node, parent)
    {
        return;
    }
    if let Ok(name) = node.utf8_text(ast_ctx.bytes) {
        tracker.mark_used(name);
    }
}

/// Checks a standalone source file for unused imports and unused file-private functions.
pub fn check_file_unused(root: Node<'_>, ast_ctx: &AstContext<'_>, session: &mut LintSession<'_>) {
    let imports = collect_applicable_imports(root, ast_ctx, session);
    let priv_fns = collect_applicable_priv_fns(root, ast_ctx);
    if imports.is_empty() && priv_fns.is_empty() {
        return;
    }

    let import_ids: Vec<usize> = imports.iter().map(|imp| imp.import_node_id).collect();
    let mut refs_outside_imports = HashSet::new();
    collect_value_refs(root, ast_ctx, &import_ids, &mut refs_outside_imports);

    emit_unused_imports(&imports, &refs_outside_imports, ast_ctx, session);
    emit_unused_private_fns(&priv_fns, &refs_outside_imports, ast_ctx, session);
}

fn collect_applicable_imports(
    root: Node<'_>,
    ast_ctx: &AstContext<'_>,
    session: &LintSession<'_>,
) -> Vec<crate::languages::ImportBinding> {
    if session.path.file_name().and_then(|s| s.to_str()) == Some("__init__.py") {
        return Vec::new();
    }
    ast_ctx
        .analyzer
        .collect_import_bindings(root, ast_ctx.bytes)
}

fn collect_applicable_priv_fns(
    root: Node<'_>,
    ast_ctx: &AstContext<'_>,
) -> Vec<crate::languages::BindingSite> {
    if ast_ctx.in_tests {
        return Vec::new();
    }
    ast_ctx
        .analyzer
        .collect_private_functions(root, ast_ctx.bytes)
}

fn emit_unused_imports(
    imports: &[crate::languages::ImportBinding],
    refs: &HashSet<String>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    for imp in imports {
        if !refs.contains(&imp.name) {
            session.emit(
                SourcePos {
                    line: imp.line + ast_ctx.line_offset,
                    column: imp.column,
                },
                "unused-import",
                format!("Imported symbol '{}' is never used", imp.name),
            );
        }
    }
}

fn emit_unused_private_fns(
    priv_fns: &[crate::languages::BindingSite],
    refs: &HashSet<String>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
) {
    for fn_site in priv_fns {
        if !refs.contains(&fn_site.name) {
            session.emit(
                SourcePos {
                    line: fn_site.line + ast_ctx.line_offset,
                    column: fn_site.column,
                },
                "unused-private-fn",
                format!("Private function '{}' is never referenced", fn_site.name),
            );
        }
    }
}

fn is_exit_statement(node: Node<'_>, syntax: &crate::languages::SyntaxKinds) -> bool {
    if syntax.is_exit(node.kind()) {
        return true;
    }
    node.kind() == "expression_statement"
        && node
            .named_child(0)
            .is_some_and(|inner| syntax.is_exit(inner.kind()))
}

fn collect_value_refs(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    skip_subtree_ids: &[usize],
    refs: &mut HashSet<String>,
) {
    if skip_subtree_ids.contains(&node.id()) {
        return;
    }
    record_node_ref(node, ast_ctx, refs);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_value_refs(child, ast_ctx, skip_subtree_ids, refs);
    }
}

fn record_node_ref(node: Node<'_>, ast_ctx: &AstContext<'_>, refs: &mut HashSet<String>) {
    if is_macro_format_string(node, ast_ctx) {
        if let Ok(raw) = node.utf8_text(ast_ctx.bytes) {
            extract_braced_idents(raw, refs);
        }
        return;
    }
    if !is_ref_node_kind(node.kind()) {
        return;
    }
    let Some(parent) = node.parent() else {
        return;
    };
    if ast_ctx.analyzer.is_binding_identifier(node, parent)
        || ast_ctx.analyzer.is_non_value_ref(node, parent)
    {
        return;
    }
    if let Ok(name) = node.utf8_text(ast_ctx.bytes) {
        refs.insert(name.to_string());
    }
}

fn is_macro_format_string(node: Node<'_>, ast_ctx: &AstContext<'_>) -> bool {
    ast_ctx.analyzer.has_format_string_refs()
        && node.kind() == "string_literal"
        && is_inside_macro(node)
}

fn is_ref_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "type_identifier"
            | "shorthand_field_initializer"
            | "shorthand_property_identifier"
    )
}

fn is_inside_macro(mut node: Node<'_>) -> bool {
    while let Some(parent) = node.parent() {
        if parent.kind() == "macro_invocation" {
            return true;
        }
        node = parent;
    }
    false
}

fn extract_braced_idents(raw: &str, refs: &mut HashSet<String>) {
    let bytes = raw.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] != b'{' {
            idx += 1;
            continue;
        }
        if bytes.get(idx + 1) == Some(&b'{') {
            idx += 2;
            continue;
        }
        let Some(end) = find_closing_brace(bytes, idx + 1) else {
            break;
        };
        if let Some(ident) = parse_format_ident(&raw[idx + 1..end]) {
            refs.insert(ident.to_string());
        }
        idx = end + 1;
    }
}

fn find_closing_brace(bytes: &[u8], mut idx: usize) -> Option<usize> {
    while idx < bytes.len() {
        if bytes[idx] == b'}' {
            return Some(idx);
        }
        idx += 1;
    }
    None
}

fn parse_format_ident(inner: &str) -> Option<&str> {
    let base = inner.split(':').next()?.trim();
    let first = base.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    if base
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        Some(base)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::LintConfig;
    use crate::languages::python::PYTHON;
    use crate::languages::rust::RUST;
    use crate::languages::script::TYPESCRIPT;
    use crate::languages::{parse_source, Analyzer};

    use super::*;

    fn collect_unused_rules(
        analyzer: &'static dyn Analyzer,
        path: &str,
        source: &str,
    ) -> Vec<String> {
        let tree = parse_source(analyzer, source).unwrap();
        let cfg = LintConfig::default();
        let mut session = LintSession::new(&cfg, Path::new(path));
        let ast_ctx = AstContext {
            analyzer,
            bytes: source.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        scan_ast_unused(tree.root_node(), &ast_ctx, &mut session);
        check_file_unused(tree.root_node(), &ast_ctx, &mut session);
        session.diagnostics.into_iter().map(|d| d.rule).collect()
    }

    fn scan_ast_unused(node: Node<'_>, ast_ctx: &AstContext<'_>, session: &mut LintSession<'_>) {
        let syntax = ast_ctx.analyzer.syntax();
        if syntax.is_block(node.kind()) {
            check_unreachable_in_block(node, ast_ctx, session);
        }
        if syntax.is_function(node.kind()) {
            check_unused_locals(node, ast_ctx, session);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            scan_ast_unused(child, ast_ctx, session);
        }
    }

    #[test]
    fn detects_unreachable_unused_local_import_and_private_fn_in_ts_and_py() {
        let ts_src = "\
import { usedSym, staleSym } from './mod';
function staleFn() { return usedSym(); }
export function runFlow(unusedArg: number, _skip: number): number {
  const staleVar = 10;
  return 1;
  const deadAfter = 2;
}
";
        let ts_rules = collect_unused_rules(&TYPESCRIPT, "app.ts", ts_src);
        assert!(ts_rules.contains(&"unused-import".to_string()));
        assert!(ts_rules.contains(&"unused-private-fn".to_string()));
        assert!(ts_rules.contains(&"unused-local".to_string()));
        assert!(ts_rules.contains(&"unreachable-code".to_string()));

        let py_src = "\
import json
def helper_used():
    return 1
def flow():
    stale = 1
    stale = 2
    return helper_used()
    x = 3
";
        let py_rules = collect_unused_rules(&PYTHON, "app.py", py_src);
        assert!(py_rules.contains(&"unused-import".to_string()));
        assert!(py_rules.contains(&"unused-local".to_string()));
        assert!(py_rules.contains(&"unreachable-code".to_string()));
        assert!(!py_rules.contains(&"unused-private-fn".to_string()));
    }

    #[test]
    fn respects_rust_format_macros_comments_hoisted_js_and_test_refs() {
        let rs_src = "\
fn helper_called_in_test() -> i32 { 1 }
pub fn greet(name: &str) -> String {
    let out = format!(\"hello {name}\");
    return out; // comment stays reachable
}
#[cfg(test)]
mod suite {
    #[test]
    fn runs_helper() { assert_eq!(super::helper_called_in_test(), 1); }
}
";
        let rs_rules = collect_unused_rules(&RUST, "lib.rs", rs_src);
        assert!(rs_rules.is_empty(), "unexpected diagnostics: {rs_rules:?}");

        let js_hoisted = "\
export function runHoist() {
  return makeValue();
  function makeValue() { return 42; }
}
";
        assert!(collect_unused_rules(&TYPESCRIPT, "hoist.ts", js_hoisted).is_empty());
    }

    #[test]
    fn detects_shadowed_dead_bindings_and_unused_rust_imports() {
        let rs_shadow = "\
use std::collections::HashSet;
pub fn demo() -> i32 {
    let outer = 1;
    let outer = 2;
    let scoped = 1;
    {
        let scoped = 2;
        let _ = scoped;
    }
    outer
}
";
        let tree = parse_source(&RUST, rs_shadow).unwrap();
        let cfg = LintConfig::default();
        let mut session = LintSession::new(&cfg, Path::new("shadow.rs"));
        let ast_ctx = AstContext {
            analyzer: &RUST,
            bytes: rs_shadow.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        scan_ast_unused(tree.root_node(), &ast_ctx, &mut session);
        check_file_unused(tree.root_node(), &ast_ctx, &mut session);
        assert!(session
            .diagnostics
            .iter()
            .any(|d| d.rule == "unused-import" && d.message.contains("HashSet")));
        let unused_locals: Vec<&str> = session
            .diagnostics
            .iter()
            .filter(|d| d.rule == "unused-local")
            .map(|d| d.message.as_str())
            .collect();
        assert!(unused_locals.iter().any(|msg| msg.contains("outer")));
        assert!(unused_locals.iter().any(|msg| msg.contains("scoped")));
        assert_eq!(unused_locals.len(), 2);

        let py_nested_shadow = "\
def outer():
    val_x = 1
    def inner():
        val_x = 2
        return val_x
    return inner()
";
        let py_rules = collect_unused_rules(&PYTHON, "nested.py", py_nested_shadow);
        assert!(py_rules.contains(&"unused-local".to_string()));
    }
}
