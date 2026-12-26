use tree_sitter::Node;

use super::cognitive_complexity::compute_cognitive_complexity;
use crate::lint::rule_registry::{
    Diagnostic, LintEvent, NodeEvent, NodeSelector, Rule, RuleContext, RuleDescriptor, Severity,
    Subscriptions, TestScope,
};
use crate::parsers::{Analyzer, SyntaxKinds};

const FUNCTION_LIMIT_DESCRIPTORS: &[RuleDescriptor] = &[
    RuleDescriptor::builtin(
        "complexity/max-function-lines",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
    RuleDescriptor::builtin(
        "complexity/max-statements",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
    RuleDescriptor::builtin(
        "complexity/max-cyclomatic",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
    RuleDescriptor::builtin(
        "complexity/max-cognitive",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
    RuleDescriptor::builtin(
        "complexity/max-nesting",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
    RuleDescriptor::builtin(
        "complexity/max-params",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
];

const FUNCTION_NODES: &[NodeSelector] = &[NodeSelector::Function];

pub struct FunctionLimitsRule;

impl Rule for FunctionLimitsRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        FUNCTION_LIMIT_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            node_enter: FUNCTION_NODES,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::NodeEnter(node_event) = event else {
            return;
        };
        check_function_limits(node_event, context, out);
    }
}

/// Measures function body lines, statements, cyclomatic and cognitive complexity, nesting, and parameters.
fn check_function_limits(
    node_event: NodeEvent<'_>,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let Some(analyzer) = context.analyzer else {
        return;
    };
    let syntax = analyzer.syntax();
    let body_node = node_event
        .node
        .child_by_field_name("body")
        .unwrap_or(node_event.node);
    let limits = &context.options.limits;
    let line = node_event.node.start_position().row + 1 + node_event.line_offset;
    let column = node_event.node.start_position().column + 1;

    let active_lines = count_active_lines(body_node, analyzer, node_event.bytes);
    if active_lines > limits.max_function_lines {
        context.emit(
            line,
            column,
            "complexity/max-function-lines",
            format!(
                "Function body has {active_lines} lines (max {})",
                limits.max_function_lines
            ),
            out,
        );
    }
    let statement_count = count_statements(body_node, syntax);
    if statement_count > limits.max_statements {
        context.emit(
            line,
            column,
            "complexity/max-statements",
            format!(
                "Function has {statement_count} statements (max {})",
                limits.max_statements
            ),
            out,
        );
    }
    let complexity = 1 + count_branches(body_node, syntax, node_event.bytes);
    if complexity > limits.max_complexity {
        context.emit(
            line,
            column,
            "complexity/max-cyclomatic",
            format!(
                "Cyclomatic complexity is {complexity} (max {})",
                limits.max_complexity
            ),
            out,
        );
    }
    let cognitive = compute_cognitive_complexity(body_node, syntax, node_event.bytes);
    if cognitive > limits.max_cognitive_complexity {
        context.emit(
            line,
            column,
            "complexity/max-cognitive",
            format!(
                "Cognitive complexity is {cognitive} (max {})",
                limits.max_cognitive_complexity
            ),
            out,
        );
    }
    check_nesting_and_params(node_event, context, out);
}

fn check_nesting_and_params(
    node_event: NodeEvent<'_>,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let Some(analyzer) = context.analyzer else {
        return;
    };
    let syntax = analyzer.syntax();
    let body_node = node_event
        .node
        .child_by_field_name("body")
        .unwrap_or(node_event.node);
    let limits = &context.options.limits;
    let line = node_event.node.start_position().row + 1 + node_event.line_offset;
    let column = node_event.node.start_position().column + 1;
    let nesting = max_control_nesting(body_node, syntax, 0);
    if nesting > limits.max_nesting {
        context.emit(
            line,
            column,
            "complexity/max-nesting",
            format!(
                "Control flow nesting depth is {nesting} (max {})",
                limits.max_nesting
            ),
            out,
        );
    }
    let params = count_params(node_event.node, analyzer, node_event.bytes);
    if params > limits.max_params {
        context.emit(
            line,
            column,
            "complexity/max-params",
            format!(
                "Function has {params} parameters (max {})",
                limits.max_params
            ),
            out,
        );
    }
}

fn count_active_lines(node: Node<'_>, analyzer: &dyn Analyzer, bytes: &[u8]) -> usize {
    let Ok(text) = node.utf8_text(bytes) else {
        return 0;
    };
    text.lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !analyzer.is_line_comment(trimmed)
        })
        .count()
}

fn count_statements(node: Node<'_>, syntax: &SyntaxKinds) -> usize {
    let mut count = usize::from(syntax.is_statement(node.kind()));
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if syntax.is_function(child.kind()) {
            continue;
        }
        count += count_statements(child, syntax);
    }
    count
}

fn count_branches(node: Node<'_>, syntax: &SyntaxKinds, bytes: &[u8]) -> usize {
    let is_logical = is_logical_op_node(node, syntax, bytes);
    let mut branches = usize::from(syntax.is_branch(node.kind()) || is_logical);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if syntax.is_function(child.kind()) {
            continue;
        }
        branches += count_branches(child, syntax, bytes);
    }
    branches
}

fn is_logical_op_node(node: Node<'_>, syntax: &SyntaxKinds, bytes: &[u8]) -> bool {
    if syntax.logical_operators.contains(&node.kind()) {
        return true;
    }
    if syntax.logical_operator_tokens.is_empty() || node.kind() != "binary_expression" {
        return false;
    }
    node.child_by_field_name("operator")
        .and_then(|op_node| op_node.utf8_text(bytes).ok())
        .is_some_and(|op| syntax.logical_operator_tokens.contains(&op))
}

fn max_control_nesting(node: Node<'_>, syntax: &SyntaxKinds, depth: usize) -> usize {
    let next_depth = if syntax.is_nesting(node.kind()) {
        depth + 1
    } else {
        depth
    };
    let mut max_seen = next_depth;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if syntax.is_function(child.kind()) {
            continue;
        }
        max_seen = max_seen.max(max_control_nesting(child, syntax, next_depth));
    }
    max_seen
}

fn count_params(node: Node<'_>, analyzer: &dyn Analyzer, bytes: &[u8]) -> usize {
    if node.child_by_field_name("parameter").is_some()
        && node.child_by_field_name("parameters").is_none()
    {
        return 1;
    }
    let Some(params) = node.child_by_field_name("parameters") else {
        return 0;
    };
    let mut count = 0;
    let mut cursor = params.walk();
    for child in params.named_children(&mut cursor) {
        if !analyzer.is_self_param(child, bytes) {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::lint::rule_registry::{Profile, RuleCatalog, RuleOptions};
    use crate::parsers::python::PYTHON;
    use crate::parsers::rust::RUST;
    use crate::parsers::{parse_source, Analyzer};

    use super::*;

    fn analyze_first_fn(analyzer: &'static dyn Analyzer, source: &str) -> Vec<String> {
        let tree = parse_source(analyzer, source).unwrap();
        let fn_node = find_first_fn(tree.root_node(), analyzer.syntax()).unwrap();
        let builtin: Vec<Box<dyn Rule>> = vec![Box::new(FunctionLimitsRule)];
        let catalog = RuleCatalog::from_rules(&builtin);
        let rules = catalog.default_rules(Profile::Strict);
        let options = RuleOptions::default();
        let context = RuleContext::for_test(
            Path::new("demo.rs"),
            Some(analyzer),
            &options,
            &rules,
            &catalog,
        );
        let mut out = Vec::new();
        FunctionLimitsRule.on_event(
            LintEvent::NodeEnter(NodeEvent {
                selector: NodeSelector::Function,
                node: fn_node,
                bytes: source.as_bytes(),
                line_offset: 0,
            }),
            &context,
            &mut out,
        );
        out.into_iter().map(|diagnostic| diagnostic.rule).collect()
    }

    fn find_first_fn<'a>(node: Node<'a>, syntax: &SyntaxKinds) -> Option<Node<'a>> {
        if syntax.is_function(node.kind()) {
            return Some(node);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if let Some(found) = find_first_fn(child, syntax) {
                return Some(found);
            }
        }
        None
    }

    #[test]
    fn flags_nesting_params_and_complexity_but_stops_at_nested_closures() {
        let deep = "fn f(a: i32, b: i32, c: i32, d: i32, e: i32, g: i32) {\n  if a > 0 { if b > 0 { if c > 0 { if d > 0 {} } } }\n}\n";
        let rules = analyze_first_fn(&RUST, deep);
        assert!(rules.contains(&"complexity/max-params".to_string()));
        assert!(rules.contains(&"complexity/max-nesting".to_string()));

        let with_closure = "fn outer() {\n  let cb = |x: i32| { if x > 0 && x < 9 && x != 3 && x != 4 && x != 5 && x != 6 && x != 7 {} };\n}\n";
        assert!(!analyze_first_fn(&RUST, with_closure)
            .contains(&"complexity/max-cyclomatic".to_string()));

        let py_branches = "def pick(code: int, x: int) -> bool:\n  return (code == 1 or code == 2 or code == 3 or code == 4 or code == 5 or code == 6 or code == 7 or code == 8 or code == 9 or code == 10) and x > 0\n";
        assert!(analyze_first_fn(&PYTHON, py_branches)
            .contains(&"complexity/max-cyclomatic".to_string()));
    }

    #[test]
    fn scores_flat_else_if_and_python_elif_else_without_double_counting() {
        let rs_flat = "fn pick(a: bool, b: bool) { if a {} else /* comment */ if b {} else {} }\n";
        let rs_tree = parse_source(&RUST, rs_flat).unwrap();
        let rs_body = find_first_fn(rs_tree.root_node(), RUST.syntax())
            .unwrap()
            .child_by_field_name("body")
            .unwrap();
        assert_eq!(
            compute_cognitive_complexity(rs_body, RUST.syntax(), rs_flat.as_bytes()),
            3
        );

        let rs_else_nested =
            "fn f(a: bool, b: bool, c: bool) { if a { if b {} } else { if c {} } }\n";
        let nested_tree = parse_source(&RUST, rs_else_nested).unwrap();
        let nested_body = find_first_fn(nested_tree.root_node(), RUST.syntax())
            .unwrap()
            .child_by_field_name("body")
            .unwrap();
        assert_eq!(
            compute_cognitive_complexity(nested_body, RUST.syntax(), rs_else_nested.as_bytes()),
            6
        );

        let py_src = "def f(a, b, x, y):\n  if a:\n    pass\n  elif b:\n    if x:\n      pass\n  else:\n    if y:\n      pass\n";
        let py_tree = parse_source(&PYTHON, py_src).unwrap();
        let py_body = find_first_fn(py_tree.root_node(), PYTHON.syntax())
            .unwrap()
            .child_by_field_name("body")
            .unwrap();
        assert_eq!(
            compute_cognitive_complexity(py_body, PYTHON.syntax(), py_src.as_bytes()),
            7
        );
    }

    #[test]
    fn flags_cognitive_complexity() {
        let tangled = "\
fn tangled(a: bool, b: bool, c: bool, d: bool) {
    if a || b {
        for _ in 0..2 {
            if b {
                while c {
                    if d { let _ = 1; }
                }
            }
        }
    }
}
";
        assert!(analyze_first_fn(&RUST, tangled).contains(&"complexity/max-cognitive".to_string()));
    }
}
