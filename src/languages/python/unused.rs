use tree_sitter::Node;

use crate::languages::{make_binding_site, BindingSite, ImportBinding};

use super::checks::is_self_param;

pub(super) fn is_non_value_ref(node: Node<'_>, parent: Node<'_>) -> bool {
    let field = match parent.kind() {
        "attribute" => "attribute",
        "assignment" => "left",
        _ => return false,
    };
    parent
        .child_by_field_name(field)
        .is_some_and(|target| target.id() == node.id())
}

pub(super) fn collect_local_bindings(fn_node: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
    let Some(body) = fn_node.child_by_field_name("body") else {
        return Vec::new();
    };
    if is_stub_body(body) {
        return Vec::new();
    }
    let mut excluded = Vec::new();
    collect_global_names(body, bytes, &mut excluded);

    let mut out = Vec::new();
    if let Some(params) = fn_node.child_by_field_name("parameters") {
        collect_py_params(params, bytes, &mut out);
    }
    collect_assignments(body, bytes, &excluded, &mut out);
    out
}

pub(super) fn collect_import_bindings(root: Node<'_>, bytes: &[u8]) -> Vec<ImportBinding> {
    let mut out = Vec::new();
    walk_imports(root, bytes, &mut out);
    out
}

pub(super) fn collect_private_functions(root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
    let mut out = Vec::new();
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        push_private_py_fn(child, bytes, &mut out);
    }
    out
}

fn push_private_py_fn(child: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    if child.kind() != "function_definition" {
        return;
    }
    let Some(site) = child
        .child_by_field_name("name")
        .and_then(|name_node| make_binding_site(name_node, bytes))
    else {
        return;
    };
    if site.name.starts_with('_') && !site.name.starts_with("__") {
        out.push(site);
    }
}

fn is_stub_body(body: Node<'_>) -> bool {
    let mut cursor = body.walk();
    let mut count = 0usize;
    for stmt in body.named_children(&mut cursor) {
        count += 1;
        let inner = if stmt.kind() == "expression_statement" {
            stmt.named_child(0).unwrap_or(stmt)
        } else {
            stmt
        };
        if !matches!(
            inner.kind(),
            "pass_statement" | "ellipsis" | "raise_statement" | "string"
        ) {
            return false;
        }
    }
    count > 0
}

fn collect_global_names(node: Node<'_>, bytes: &[u8], out: &mut Vec<String>) {
    if matches!(node.kind(), "function_definition" | "lambda") {
        return;
    }
    if matches!(node.kind(), "global_statement" | "nonlocal_statement") {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if let Ok(name) = child.utf8_text(bytes) {
                out.push(name.to_string());
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_global_names(child, bytes, out);
    }
}

fn collect_py_params(params: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let mut cursor = params.walk();
    for child in params.named_children(&mut cursor) {
        if is_self_param(child, bytes) {
            continue;
        }
        if let Some(ident) = py_param_ident(child) {
            push_unique_binding(ident, bytes, out);
        }
    }
}

fn py_param_ident(child: Node<'_>) -> Option<Node<'_>> {
    let target = match child.kind() {
        "identifier" => Some(child),
        "typed_parameter" => child.named_child(0),
        "default_parameter" | "typed_default_parameter" => child.child_by_field_name("name"),
        _ => None,
    };
    target.filter(|node| node.kind() == "identifier")
}

fn collect_assignments(
    node: Node<'_>,
    bytes: &[u8],
    excluded: &[String],
    out: &mut Vec<BindingSite>,
) {
    if matches!(node.kind(), "function_definition" | "lambda") {
        return;
    }
    if node.kind() == "assignment" {
        push_local_assignment(node, bytes, excluded, out);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_assignments(child, bytes, excluded, out);
    }
}

fn push_local_assignment(
    assign_node: Node<'_>,
    bytes: &[u8],
    excluded: &[String],
    out: &mut Vec<BindingSite>,
) {
    let Some(left) = assign_node
        .child_by_field_name("left")
        .filter(|n| n.kind() == "identifier")
    else {
        return;
    };
    let is_global = left
        .utf8_text(bytes)
        .ok()
        .is_some_and(|name| excluded.iter().any(|item| item == name));
    if !is_global {
        push_unique_binding(left, bytes, out);
    }
}

fn push_unique_binding(node: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let Some(site) = make_binding_site(node, bytes) else {
        return;
    };
    if site.name.starts_with('_') || out.iter().any(|prev| prev.name == site.name) {
        return;
    }
    out.push(site);
}

fn walk_imports(node: Node<'_>, bytes: &[u8], out: &mut Vec<ImportBinding>) {
    if node.kind() == "import_statement" {
        collect_import_stmt(node, bytes, out);
        return;
    }
    if node.kind() == "import_from_statement" {
        collect_from_stmt(node, bytes, out);
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_imports(child, bytes, out);
    }
}

fn collect_import_stmt(stmt: Node<'_>, bytes: &[u8], out: &mut Vec<ImportBinding>) {
    let mut cursor = stmt.walk();
    for child in stmt.named_children(&mut cursor) {
        match child.kind() {
            "aliased_import" => {
                if let Some(alias) = child.child_by_field_name("alias") {
                    push_py_import(alias, stmt.id(), bytes, out);
                }
            }
            "dotted_name" => {
                if let Some(root_ident) = child.named_child(0) {
                    push_py_import(root_ident, stmt.id(), bytes, out);
                }
            }
            _ => {}
        }
    }
}

fn collect_from_stmt(stmt: Node<'_>, bytes: &[u8], out: &mut Vec<ImportBinding>) {
    let mod_node = stmt.child_by_field_name("module_name");
    if mod_node
        .and_then(|node| node.utf8_text(bytes).ok())
        .is_some_and(|name| name == "__future__")
    {
        return;
    }
    let mod_id = mod_node.map(|node| node.id());
    let stmt_id = stmt.id();
    let mut cursor = stmt.walk();
    for child in stmt.named_children(&mut cursor) {
        if Some(child.id()) != mod_id {
            push_from_import_child(child, stmt_id, bytes, out);
        }
    }
}

fn push_from_import_child(
    child: Node<'_>,
    stmt_id: usize,
    bytes: &[u8],
    out: &mut Vec<ImportBinding>,
) {
    let target = match child.kind() {
        "aliased_import" => child.child_by_field_name("alias"),
        "dotted_name" | "identifier" => Some(child),
        _ => None,
    };
    if let Some(node) = target {
        push_py_import(node, stmt_id, bytes, out);
    }
}

fn push_py_import(node: Node<'_>, stmt_id: usize, bytes: &[u8], out: &mut Vec<ImportBinding>) {
    if let Some(site) = make_binding_site(node, bytes) {
        out.push(ImportBinding {
            import_node_id: stmt_id,
            name: site.name,
            line: site.line,
            column: site.column,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::parse_source;
    use crate::languages::python::PYTHON;

    #[test]
    fn collects_python_imports_locals_and_skips_stubs_and_globals() {
        let source = "\
from __future__ import annotations
import os.path, sys as sys_mod
from pathlib import Path, PurePath as PP

def stub_fn(unused_ok: int):
    pass

def _priv_helper():
    return 1

def real_fn(self, count: int, _skip: int):
    global GLOBAL_CNT
    GLOBAL_CNT = 1
    total = count + _priv_helper()
    total = total + 1
    return total
";
        let tree = parse_source(&PYTHON, source).unwrap();
        let root = tree.root_node();
        let bytes = source.as_bytes();

        let imports: Vec<String> = collect_import_bindings(root, bytes)
            .into_iter()
            .map(|imp| imp.name)
            .collect();
        assert_eq!(imports, vec!["os", "sys_mod", "Path", "PP"]);

        let fns = collect_private_functions(root, bytes);
        assert_eq!(fns.len(), 1);
        assert_eq!(fns[0].name, "_priv_helper");

        let mut cursor = root.walk();
        let func_defs: Vec<Node<'_>> = root
            .children(&mut cursor)
            .filter(|n| n.kind() == "function_definition")
            .collect();
        assert!(collect_local_bindings(func_defs[0], bytes).is_empty());
        let real_locals: Vec<String> = collect_local_bindings(func_defs[2], bytes)
            .into_iter()
            .map(|site| site.name)
            .collect();
        assert_eq!(real_locals, vec!["count", "total"]);
    }
}
