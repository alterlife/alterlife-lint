use tree_sitter::{Language, Node};

use crate::index::{field_text, node_text, IndexSink};

use super::{Analyzer, SyntaxKinds};

/// Python language analyzer: imports, decorated symbols, `print()` detection, `self`/`cls` & bindings.
pub struct Python;

pub static PYTHON: Python = Python;

pub const PYTHON_SYNTAX: SyntaxKinds = SyntaxKinds {
    functions: &["function_definition", "lambda"],
    statements: &[
        "expression_statement",
        "return_statement",
        "raise_statement",
        "if_statement",
        "for_statement",
        "while_statement",
        "try_statement",
    ],
    branches: &[
        "if_statement",
        "elif_clause",
        "for_statement",
        "while_statement",
        "except_clause",
        "conditional_expression",
    ],
    nesting: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "try_statement",
    ],
    exits: &[
        "return_statement",
        "raise_statement",
        "break_statement",
        "continue_statement",
    ],
    blocks: &["block"],
    loops: &["for_statement"],
    logical_operators: &["boolean_operator"],
    logical_operator_tokens: &[],
};

impl Analyzer for Python {
    fn grammar(&self) -> Language {
        tree_sitter_python::LANGUAGE.into()
    }

    fn syntax(&self) -> &'static SyntaxKinds {
        &PYTHON_SYNTAX
    }

    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        extract_top_level_symbols(root, sink);
        collect_python_imports(root, sink);
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        if parent.kind() == "parameters" {
            return true;
        }
        if parent.kind() == "typed_parameter" {
            return parent
                .named_child(0)
                .is_some_and(|target| target.id() == node.id());
        }
        if parent.kind() == "assignment" {
            return parent
                .child_by_field_name("left")
                .is_some_and(|target| target.id() == node.id());
        }
        matches!(
            parent.kind(),
            "function_definition"
                | "class_definition"
                | "default_parameter"
                | "typed_default_parameter"
        ) && parent
            .child_by_field_name("name")
            .is_some_and(|target| target.id() == node.id())
    }

    fn is_self_param(&self, param: Node<'_>, bytes: &[u8]) -> bool {
        param
            .utf8_text(bytes)
            .ok()
            .is_some_and(|txt| txt == "self" || txt == "cls")
    }

    fn is_debug_print(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        node.kind() == "call"
            && node
                .child_by_field_name("function")
                .and_then(|fn_node| fn_node.utf8_text(bytes).ok())
                == Some("print")
    }

    fn is_statement_exit_if(&self, node: Node<'_>) -> bool {
        node.kind() == "if_statement"
    }

    fn is_line_comment(&self, trimmed: &str) -> bool {
        trimmed.starts_with('#') || trimmed.starts_with("//")
    }
}

fn extract_top_level_symbols(root: Node<'_>, sink: &mut IndexSink<'_>) {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        let target = if child.kind() == "decorated_definition" {
            child.child_by_field_name("definition")
        } else {
            Some(child)
        };
        let Some(decl) = target else {
            continue;
        };
        match decl.kind() {
            "function_definition" => sink.push_named_symbol(decl, "function"),
            "class_definition" => sink.push_named_symbol(decl, "class"),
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
        let sym = match child.kind() {
            "aliased_import" => field_text(child, "name", sink.bytes),
            "dotted_name" | "identifier" => node_text(child, sink.bytes),
            _ => None,
        };
        if let Some(sym_name) = sym {
            sink.push_import(mod_name.clone(), Some(sym_name.to_string()), line);
        }
    }
}
