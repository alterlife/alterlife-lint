use tree_sitter::Node;

use crate::languages::{is_comment_kind, SyntaxKinds};
use crate::lint::AstContext;

pub(super) fn has_inferred_boolean_return(fn_node: Node<'_>, ast_ctx: &AstContext<'_>) -> bool {
    let Some(body) = fn_node.child_by_field_name("body").filter(|_| {
        !is_non_bool_fn_kind(fn_node) && fn_node.child_by_field_name("return_type").is_none()
    }) else {
        return false;
    };
    let syntax = ast_ctx.analyzer.syntax();
    if fn_node.kind() == "arrow_function" && !syntax.is_block(body.kind()) {
        return is_boolean_expr(body, ast_ctx.bytes);
    }
    if contains_yield_in_fn(body, syntax) {
        return false;
    }
    let mut expression_list = Vec::new();
    let mut saw_bare_return = false;
    collect_return_exprs(body, syntax, &mut expression_list, &mut saw_bare_return);
    !saw_bare_return
        && !expression_list.is_empty()
        && has_guaranteed_return_in_body(body, syntax)
        && expression_list
            .iter()
            .all(|expression| is_boolean_expr(*expression, ast_ctx.bytes))
}

fn is_non_bool_fn_kind(fn_node: Node<'_>) -> bool {
    if matches!(
        fn_node.kind(),
        "function_item" | "generator_function_declaration"
    ) {
        return true;
    }
    let mut cursor = fn_node.walk();
    for child in fn_node.children(&mut cursor) {
        if matches!(child.kind(), "async" | "*") {
            return true;
        }
    }
    false
}

fn contains_yield_in_fn(node: Node<'_>, syntax: &SyntaxKinds) -> bool {
    if syntax.is_function(node.kind()) {
        return false;
    }
    if matches!(node.kind(), "yield" | "yield_expression") {
        return true;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if contains_yield_in_fn(child, syntax) {
            return true;
        }
    }
    false
}

fn collect_return_exprs<'a>(
    node: Node<'a>,
    syntax: &SyntaxKinds,
    out: &mut Vec<Node<'a>>,
    saw_bare_return: &mut bool,
) {
    if syntax.is_function(node.kind()) {
        return;
    }
    if node.kind().starts_with("return_") {
        match node.named_child(0) {
            Some(expression) => out.push(expression),
            None => *saw_bare_return = true,
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_return_exprs(child, syntax, out, saw_bare_return);
    }
}

fn has_guaranteed_return_in_body(body: Node<'_>, syntax: &SyntaxKinds) -> bool {
    let mut cursor = body.walk();
    let Some(last) = body
        .named_children(&mut cursor)
        .filter(|child| !is_comment_kind(child.kind()))
        .last()
    else {
        return false;
    };
    has_guaranteed_return_in_stmt(last, syntax)
}

fn has_guaranteed_return_in_stmt(statement: Node<'_>, syntax: &SyntaxKinds) -> bool {
    if statement.kind().starts_with("return_") {
        return statement.named_child(0).is_some();
    }
    let Some(consequence) = statement
        .child_by_field_name("consequence")
        .filter(|_| matches!(statement.kind(), "if_statement" | "if_expression"))
    else {
        return false;
    };
    let consequence_ok = has_guaranteed_return_in_branch(consequence, syntax);
    if statement.kind() == "if_statement" && has_multi_python_alt(statement) {
        return consequence_ok && has_guaranteed_return_in_python_alts(statement, syntax);
    }
    consequence_ok
        && statement
            .child_by_field_name("alternative")
            .is_some_and(|alternative| has_guaranteed_return_in_alt(alternative, syntax))
}

fn has_guaranteed_return_in_alt(alternative: Node<'_>, syntax: &SyntaxKinds) -> bool {
    if !matches!(alternative.kind(), "else_clause" | "elif_clause") {
        return has_guaranteed_return_in_stmt(alternative, syntax);
    }
    let mut cursor = alternative.walk();
    let body = alternative
        .child_by_field_name("consequence")
        .or_else(|| alternative.child_by_field_name("body"))
        .or_else(|| {
            alternative
                .named_children(&mut cursor)
                .find(|child| !is_comment_kind(child.kind()))
        });
    body.is_some_and(|inner| has_guaranteed_return_in_branch(inner, syntax))
}

fn has_guaranteed_return_in_branch(node: Node<'_>, syntax: &SyntaxKinds) -> bool {
    if syntax.is_block(node.kind()) {
        has_guaranteed_return_in_body(node, syntax)
    } else {
        has_guaranteed_return_in_stmt(node, syntax)
    }
}

fn has_multi_python_alt(statement: Node<'_>) -> bool {
    let mut cursor = statement.walk();
    for child in statement.named_children(&mut cursor) {
        if child.kind() == "elif_clause" {
            return true;
        }
    }
    false
}

fn has_guaranteed_return_in_python_alts(statement: Node<'_>, syntax: &SyntaxKinds) -> bool {
    let mut saw_else = false;
    let mut cursor = statement.walk();
    for child in statement.named_children(&mut cursor) {
        match child.kind() {
            "elif_clause" => {
                let body = child.child_by_field_name("consequence");
                if !body.is_some_and(|block| has_guaranteed_return_in_branch(block, syntax)) {
                    return false;
                }
            }
            "else_clause" => {
                saw_else = true;
                let body = child.child_by_field_name("body");
                if !body.is_some_and(|block| has_guaranteed_return_in_branch(block, syntax)) {
                    return false;
                }
            }
            _ => {}
        }
    }
    saw_else
}

fn is_boolean_expr(expression: Node<'_>, bytes: &[u8]) -> bool {
    match expression.kind() {
        "true" | "false" | "boolean_literal" | "comparison_operator" | "not_operator" => true,
        "parenthesized_expression" => expression
            .named_child(0)
            .is_some_and(|inner| is_boolean_expr(inner, bytes)),
        "unary_expression" => expression
            .child_by_field_name("operator")
            .and_then(|operator| operator.utf8_text(bytes).ok())
            .is_some_and(|operator| operator == "!"),
        "binary_expression" => is_bool_binary(expression, bytes),
        "call_expression" | "call" => is_bool_call(expression, bytes),
        _ => false,
    }
}

fn is_bool_binary(expression: Node<'_>, bytes: &[u8]) -> bool {
    let Some(operator) = expression
        .child_by_field_name("operator")
        .and_then(|node| node.utf8_text(bytes).ok())
    else {
        return false;
    };
    if matches!(
        operator,
        "==" | "===" | "!=" | "!==" | "<" | "<=" | ">" | ">="
    ) {
        return true;
    }
    if matches!(operator, "&&" | "||") {
        let left_ok = expression
            .child_by_field_name("left")
            .is_some_and(|operand| is_boolean_expr(operand, bytes));
        let right_ok = expression
            .child_by_field_name("right")
            .is_some_and(|operand| is_boolean_expr(operand, bytes));
        return left_ok && right_ok;
    }
    false
}

fn is_bool_call(expression: Node<'_>, bytes: &[u8]) -> bool {
    let Some(callee) = expression.child_by_field_name("function") else {
        return false;
    };
    let name = callee
        .child_by_field_name("field")
        .or_else(|| callee.child_by_field_name("property"))
        .or_else(|| callee.child_by_field_name("attribute"))
        .unwrap_or(callee);
    name.utf8_text(bytes).ok().is_some_and(|method_name| {
        matches!(
            method_name,
            "includes" | "startsWith" | "endsWith" | "isinstance" | "issubclass"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::parse_source;
    use crate::languages::python::PYTHON;
    use crate::languages::script::JAVASCRIPT;

    #[test]
    fn infers_boolean_returns_only_when_all_paths_return_booleans() {
        let py_cases = [
            (
                "def full(x):\n  if x:\n    return False\n  else:\n    return x > 0\n",
                true,
            ),
            ("def partial(x):\n  if x:\n    return True\n", false),
            (
                "def elif_no_else(x):\n  if x:\n    return True\n  elif not x:\n    return False\n",
                false,
            ),
            ("def py_gen(x):\n  yield x\n  return True\n", false),
            ("async def py_async(x):\n  return x > 0\n", false),
            ("def bare(x):\n  if x:\n    return\n  return True\n", false),
        ];
        for (source, expected) in py_cases {
            let tree = parse_source(&PYTHON, source).unwrap();
            let fn_node = tree.root_node().named_child(0).unwrap();
            let context = AstContext {
                analyzer: &PYTHON,
                bytes: source.as_bytes(),
                line_offset: 0,
                in_tests: false,
            };
            assert_eq!(
                has_inferred_boolean_return(fn_node, &context),
                expected,
                "{source}"
            );
        }

        let js_gen = "function* gen() { yield true; return true; }\n";
        let generator_tree = parse_source(&JAVASCRIPT, js_gen).unwrap();
        let generator_context = AstContext {
            analyzer: &JAVASCRIPT,
            bytes: js_gen.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        assert!(!has_inferred_boolean_return(
            generator_tree.root_node().named_child(0).unwrap(),
            &generator_context
        ));

        let js_arrow = "const flag = x => x > 0;\n";
        let arrow_tree = parse_source(&JAVASCRIPT, js_arrow).unwrap();
        let statement = arrow_tree.root_node().named_child(0).unwrap();
        let declaration = statement.named_child(0).unwrap();
        let arrow = declaration.child_by_field_name("value").unwrap();
        let arrow_context = AstContext {
            analyzer: &JAVASCRIPT,
            bytes: js_arrow.as_bytes(),
            line_offset: 0,
            in_tests: false,
        };
        assert!(has_inferred_boolean_return(arrow, &arrow_context));
    }
}
