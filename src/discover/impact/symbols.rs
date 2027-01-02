use std::collections::{BTreeMap, HashMap, HashSet};

use tree_sitter::{Node, Tree};

use crate::parsers::symbol_sink::{field_text, node_text};
use crate::parsers::{lint_language_for, LintLanguage, ParserKind, SourceUnit};

use super::ast_compare::{is_node_slice_equal_modulo_comments, non_comment_children};
use super::rust_symbols::{append_changed_rust_test_mods, TestModSlice};
use super::ChangedSymbol;

pub struct UnitSymbolDiff {
    pub changed_symbols: Vec<ChangedSymbol>,
    pub extra_caller_symbols: HashSet<String>,
    pub module_level_changed: bool,
}

pub struct ParsedUnitRef<'a> {
    pub unit: &'a SourceUnit,
    pub tree: &'a Tree,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SymbolKey {
    pub container: Option<String>,
    pub name: String,
    pub kind: String,
    pub in_tests: bool,
}

pub(super) struct ExtractedSymbol<'a> {
    pub key: SymbolKey,
    pub line: usize,
    pub nodes: Vec<Node<'a>>,
    pub extra_caller_symbols: Vec<String>,
    pub declaration_tag: Option<&'static str>,
    pub broadens_to_module_callers: bool,
}

pub(super) struct UnitExtraction<'a> {
    pub symbols: Vec<ExtractedSymbol<'a>>,
    pub module_items: Vec<Node<'a>>,
    pub rust_test_mods: Vec<RustTestMod<'a>>,
}

pub(super) struct RustTestMod<'a> {
    pub name: String,
    pub line: usize,
    pub nodes: Vec<Node<'a>>,
}

pub(super) struct ExtractState<'a> {
    pub bytes: &'a [u8],
    pub line_offset: usize,
    pub in_tests: bool,
    pub language: &'static dyn LintLanguage,
    pub out: UnitExtraction<'a>,
}

impl<'a> ExtractState<'a> {
    fn new(kind: ParserKind, bytes: &'a [u8], line_offset: usize, in_tests: bool) -> Self {
        Self {
            bytes,
            line_offset,
            in_tests,
            language: lint_language_for(kind),
            out: UnitExtraction {
                symbols: Vec::new(),
                module_items: Vec::new(),
                rust_test_mods: Vec::new(),
            },
        }
    }
}

pub fn diff_unit_symbols(
    relative_path: &str,
    before: &ParsedUnitRef<'_>,
    after: &ParsedUnitRef<'_>,
    file_in_tests: bool,
) -> UnitSymbolDiff {
    let before_bytes = before.unit.code.as_bytes();
    let after_bytes = after.unit.code.as_bytes();
    let before_extracted = extract_unit(before, file_in_tests);
    let after_extracted = extract_unit(after, file_in_tests);
    let module_level_changed = !is_node_slice_equal_modulo_comments(
        &before_extracted.module_items,
        before_bytes,
        &after_extracted.module_items,
        after_bytes,
    );
    let (mut changed_symbols, extra_caller_symbols, broadens_callers) = compare_symbol_maps(
        relative_path,
        &before_extracted.symbols,
        before_bytes,
        &after_extracted.symbols,
        after_bytes,
    );
    let module_level_changed = module_level_changed || broadens_callers;
    if !changed_symbols.iter().any(|symbol| symbol.in_tests) {
        let before_mods = TestModSlice {
            mods: &before_extracted.rust_test_mods,
            bytes: before_bytes,
        };
        let after_mods = TestModSlice {
            mods: &after_extracted.rust_test_mods,
            bytes: after_bytes,
        };
        append_changed_rust_test_mods(
            relative_path,
            &before_mods,
            &after_mods,
            &mut changed_symbols,
        );
    }
    UnitSymbolDiff {
        changed_symbols,
        extra_caller_symbols,
        module_level_changed,
    }
}

fn compare_symbol_maps(
    relative_path: &str,
    before_symbols: &[ExtractedSymbol<'_>],
    before_bytes: &[u8],
    after_symbols: &[ExtractedSymbol<'_>],
    after_bytes: &[u8],
) -> (Vec<ChangedSymbol>, HashSet<String>, bool) {
    let before_map = group_symbols(before_symbols);
    let after_map = group_symbols(after_symbols);
    let mut all_keys = BTreeMap::new();
    for key in before_map.keys().chain(after_map.keys()) {
        all_keys.insert(key.clone(), ());
    }
    let mut changed_symbols = Vec::new();
    let mut extra_caller_symbols = HashSet::new();
    let mut broadens_callers = false;
    for key in all_keys.into_keys() {
        let before_group = before_map.get(&key).map(Vec::as_slice).unwrap_or(&[]);
        let after_group = after_map.get(&key).map(Vec::as_slice).unwrap_or(&[]);
        if is_symbol_group_equal(before_group, before_bytes, after_group, after_bytes) {
            continue;
        }
        let line = after_group
            .first()
            .or_else(|| before_group.first())
            .map_or(1, |entry| entry.line);
        changed_symbols.push(ChangedSymbol {
            path: relative_path.to_string(),
            name: key.name,
            kind: key.kind,
            line,
            in_tests: key.in_tests,
        });
        for entry in before_group.iter().chain(after_group.iter()) {
            extra_caller_symbols.extend(entry.extra_caller_symbols.iter().cloned());
            if entry.broadens_to_module_callers {
                broadens_callers = true;
            }
        }
    }
    (changed_symbols, extra_caller_symbols, broadens_callers)
}

fn group_symbols<'a>(
    symbols: &'a [ExtractedSymbol<'a>],
) -> BTreeMap<SymbolKey, Vec<&'a ExtractedSymbol<'a>>> {
    let mut grouped: BTreeMap<SymbolKey, Vec<&'a ExtractedSymbol<'a>>> = BTreeMap::new();
    for symbol in symbols {
        grouped.entry(symbol.key.clone()).or_default().push(symbol);
    }
    grouped
}

fn is_symbol_group_equal(
    before_group: &[&ExtractedSymbol<'_>],
    before_bytes: &[u8],
    after_group: &[&ExtractedSymbol<'_>],
    after_bytes: &[u8],
) -> bool {
    if before_group.len() != after_group.len() {
        return false;
    }
    before_group
        .iter()
        .zip(after_group.iter())
        .all(|(before_symbol, after_symbol)| {
            before_symbol.declaration_tag == after_symbol.declaration_tag
                && is_node_slice_equal_modulo_comments(
                    &before_symbol.nodes,
                    before_bytes,
                    &after_symbol.nodes,
                    after_bytes,
                )
        })
}

fn extract_unit<'a>(parsed: &'a ParsedUnitRef<'a>, file_in_tests: bool) -> UnitExtraction<'a> {
    let mut state = ExtractState::new(
        parsed.unit.kind,
        parsed.unit.code.as_bytes(),
        parsed.unit.line_offset,
        file_in_tests,
    );
    let root = parsed.tree.root_node();
    match parsed.unit.kind {
        ParserKind::Python => extract_python_unit(root, &mut state),
        ParserKind::TypeScript | ParserKind::Tsx | ParserKind::JavaScript => {
            extract_script_unit(root, &mut state);
        }
        ParserKind::Rust => super::rust_symbols::extract_rust_unit(root, &mut state),
    }
    state.out
}

fn extract_python_unit<'a>(root: Node<'a>, state: &mut ExtractState<'a>) {
    let mut aliases: HashMap<String, Vec<String>> = HashMap::new();
    for child in non_comment_children(root) {
        let target = if child.kind() == "decorated_definition" {
            child.child_by_field_name("definition")
        } else {
            Some(child)
        };
        let Some(declaration) = target else {
            state.out.module_items.push(child);
            continue;
        };
        let symbol_kind = match declaration.kind() {
            "function_definition" => Some("function"),
            "class_definition" => Some("class"),
            _ => None,
        };
        if let (Some(kind_label), Some(name)) =
            (symbol_kind, field_text(declaration, "name", state.bytes))
        {
            state.out.symbols.push(ExtractedSymbol {
                key: SymbolKey {
                    container: None,
                    name: name.to_string(),
                    kind: kind_label.to_string(),
                    in_tests: state.in_tests,
                },
                line: declaration.start_position().row + 1 + state.line_offset,
                nodes: vec![child],
                extra_caller_symbols: Vec::new(),
                declaration_tag: None,
                broadens_to_module_callers: name.starts_with('_'),
            });
        } else {
            collect_python_alias(child, state.bytes, &mut aliases);
            state.out.module_items.push(child);
        }
    }
    for symbol in &mut state.out.symbols {
        if let Some(names) = aliases.get(&symbol.key.name) {
            symbol.extra_caller_symbols.extend(names.iter().cloned());
        }
    }
}

fn collect_python_alias(node: Node<'_>, bytes: &[u8], aliases: &mut HashMap<String, Vec<String>>) {
    if node.kind() != "expression_statement" {
        return;
    }
    let Some(mut assignment) = node.named_child(0) else {
        return;
    };
    let mut alias_names = Vec::new();
    while assignment.kind() == "assignment" {
        let Some(left) = assignment.child_by_field_name("left") else {
            return;
        };
        let Some(right) = assignment.child_by_field_name("right") else {
            return;
        };
        if left.kind() != "identifier" {
            return;
        }
        let Some(alias_name) = node_text(left, bytes) else {
            return;
        };
        alias_names.push(alias_name.to_string());
        if right.kind() == "identifier" {
            if let Some(target_name) = node_text(right, bytes) {
                aliases
                    .entry(target_name.to_string())
                    .or_default()
                    .extend(alias_names);
            }
            return;
        }
        assignment = right;
    }
}

fn extract_script_unit<'a>(root: Node<'a>, state: &mut ExtractState<'a>) {
    let mut export_metadata = ScriptExportMetadata::default();
    for child in non_comment_children(root) {
        if extract_script_item(child, state).is_none() {
            collect_standalone_export_metadata(child, state.bytes, &mut export_metadata);
            state.out.module_items.push(child);
        }
    }
    apply_standalone_export_metadata(&mut state.out.symbols, &export_metadata);
}

#[derive(Default)]
struct ScriptExportMetadata {
    default_exports: HashSet<String>,
    named_exports: HashSet<String>,
    export_aliases: HashMap<String, Vec<String>>,
}

fn collect_standalone_export_metadata(
    node: Node<'_>,
    bytes: &[u8],
    metadata: &mut ScriptExportMetadata,
) {
    if node.kind() != "export_statement" || node.child_by_field_name("source").is_some() {
        return;
    }
    if has_default_keyword(node) {
        collect_export_default_identifiers(node, bytes, &mut metadata.default_exports);
        return;
    }
    let mut cursor = node.walk();
    let clause = node
        .children(&mut cursor)
        .find(|child| child.kind() == "export_clause");
    if let Some(export_clause) = clause {
        collect_export_clause_aliases(export_clause, bytes, metadata);
    }
}

fn collect_export_default_identifiers(
    export_node: Node<'_>,
    bytes: &[u8],
    default_exports: &mut HashSet<String>,
) {
    let mut stack = vec![export_node];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "identifier" | "shorthand_property_identifier") {
            if let Ok(name) = node.utf8_text(bytes) {
                default_exports.insert(name.to_string());
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

fn collect_export_clause_aliases(
    export_clause: Node<'_>,
    bytes: &[u8],
    metadata: &mut ScriptExportMetadata,
) {
    let mut cursor = export_clause.walk();
    for specifier in export_clause.named_children(&mut cursor) {
        if specifier.kind() != "export_specifier" {
            continue;
        }
        let Some(local_name) = field_text(specifier, "name", bytes) else {
            continue;
        };
        metadata.named_exports.insert(local_name.to_string());
        let Some(alias_name) = field_text(specifier, "alias", bytes) else {
            continue;
        };
        if alias_name == "default" {
            metadata.default_exports.insert(local_name.to_string());
        } else {
            metadata
                .export_aliases
                .entry(local_name.to_string())
                .or_default()
                .push(alias_name.to_string());
        }
    }
}

fn apply_standalone_export_metadata(
    symbols: &mut [ExtractedSymbol<'_>],
    metadata: &ScriptExportMetadata,
) {
    for symbol in symbols {
        if metadata.default_exports.contains(&symbol.key.name) {
            symbol.broadens_to_module_callers = true;
        } else if metadata.named_exports.contains(&symbol.key.name)
            && symbol.declaration_tag != Some("export_default")
        {
            symbol.broadens_to_module_callers = false;
        }
        if let Some(aliases) = metadata.export_aliases.get(&symbol.key.name) {
            symbol.extra_caller_symbols.extend(aliases.iter().cloned());
        }
    }
}

fn extract_script_item<'a>(node: Node<'a>, state: &mut ExtractState<'a>) -> Option<()> {
    if node.kind() == "export_statement" {
        if node.child_by_field_name("source").is_some() {
            return None;
        }
        let declaration = node.child_by_field_name("declaration")?;
        return extract_script_declaration(node, declaration, true, state);
    }
    extract_script_declaration(node, node, false, state)
}

fn extract_script_declaration<'a>(
    wrapper: Node<'a>,
    declaration: Node<'a>,
    exported: bool,
    state: &mut ExtractState<'a>,
) -> Option<()> {
    if let Some(kind_label) = script_decl_kind(declaration.kind()) {
        let name = field_text(declaration, "name", state.bytes)?;
        let is_inline_default = exported && has_default_keyword(wrapper);
        let broadens = !exported || is_inline_default;
        state.out.symbols.push(ExtractedSymbol {
            key: SymbolKey {
                container: None,
                name: name.to_string(),
                kind: kind_label.to_string(),
                in_tests: state.in_tests,
            },
            line: declaration.start_position().row + 1 + state.line_offset,
            nodes: vec![wrapper],
            extra_caller_symbols: Vec::new(),
            declaration_tag: is_inline_default.then_some("export_default"),
            broadens_to_module_callers: broadens,
        });
        return Some(());
    }
    if matches!(
        declaration.kind(),
        "lexical_declaration" | "variable_declaration"
    ) {
        return extract_script_variables(declaration, exported, state);
    }
    None
}

fn script_decl_kind(node_kind: &str) -> Option<&'static str> {
    match node_kind {
        "function_declaration" | "generator_function_declaration" => Some("function"),
        "class_declaration" => Some("class"),
        "interface_declaration" => Some("interface"),
        "type_alias_declaration" => Some("type"),
        "enum_declaration" => Some("enum"),
        _ => None,
    }
}

fn extract_script_variables<'a>(
    declaration: Node<'a>,
    exported: bool,
    state: &mut ExtractState<'a>,
) -> Option<()> {
    let mut cursor = declaration.walk();
    let declarators: Vec<Node<'a>> = declaration
        .named_children(&mut cursor)
        .filter(|child| child.kind() == "variable_declarator")
        .collect();
    if declarators.is_empty() {
        return None;
    }
    let all_simple = declarators.iter().all(|entry| {
        entry
            .child_by_field_name("name")
            .is_some_and(|name_node| name_node.kind() == "identifier")
    });
    if !all_simple {
        return None;
    }
    let keyword_tag = script_var_tag(declaration, exported);
    for declarator in declarators {
        let name_node = declarator.child_by_field_name("name")?;
        let name = node_text(name_node, state.bytes)?;
        let is_function = declarator
            .child_by_field_name("value")
            .is_some_and(|initializer| {
                matches!(initializer.kind(), "arrow_function" | "function_expression")
            });
        state.out.symbols.push(ExtractedSymbol {
            key: SymbolKey {
                container: None,
                name: name.to_string(),
                kind: if is_function { "function" } else { "const" }.to_string(),
                in_tests: state.in_tests,
            },
            line: declarator.start_position().row + 1 + state.line_offset,
            nodes: vec![declarator],
            extra_caller_symbols: Vec::new(),
            declaration_tag: Some(keyword_tag),
            broadens_to_module_callers: !exported,
        });
    }
    Some(())
}

fn has_default_keyword(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == "default");
    found
}

fn script_var_tag(declaration: Node<'_>, exported: bool) -> &'static str {
    let keyword = declaration
        .child(0)
        .map(|first| first.kind())
        .unwrap_or("const");
    match (exported, keyword) {
        (true, "const") => "export_const",
        (true, "let") => "export_let",
        (true, _) => "export_var",
        (false, "const") => "const",
        (false, "let") => "let",
        (false, _) => "var",
    }
}
