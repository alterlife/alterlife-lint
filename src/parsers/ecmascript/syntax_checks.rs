use tree_sitter::Node;

pub(super) fn resolve_function_name<'a>(node: Node<'a>) -> Option<Node<'a>> {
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

pub(super) fn is_binding_identifier(node: Node<'_>, parent: Node<'_>) -> bool {
    if matches!(parent.kind(), "formal_parameters" | "arrow_function") {
        return parent.kind() == "formal_parameters"
            || parent
                .child_by_field_name("parameter")
                .is_some_and(|target| target.id() == node.id());
    }
    if parent.kind() == "for_in_statement" {
        let mut cursor = parent.walk();
        let declares_binding = parent
            .children(&mut cursor)
            .any(|child| matches!(child.kind(), "const" | "let" | "var"));
        return declares_binding
            && node.kind() == "identifier"
            && parent
                .child_by_field_name("left")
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

pub(super) fn is_local_var_binding(node: Node<'_>, parent: Node<'_>) -> bool {
    if node.kind() != "identifier" {
        return false;
    }
    if is_script_local_root(node, parent) {
        return true;
    }
    is_in_script_local_pattern(node, parent)
}

fn is_script_local_root(child: Node<'_>, parent: Node<'_>) -> bool {
    match parent.kind() {
        "variable_declarator" => is_field_match(parent, "name", child),
        "catch_clause" => is_field_match(parent, "parameter", child),
        "for_in_statement" => has_decl_keyword(parent) && is_field_match(parent, "left", child),
        _ => false,
    }
}

fn has_decl_keyword(for_in: Node<'_>) -> bool {
    let mut cursor = for_in.walk();
    let found = for_in
        .children(&mut cursor)
        .any(|child| matches!(child.kind(), "const" | "let" | "var"));
    found
}

fn is_field_match(parent: Node<'_>, field: &str, node: Node<'_>) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|target| target.id() == node.id())
}

fn is_in_script_local_pattern(node: Node<'_>, first_parent: Node<'_>) -> bool {
    let mut child = node;
    let mut current = first_parent;
    loop {
        if !is_script_pattern_step(child, current) {
            return false;
        }
        let Some(next_parent) = current.parent() else {
            return false;
        };
        if is_script_local_root(current, next_parent) {
            return true;
        }
        child = current;
        current = next_parent;
    }
}

fn is_script_pattern_step(child: Node<'_>, parent: Node<'_>) -> bool {
    match parent.kind() {
        "array_pattern" | "rest_pattern" | "object_pattern" => true,
        "assignment_pattern" => is_field_match(parent, "left", child),
        "pair_pattern" => is_field_match(parent, "value", child),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::ecmascript::{JAVASCRIPT, TSX, TYPESCRIPT};
    use crate::parsers::parse_source;

    #[test]
    fn resolves_arrow_names_and_bindings() {
        let source = "const computeSum = value => value + 1;\n";
        let tree = parse_source(&JAVASCRIPT, source).unwrap();
        let bytes = source.as_bytes();
        let mut arrows = Vec::new();
        let mut bindings = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "arrow_function" {
                if let Some(name) = resolve_function_name(node) {
                    arrows.push(name.utf8_text(bytes).unwrap().to_string());
                }
            }
            if node.kind() == "identifier"
                && node
                    .parent()
                    .is_some_and(|parent| is_binding_identifier(node, parent))
            {
                bindings.push(node.utf8_text(bytes).unwrap().to_string());
            }
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        assert_eq!(arrows, vec!["computeSum"]);
        assert!(bindings.contains(&"computeSum".to_string()));
        assert!(bindings.contains(&"value".to_string()));
    }

    fn collect_script_locals_and_kinds(
        language: &crate::parsers::ecmascript::ScriptAnalyzer,
        source: &str,
    ) -> (Vec<String>, Vec<String>) {
        let tree = parse_source(language, source).unwrap();
        assert!(!tree.root_node().has_error());
        let bytes = source.as_bytes();
        let mut local_bindings = Vec::new();
        let mut node_kinds = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            node_kinds.push(node.kind().to_string());
            if node.kind() == "identifier"
                && node
                    .parent()
                    .is_some_and(|parent| is_local_var_binding(node, parent))
            {
                local_bindings.push(node.utf8_text(bytes).unwrap().to_string());
            }
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        (local_bindings, node_kinds)
    }

    #[test]
    fn identifies_script_local_var_bindings_and_shorthand_node_kinds() {
        let source = "\
function runTask(paramOne: number, { paramProp }: { paramProp: number }) {
  const directVar = paramOne + 1;
  let [arrItem, arrDefault = 2, ...arrRest] = [1, 2, 3];
  const { propKey: renamedLocal, shortProp, ...objRest } = getObj();
  for (let loopIdx = 0; loopIdx < 2; loopIdx++) {}
  for (const elem of [1, 2]) {}
  for (const [pairKey, pairVal] of entries) {}
  for (outerTarget of [1, 2]) {}
  try {
    return { directVar, pairKey: renamedLocal };
  } catch (caughtErr) {
    return { caughtErr };
  }
}
";
        let expected = [
            "directVar",
            "arrItem",
            "arrDefault",
            "arrRest",
            "renamedLocal",
            "objRest",
            "loopIdx",
            "elem",
            "pairKey",
            "pairVal",
            "caughtErr",
        ];
        let excluded = [
            "runTask",
            "paramOne",
            "paramProp",
            "propKey",
            "shortProp",
            "outerTarget",
        ];
        for language in [&TYPESCRIPT, &TSX] {
            let (local_bindings, node_kinds) = collect_script_locals_and_kinds(language, source);
            assert!(node_kinds
                .iter()
                .any(|kind| kind == "shorthand_property_identifier"));
            assert!(node_kinds
                .iter()
                .any(|kind| kind == "shorthand_property_identifier_pattern"));
            assert!(expected
                .iter()
                .all(|name| local_bindings.iter().any(|found| found == name)));
            assert!(excluded
                .iter()
                .all(|name| !local_bindings.iter().any(|found| found == name)));
        }
        let js_source = "\
function runJs(paramOne) {
  const localVal = paramOne + 1;
  const { propKey: aliasVal, shortKey } = getObj();
  return { localVal, aliasVal, shortKey };
}
";
        let (js_bindings, _) = collect_script_locals_and_kinds(&JAVASCRIPT, js_source);
        assert!(js_bindings.contains(&"localVal".to_string()));
        assert!(js_bindings.contains(&"aliasVal".to_string()));
        assert!(!js_bindings.contains(&"paramOne".to_string()));
        assert!(!js_bindings.contains(&"shortKey".to_string()));
    }
}
