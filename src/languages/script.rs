use tree_sitter::{Language, Node};

use crate::index::{field_text, node_text, IndexSink};

use super::{Analyzer, SyntaxKinds};

/// TypeScript / TSX / JavaScript analyzer: ESM/dynamic imports, symbols, `console.log` & bindings.
#[derive(Clone, Copy)]
pub enum ScriptDialect {
    TypeScript,
    Tsx,
    JavaScript,
}

pub struct ScriptAnalyzer {
    pub dialect: ScriptDialect,
}

pub static TYPESCRIPT: ScriptAnalyzer = ScriptAnalyzer {
    dialect: ScriptDialect::TypeScript,
};
pub static TSX: ScriptAnalyzer = ScriptAnalyzer {
    dialect: ScriptDialect::Tsx,
};
pub static JAVASCRIPT: ScriptAnalyzer = ScriptAnalyzer {
    dialect: ScriptDialect::JavaScript,
};

pub const SCRIPT_SYNTAX: SyntaxKinds = SyntaxKinds {
    functions: &[
        "function_declaration",
        "generator_function_declaration",
        "function_expression",
        "arrow_function",
        "method_definition",
    ],
    statements: &[
        "expression_statement",
        "lexical_declaration",
        "variable_declaration",
        "return_statement",
        "throw_statement",
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "switch_statement",
        "try_statement",
    ],
    branches: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "switch_case",
        "catch_clause",
        "ternary_expression",
    ],
    nesting: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "switch_statement",
        "try_statement",
    ],
    exits: &[
        "return_statement",
        "throw_statement",
        "break_statement",
        "continue_statement",
    ],
    blocks: &["statement_block"],
    loops: &["for_statement", "for_in_statement"],
    logical_operators: &[],
    logical_operator_tokens: &["&&", "||", "??"],
};

impl Analyzer for ScriptAnalyzer {
    fn grammar(&self) -> Language {
        match self.dialect {
            ScriptDialect::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            ScriptDialect::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            ScriptDialect::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        }
    }

    fn syntax(&self) -> &'static SyntaxKinds {
        &SCRIPT_SYNTAX
    }

    fn extract_ast(&self, root: Node<'_>, sink: &mut IndexSink<'_>) {
        let mut cursor = root.walk();
        for child in root.children(&mut cursor) {
            visit_top_level(child, sink);
        }
        collect_dynamic_imports(root, sink);
    }

    fn resolve_function_name<'a>(&self, node: Node<'a>) -> Option<Node<'a>> {
        if let Some(name_node) = node.child_by_field_name("name") {
            return Some(name_node);
        }
        if node.kind() == "arrow_function" {
            if let Some(parent) = node.parent() {
                if parent.kind() == "variable_declarator" {
                    return parent.child_by_field_name("name");
                }
            }
        }
        None
    }

    fn is_binding_identifier(&self, node: Node<'_>, parent: Node<'_>) -> bool {
        if matches!(parent.kind(), "formal_parameters" | "arrow_function") {
            return parent.kind() == "formal_parameters"
                || parent
                    .child_by_field_name("parameter")
                    .is_some_and(|target| target.id() == node.id());
        }
        matches!(
            parent.kind(),
            "variable_declarator"
                | "function_declaration"
                | "generator_function_declaration"
                | "method_definition"
                | "class_declaration"
                | "interface_declaration"
                | "type_alias_declaration"
                | "enum_declaration"
                | "required_parameter"
                | "optional_parameter"
        ) && parent
            .child_by_field_name("name")
            .or_else(|| parent.child_by_field_name("pattern"))
            .is_some_and(|target| target.id() == node.id())
    }

    fn is_debug_print(&self, node: Node<'_>, bytes: &[u8]) -> bool {
        node.kind() == "call_expression"
            && node
                .child_by_field_name("function")
                .and_then(|fn_node| fn_node.utf8_text(bytes).ok())
                == Some("console.log")
    }

    fn is_statement_exit_if(&self, node: Node<'_>) -> bool {
        node.kind() == "if_statement"
    }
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
    if let Some(decl) = node.child_by_field_name("declaration") {
        visit_top_level(decl, sink);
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
    let arg = node.child_by_field_name("arguments")?.named_child(0)?;
    if arg.kind() != "string" {
        return None;
    }
    let raw = node_text(arg, bytes)?;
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
        sink.symbols.push(crate::index::SymbolEntry {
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
