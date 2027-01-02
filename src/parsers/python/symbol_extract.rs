use tree_sitter::Node;

use crate::parsers::symbol_sink::{field_text, node_text, IndexSink};

pub(super) fn extract_ast(root: Node<'_>, sink: &mut IndexSink<'_>) {
    extract_top_level_symbols(root, sink);
    collect_python_imports(root, sink);
}

fn extract_top_level_symbols(root: Node<'_>, sink: &mut IndexSink<'_>) {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        let target = if child.kind() == "decorated_definition" {
            child.child_by_field_name("definition")
        } else {
            Some(child)
        };
        let Some(declaration) = target else {
            continue;
        };
        match declaration.kind() {
            "function_definition" => sink.push_named_symbol(declaration, "function"),
            "class_definition" => sink.push_named_symbol(declaration, "class"),
            _ => {}
        }
    }
}

fn collect_python_imports(node: Node<'_>, sink: &mut IndexSink<'_>) {
    let line = node.start_position().row + 1 + sink.line_offset;
    if node.kind() == "import_statement" {
        extract_import_stmt(node, line, sink);
        return;
    }
    if node.kind() == "import_from_statement" {
        extract_from_stmt(node, line, sink);
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_python_imports(child, sink);
    }
}

fn extract_import_stmt(node: Node<'_>, line: usize, sink: &mut IndexSink<'_>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        let module = match child.kind() {
            "aliased_import" => field_text(child, "name", sink.bytes),
            "dotted_name" => node_text(child, sink.bytes),
            _ => None,
        };
        if let Some(mod_name) = module {
            sink.push_import(mod_name.to_string(), None, line);
        }
    }
}

fn extract_from_stmt(node: Node<'_>, line: usize, sink: &mut IndexSink<'_>) {
    let mod_node = node.child_by_field_name("module_name");
    let mod_name = mod_node
        .and_then(|mod_item| node_text(mod_item, sink.bytes))
        .unwrap_or("")
        .to_string();
    let mod_id = mod_node.map(|mod_item| mod_item.id());

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if Some(child.id()) == mod_id {
            continue;
        }
        if child.kind() == "wildcard_import" {
            sink.push_import(mod_name.clone(), None, line);
            continue;
        }
        let symbol = match child.kind() {
            "aliased_import" => field_text(child, "name", sink.bytes),
            "dotted_name" | "identifier" => node_text(child, sink.bytes),
            _ => None,
        };
        if let Some(symbol_name) = symbol {
            sink.push_import(mod_name.clone(), Some(symbol_name.to_string()), line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;

    #[test]
    fn extracts_python_imports_and_decorated_symbols() {
        let source = "\
import os, sys as system_mod
from pathlib import Path, PurePath as PP
from pkg.auth import *

@decorator
def verify_item():
    pass

@dataclass
class ConfigRecord:
    pass
";
        let tree = parse_source(&PYTHON, source).unwrap();
        let mut sink = IndexSink::new(source.as_bytes(), 10);
        extract_ast(tree.root_node(), &mut sink);

        assert!(sink
            .imports
            .iter()
            .any(|import_entry| import_entry.module == "os" && import_entry.line == 11));
        assert!(sink
            .imports
            .iter()
            .any(|import_entry| import_entry.module == "sys" && import_entry.line == 11));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "pathlib" && import_entry.symbol.as_deref() == Some("PurePath")
        }));
        assert!(sink.imports.iter().any(|import_entry| {
            import_entry.module == "pkg.auth" && import_entry.symbol.is_none()
        }));
        assert!(sink.symbols.iter().any(|symbol_entry| {
            symbol_entry.name == "verify_item"
                && symbol_entry.kind == "function"
                && symbol_entry.line == 16
                && symbol_entry.end_line == 17
        }));
        assert!(sink.symbols.iter().any(|symbol_entry| {
            symbol_entry.name == "ConfigRecord"
                && symbol_entry.kind == "class"
                && symbol_entry.line == 20
                && symbol_entry.end_line == 21
        }));
    }
}
