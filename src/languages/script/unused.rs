use tree_sitter::Node;

use crate::languages::{make_binding_site, BindingSite, ImportBinding};

pub(super) fn is_non_value_ref(node: Node<'_>, parent: Node<'_>) -> bool {
    let field = match parent.kind() {
        "member_expression" => "property",
        "assignment_expression" => "left",
        "pair" => "key",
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
    let mut out = Vec::new();
    collect_fn_params(fn_node, bytes, &mut out);
    collect_var_decls(body, bytes, &mut out);
    out
}

pub(super) fn collect_import_bindings(root: Node<'_>, bytes: &[u8]) -> Vec<ImportBinding> {
    let mut out = Vec::new();
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "import_statement" {
            collect_stmt_imports(child, bytes, &mut out);
        }
    }
    out
}

pub(super) fn collect_private_functions(root: Node<'_>, bytes: &[u8]) -> Vec<BindingSite> {
    let mut out = Vec::new();
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        match child.kind() {
            "function_declaration" | "generator_function_declaration" => {
                push_private_fn_name(child.child_by_field_name("name"), bytes, &mut out);
            }
            "lexical_declaration" | "variable_declaration" => {
                collect_top_arrow_fns(child, bytes, &mut out);
            }
            _ => {}
        }
    }
    out
}

fn collect_fn_params(fn_node: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    if let Some(single) = fn_node.child_by_field_name("parameter") {
        push_if_named(single, bytes, out);
        return;
    }
    let Some(params) = fn_node.child_by_field_name("parameters") else {
        return;
    };
    let mut cursor = params.walk();
    for param in params.named_children(&mut cursor) {
        if let Some(target) = extract_param_target(param) {
            push_if_named(target, bytes, out);
        }
    }
}

fn extract_param_target(param: Node<'_>) -> Option<Node<'_>> {
    match param.kind() {
        "required_parameter" | "optional_parameter" => param
            .child_by_field_name("pattern")
            .or_else(|| param.child_by_field_name("name")),
        "assignment_pattern" => param.child_by_field_name("left"),
        "identifier" => Some(param),
        _ => None,
    }
}

fn collect_var_decls(node: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    if matches!(
        node.kind(),
        "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "arrow_function"
            | "method_definition"
    ) {
        return;
    }
    if matches!(node.kind(), "lexical_declaration" | "variable_declaration") {
        push_declarators(node, bytes, out);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_var_decls(child, bytes, out);
    }
}

fn push_declarators(decl_list: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let mut cursor = decl_list.walk();
    for decl in decl_list.named_children(&mut cursor) {
        if decl.kind() == "variable_declarator" {
            if let Some(name_node) = decl.child_by_field_name("name") {
                push_if_named(name_node, bytes, out);
            }
        }
    }
}

fn push_if_named(node: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    if node.kind() != "identifier" {
        return;
    }
    if let Some(site) = make_binding_site(node, bytes) {
        if !site.name.starts_with('_') {
            out.push(site);
        }
    }
}

fn collect_stmt_imports(stmt: Node<'_>, bytes: &[u8], out: &mut Vec<ImportBinding>) {
    let mut cursor = stmt.walk();
    let Some(clause) = stmt
        .children(&mut cursor)
        .find(|child| child.kind() == "import_clause")
    else {
        return;
    };
    let stmt_id = stmt.id();
    let mut clause_cursor = clause.walk();
    for child in clause.named_children(&mut clause_cursor) {
        collect_clause_bindings(child, stmt_id, bytes, out);
    }
}

fn collect_clause_bindings(
    child: Node<'_>,
    stmt_id: usize,
    bytes: &[u8],
    out: &mut Vec<ImportBinding>,
) {
    match child.kind() {
        "identifier" => push_import_binding(child, stmt_id, bytes, out),
        "namespace_import" => {
            let mut cursor = child.walk();
            let ident = child
                .named_children(&mut cursor)
                .find(|node| node.kind() == "identifier");
            if let Some(node) = ident {
                push_import_binding(node, stmt_id, bytes, out);
            }
        }
        "named_imports" => collect_named_specifiers(child, stmt_id, bytes, out),
        _ => {}
    }
}

fn collect_named_specifiers(
    named: Node<'_>,
    stmt_id: usize,
    bytes: &[u8],
    out: &mut Vec<ImportBinding>,
) {
    let mut cursor = named.walk();
    for spec in named.named_children(&mut cursor) {
        if spec.kind() != "import_specifier" {
            continue;
        }
        let local = spec
            .child_by_field_name("alias")
            .or_else(|| spec.child_by_field_name("name"));
        if let Some(node) = local {
            push_import_binding(node, stmt_id, bytes, out);
        }
    }
}

fn push_import_binding(node: Node<'_>, stmt_id: usize, bytes: &[u8], out: &mut Vec<ImportBinding>) {
    if let Some(site) = make_binding_site(node, bytes) {
        out.push(ImportBinding {
            import_node_id: stmt_id,
            name: site.name,
            line: site.line,
            column: site.column,
        });
    }
}

fn collect_top_arrow_fns(decl: Node<'_>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let mut cursor = decl.walk();
    for child in decl.named_children(&mut cursor) {
        if child.kind() != "variable_declarator" {
            continue;
        }
        let is_fn = child
            .child_by_field_name("value")
            .is_some_and(|val| matches!(val.kind(), "arrow_function" | "function_expression"));
        if is_fn {
            push_private_fn_name(child.child_by_field_name("name"), bytes, out);
        }
    }
}

fn push_private_fn_name(node: Option<Node<'_>>, bytes: &[u8], out: &mut Vec<BindingSite>) {
    let Some(name_node) = node.filter(|cand| cand.kind() == "identifier") else {
        return;
    };
    if let Some(site) = make_binding_site(name_node, bytes) {
        if !matches!(site.name.as_str(), "main" | "getStaticPaths" | "load") {
            out.push(site);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::parse_source;
    use crate::languages::script::TYPESCRIPT;

    #[test]
    fn collects_script_imports_locals_and_private_functions() {
        let source = "\
import './side-effect';
import defMod, { alpha, beta as betaLocal } from './lib';
import * as ns from './ns';
function deadFn(count: number, _skip: number) { const itemA = count; return itemA; }
export function exportedFn() {}
";
        let tree = parse_source(&TYPESCRIPT, source).unwrap();
        let root = tree.root_node();
        let bytes = source.as_bytes();

        let imports: Vec<String> = collect_import_bindings(root, bytes)
            .into_iter()
            .map(|imp| imp.name)
            .collect();
        assert_eq!(imports, vec!["defMod", "alpha", "betaLocal", "ns"]);

        let priv_fns: Vec<String> = collect_private_functions(root, bytes)
            .into_iter()
            .map(|site| site.name)
            .collect();
        assert_eq!(priv_fns, vec!["deadFn"]);
    }
}
