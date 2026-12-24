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

pub(super) fn is_debug_print(node: Node<'_>, bytes: &[u8]) -> bool {
    node.kind() == "call_expression"
        && matches!(
            node.child_by_field_name("function")
                .and_then(|fn_node| fn_node.utf8_text(bytes).ok()),
            Some("console.log" | "console.warn" | "console.debug" | "console.info")
        )
}

pub(super) fn check_swallowed_error(node: Node<'_>, _bytes: &[u8]) -> Option<&'static str> {
    if node.kind() != "catch_clause" {
        return None;
    }
    let body = node.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let has_stmt = body
        .named_children(&mut cursor)
        .any(|child| child.kind() != "comment");
    (!has_stmt).then_some("Empty catch block swallows error")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::parse_source;
    use crate::languages::script::JAVASCRIPT;

    #[derive(Default)]
    struct ScriptScan {
        arrows: Vec<String>,
        bindings: Vec<String>,
        prints: usize,
    }

    fn scan(node: Node<'_>, bytes: &[u8], out: &mut ScriptScan) {
        if node.kind() == "arrow_function" {
            if let Some(name) = resolve_function_name(node) {
                out.arrows.push(name.utf8_text(bytes).unwrap().to_string());
            }
        }
        if node.kind() == "identifier"
            && node
                .parent()
                .is_some_and(|parent| is_binding_identifier(node, parent))
        {
            out.bindings
                .push(node.utf8_text(bytes).unwrap().to_string());
        }
        out.prints += usize::from(is_debug_print(node, bytes));
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            scan(child, bytes, out);
        }
    }

    #[test]
    fn resolves_arrow_names_bindings_and_console_log() {
        let source = "const computeSum = x => { console.log(x); return x + 1; };\n";
        let tree = parse_source(&JAVASCRIPT, source).unwrap();
        let mut found = ScriptScan::default();
        scan(tree.root_node(), source.as_bytes(), &mut found);

        assert_eq!(found.arrows, vec!["computeSum"]);
        assert!(found.bindings.contains(&"computeSum".to_string()));
        assert!(found.bindings.contains(&"x".to_string()));
        assert_eq!(found.prints, 1);
    }

    #[test]
    fn flags_empty_and_comment_only_catch_blocks_and_warn_info_prints() {
        let source = "\
function f() {
  try { console.warn(1); } catch {}
  try { console.info(2); } catch (err) { /* ignore */ }
  try { console.debug(3); } catch (err) { throw err; }
}
";
        let tree = parse_source(&JAVASCRIPT, source).unwrap();
        let bytes = source.as_bytes();
        let mut swallowed = 0usize;
        let mut prints = 0usize;
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            swallowed += usize::from(check_swallowed_error(node, bytes).is_some());
            prints += usize::from(is_debug_print(node, bytes));
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        assert_eq!(swallowed, 2);
        assert_eq!(prints, 3);
    }
}
