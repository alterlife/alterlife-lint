use tree_sitter::Node;

use crate::parsers::symbol_sink::{field_text, node_text, IndexSink, SymbolEntry};

pub(super) fn extract_ast(root: Node<'_>, sink: &mut IndexSink<'_>) {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        visit_top_level(child, sink);
    }
    collect_dynamic_imports(root, sink);
}

fn visit_top_level(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if node.kind() == "import_statement" {
        extract_import(node, sink);
        return;
    }
    if node.kind() == "export_statement" {
        extract_export_statement(node, sink);
        return;
    }
    if let Some(sym_kind) = script_symbol_kind(node.kind()) {
        sink.push_named_symbol(node, sym_kind);
        return;
    }
    if matches!(node.kind(), "lexical_declaration" | "variable_declaration") {
        extract_variable_symbols(node, sink);
    }
}

fn extract_export_statement(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if node.child_by_field_name("source").is_some() {
        extract_reexport(node, sink);
    }
    if let Some(declaration) = node.child_by_field_name("declaration") {
        visit_top_level(declaration, sink);
    }
}

fn script_symbol_kind(node_kind: &str) -> Option<&'static str> {
    match node_kind {
        "function_declaration" | "generator_function_declaration" => Some("function"),
        "class_declaration" => Some("class"),
        "interface_declaration" => Some("interface"),
        "type_alias_declaration" => Some("type"),
        "enum_declaration" => Some("enum"),
        _ => None,
    }
}

fn extract_import(node: Node<'_>, sink: &mut IndexSink<'_>) {
    let Some(module) = extract_string_field(node, "source", sink.bytes) else {
        return;
    };
    let line = node.start_position().row + 1 + sink.line_offset;
    let Some(clause) = find_child_kind(node, "import_clause") else {
        sink.push_import(module, None, line);
        return;
    };
    let before = sink.imports.len();
    append_clause_imports(clause, &module, line, sink);
    if sink.imports.len() == before {
        sink.push_import(module, None, line);
    }
}

fn append_clause_imports(clause: Node<'_>, module: &str, line: usize, sink: &mut IndexSink<'_>) {
    let mut cursor = clause.walk();
    for child in clause.named_children(&mut cursor) {
        append_clause_child(child, module, line, sink);
    }
}

fn append_clause_child(child: Node<'_>, module: &str, line: usize, sink: &mut IndexSink<'_>) {
    match child.kind() {
        "identifier" => {
            if let Some(name) = node_text(child, sink.bytes) {
                sink.push_import(module.to_string(), Some(name.to_string()), line);
            }
        }
        "namespace_import" => sink.push_import(module.to_string(), None, line),
        "named_imports" => {
            let target = SpecTarget {
                list_node: child,
                spec_kind: "import_specifier",
                module,
                line,
            };
            push_specifier_items(&target, sink);
        }
        _ => {}
    }
}

struct SpecTarget<'a> {
    list_node: Node<'a>,
    spec_kind: &'a str,
    module: &'a str,
    line: usize,
}

fn push_specifier_items(target: &SpecTarget<'_>, sink: &mut IndexSink<'_>) {
    let mut cursor = target.list_node.walk();
    for spec in target.list_node.named_children(&mut cursor) {
        if spec.kind() != target.spec_kind {
            continue;
        }
        if let Some(sym_name) = field_text(spec, "name", sink.bytes) {
            sink.push_import(
                target.module.to_string(),
                Some(sym_name.to_string()),
                target.line,
            );
        }
    }
}

fn extract_reexport(node: Node<'_>, sink: &mut IndexSink<'_>) {
    let Some(module) = extract_string_field(node, "source", sink.bytes) else {
        return;
    };
    let line = node.start_position().row + 1 + sink.line_offset;
    let before = sink.imports.len();
    if let Some(clause) = find_child_kind(node, "export_clause") {
        let target = SpecTarget {
            list_node: clause,
            spec_kind: "export_specifier",
            module: &module,
            line,
        };
        push_specifier_items(&target, sink);
    }
    if sink.imports.len() == before {
        sink.push_import(module, None, line);
    }
}

fn collect_dynamic_imports(node: Node<'_>, sink: &mut IndexSink<'_>) {
    if let Some(module) = match_dynamic_import_arg(node, sink.bytes) {
        sink.push_import(
            module,
            None,
            node.start_position().row + 1 + sink.line_offset,
        );
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_dynamic_imports(child, sink);
    }
}

fn match_dynamic_import_arg(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let fn_node = node.child_by_field_name("function")?;
    if fn_node.kind() != "import" {
        return None;
    }
    let argument = node.child_by_field_name("arguments")?.named_child(0)?;
    if argument.kind() != "string" {
        return None;
    }
    let raw = node_text(argument, bytes)?;
    Some(raw.trim_matches(['"', '\'', '`']).to_string())
}

fn extract_variable_symbols(node: Node<'_>, sink: &mut IndexSink<'_>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() != "variable_declarator" {
            continue;
        }
        let Some(name_node) = child.child_by_field_name("name") else {
            continue;
        };
        if name_node.kind() != "identifier" {
            continue;
        }
        let Some(name) = node_text(name_node, sink.bytes) else {
            continue;
        };
        let is_fn = child
            .child_by_field_name("value")
            .is_some_and(|value_node| {
                matches!(value_node.kind(), "arrow_function" | "function_expression")
            });
        sink.symbols.push(SymbolEntry {
            name: name.to_string(),
            kind: if is_fn { "function" } else { "const" }.to_string(),
            line: child.start_position().row + 1 + sink.line_offset,
        });
    }
}

fn extract_string_field(node: Node<'_>, field: &str, bytes: &[u8]) -> Option<String> {
    let raw = field_text(node, field, bytes)?;
    Some(raw.trim_matches(['"', '\'', '`']).to_string())
}

fn find_child_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .find(|child| child.kind() == kind);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::ecmascript::TYPESCRIPT;
    use crate::parsers::parse_source;

    #[test]
    fn extracts_esm_imports_reexports_dynamic_imports_and_symbols() {
        let source = "\
import defaultExport from './base';
import * as ns from './ns';
import { alpha, beta as betaAlias } from './mod';
export { gamma } from './reexp';
export interface Spec { ok: boolean }
export type Token = string;
export enum State { Ready }
export function* genSteps() {}
export const makeArrow = (count: number) => count + 1;
async function lazyLoad() { return import('./chunk'); }
";
        let tree = parse_source(&TYPESCRIPT, source).unwrap();
        let mut sink = IndexSink::new(source.as_bytes(), 0);
        extract_ast(tree.root_node(), &mut sink);

        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "./base"
                && import_entry.symbol.as_deref() == Some("defaultExport")
        }));
        assert!(sink
            .imports
            .iter()
            .any(|import_entry| import_entry.module == "./ns" && import_entry.symbol.is_none()));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "./mod" && import_entry.symbol.as_deref() == Some("beta")
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "./reexp" && import_entry.symbol.as_deref() == Some("gamma")
        }));
        assert!(sink
            .imports
            .iter()
            .any(|import_entry| import_entry.module == "./chunk" && import_entry.symbol.is_none()));
        assert_eq!(sink.symbols.len(), 6);
    }
}
