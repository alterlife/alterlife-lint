use tree_sitter::Node;

use super::naming_terms::{
    ABBREVIATED_IDENTIFIERS, ALLOWED_SINGLE_LETTER_IDS, BOOL_PREDICATE_PREFIXES,
    LOOP_REVIEW_SINGLE_LETTER_IDS, TICKET_TEST_MARKERS, TRANSITION_PREFIXES, VAGUE_CAMEL_PREFIXES,
    VAGUE_FUNCTION_EXACT, VAGUE_FUNCTION_PREFIXES, VAGUE_IDENTIFIERS,
};
use crate::engine::{
    Diagnostic, LintEvent, NodeEvent, NodeSelector, Rule, RuleContext, RuleDescriptor, Severity,
    Subscriptions, TestScope,
};
use crate::parsers::LintLanguage;
use crate::rules::bool_return::has_inferred_boolean_return;

const fn naming_descriptor(
    id: &'static str,
    standard: Severity,
    scope: TestScope,
) -> RuleDescriptor {
    RuleDescriptor::builtin(id, Severity::Error, standard, scope)
}

const FUNCTION_NAMING_DESCRIPTORS: &[RuleDescriptor] = &[
    naming_descriptor("naming/vague-function", Severity::Warn, TestScope::Skipped),
    naming_descriptor(
        "naming/boolean-predicate",
        Severity::Warn,
        TestScope::Skipped,
    ),
    naming_descriptor("naming/ticket-test", Severity::Warn, TestScope::Only),
];

const BINDING_NAMING_DESCRIPTORS: &[RuleDescriptor] = &[
    naming_descriptor("naming/transition-id", Severity::Error, TestScope::Enforced),
    naming_descriptor("naming/gof-pattern", Severity::Error, TestScope::Enforced),
    naming_descriptor("naming/vague-id", Severity::Warn, TestScope::Enforced),
    naming_descriptor("naming/abbreviated-id", Severity::Warn, TestScope::Enforced),
    naming_descriptor(
        "naming/single-letter-id",
        Severity::Warn,
        TestScope::Enforced,
    ),
];

const FUNCTION_NODES: &[NodeSelector] = &[NodeSelector::Function];
const BINDING_NODES: &[NodeSelector] = &[NodeSelector::BindingIdentifier];

pub struct FunctionNamingRule;

impl Rule for FunctionNamingRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        FUNCTION_NAMING_DESCRIPTORS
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
        check_function_name(node_event, context, out);
    }
}

pub struct BindingNamingRule;

impl Rule for BindingNamingRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        BINDING_NAMING_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            node_enter: BINDING_NODES,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::NodeEnter(node_event) = event else {
            return;
        };
        check_binding_identifier(node_event, context, out);
    }
}

fn check_function_name(
    node_event: NodeEvent<'_>,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let Some(language) = context.language else {
        return;
    };
    let Some(name_node) = language.resolve_function_name(node_event.node) else {
        return;
    };
    let Ok(name) = name_node.utf8_text(node_event.bytes) else {
        return;
    };
    if context
        .options
        .naming
        .allow_functions
        .iter()
        .any(|allowed| allowed == name)
    {
        return;
    }
    let line = name_node.start_position().row + 1 + node_event.line_offset;
    let column = name_node.start_position().column + 1;
    if context.is_active("naming/ticket-test") && is_ticket_test_name(name) {
        context.emit(
            line,
            column,
            "naming/ticket-test",
            format!("Test function '{name}' references a ticket/issue instead of behavior"),
            out,
        );
    }
    if context.is_active("naming/vague-function") && is_vague_function_name(name) {
        context.emit(
            line,
            column,
            "naming/vague-function",
            format!("Function name '{name}' uses generic filler instead of domain action"),
            out,
        );
    }
    if context.is_active("naming/boolean-predicate") {
        let is_bool = language.has_boolean_return(node_event.node, node_event.bytes)
            || has_inferred_boolean_return(node_event.node, language, node_event.bytes);
        if is_bool && !is_predicate_name(name) {
            context.emit(
                line,
                column,
                "naming/boolean-predicate",
                format!(
                    "Boolean function '{name}' must read as a predicate (is/has/can/should/...)"
                ),
                out,
            );
        }
    }
}

fn is_vague_function_name(name: &str) -> bool {
    let clean = name.trim_start_matches('_');
    if VAGUE_FUNCTION_EXACT.contains(&clean)
        || VAGUE_FUNCTION_PREFIXES
            .iter()
            .any(|prefix| clean.starts_with(prefix))
    {
        return true;
    }
    VAGUE_CAMEL_PREFIXES.iter().any(|prefix| {
        clean
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with(|character: char| character.is_ascii_uppercase()))
    })
}

fn is_predicate_name(name: &str) -> bool {
    let clean = name.trim_start_matches('_');
    BOOL_PREDICATE_PREFIXES.iter().any(|prefix| {
        clean.strip_prefix(prefix).is_some_and(|rest| {
            rest.is_empty()
                || rest.starts_with('_')
                || rest.starts_with(|character: char| character.is_ascii_uppercase())
        })
    })
}

struct BindingHit<'a> {
    node: Node<'a>,
    name: &'a str,
    language: &'static dyn LintLanguage,
    line: usize,
    column: usize,
}

fn check_binding_identifier(
    node_event: NodeEvent<'_>,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let Some(language) = context.language else {
        return;
    };
    let Ok(name) = node_event.node.utf8_text(node_event.bytes) else {
        return;
    };
    if context
        .options
        .naming
        .allow_identifiers
        .iter()
        .any(|allowed| allowed == name)
        || (context.in_tests && language.allowed_test_identifiers().contains(&name))
    {
        return;
    }
    let hit = BindingHit {
        node: node_event.node,
        name,
        language,
        line: node_event.node.start_position().row + 1 + node_event.line_offset,
        column: node_event.node.start_position().column + 1,
    };
    if is_transition_name(name) {
        context.emit(
            hit.line,
            hit.column,
            "naming/transition-id",
            format!("Identifier '{name}' contains a transition/patch marker"),
            out,
        );
    }
    if is_banned_gof_suffix(name) {
        context.emit(
            hit.line,
            hit.column,
            "naming/gof-pattern",
            format!("Identifier '{name}' uses banned GoF pattern suffix"),
            out,
        );
    }
    check_identifier_hygiene(&hit, context, out);
}

fn check_identifier_hygiene(
    hit: &BindingHit<'_>,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    if VAGUE_IDENTIFIERS.contains(&hit.name) {
        context.emit(
            hit.line,
            hit.column,
            "naming/vague-id",
            format!("Vague identifier name '{}'", hit.name),
            out,
        );
    }
    if ABBREVIATED_IDENTIFIERS.contains(&hit.name) {
        context.emit(
            hit.line,
            hit.column,
            "naming/abbreviated-id",
            format!(
                "Abbreviated identifier '{}' is unclear out of context; spell out the full word or allowlist a repo convention",
                hit.name
            ),
            out,
        );
    }
    if hit.name.len() != 1 || ALLOWED_SINGLE_LETTER_IDS.contains(&hit.name) {
        return;
    }
    if LOOP_REVIEW_SINGLE_LETTER_IDS.contains(&hit.name)
        && is_loop_header_variable(hit.node, hit.language)
    {
        context.emit_review(
            hit.line,
            hit.column,
            "naming/single-letter-id",
            format!(
                "Loop variable '{}' is short; confirm it is clear in context or spell out what it represents",
                hit.name
            ),
            out,
        );
        return;
    }
    context.emit(
        hit.line,
        hit.column,
        "naming/single-letter-id",
        format!("Single-letter identifier '{}'", hit.name),
        out,
    );
}

fn is_transition_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    TRANSITION_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn is_banned_gof_suffix(name: &str) -> bool {
    ["Factory", "Strategy", "Adapter", "Manager", "Helper"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

fn is_loop_header_variable(node: Node<'_>, language: &dyn LintLanguage) -> bool {
    let syntax = language.syntax();
    let mut child = node;
    while let Some(parent) = child.parent() {
        if let Some(binding_field) = language.loop_header_field(parent.kind()) {
            return parent
                .child_by_field_name(binding_field)
                .is_some_and(|header| header.id() == child.id());
        }
        if syntax.is_function(parent.kind()) {
            return false;
        }
        child = parent;
    }
    false
}

fn is_ticket_test_name(name: &str) -> bool {
    let raw = name.as_bytes();
    let lower = name.to_ascii_lowercase();
    TICKET_TEST_MARKERS
        .iter()
        .any(|marker| has_marker_with_digits(raw, lower.as_bytes(), marker.as_bytes()))
}

fn has_marker_with_digits(raw: &[u8], lower: &[u8], marker: &[u8]) -> bool {
    let mut offset = 0;
    while let Some(relative_index) = lower[offset..]
        .windows(marker.len())
        .position(|window| window == marker)
    {
        let start = offset + relative_index;
        let boundary = start == 0
            || !raw[start - 1].is_ascii_alphanumeric()
            || raw[start].is_ascii_uppercase();
        if boundary && starts_with_optional_sep_digit(&raw[start + marker.len()..]) {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn starts_with_optional_sep_digit(tail: &[u8]) -> bool {
    match tail.first() {
        Some(byte) if byte.is_ascii_digit() => true,
        Some(b'_' | b'-') => tail.get(1).is_some_and(u8::is_ascii_digit),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::engine::{Profile, RuleCatalog, RuleOptions};
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;
    use crate::parsers::rust::RUST;

    use super::*;

    fn test_catalog() -> RuleCatalog {
        let builtin: Vec<Box<dyn Rule>> =
            vec![Box::new(FunctionNamingRule), Box::new(BindingNamingRule)];
        RuleCatalog::from_rules(&builtin)
    }

    fn run_binding_checks(
        language: &'static dyn LintLanguage,
        path: &str,
        source: &str,
        in_tests: bool,
    ) -> Vec<Diagnostic> {
        let tree = parse_source(language, source).unwrap();
        let catalog = test_catalog();
        let rules = catalog.default_rules(Profile::Strict);
        let options = RuleOptions::default();
        let context =
            RuleContext::for_test(Path::new(path), Some(language), &options, &rules, &catalog)
                .with_tests(in_tests);
        let mut out = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            if language.is_binding_identifier_node(node) {
                BindingNamingRule.on_event(
                    LintEvent::NodeEnter(NodeEvent {
                        selector: NodeSelector::BindingIdentifier,
                        node,
                        bytes: source.as_bytes(),
                        line_offset: 0,
                    }),
                    &context,
                    &mut out,
                );
            }
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
        out
    }

    fn run_function_checks(source: &str, in_tests: bool) -> Vec<String> {
        let tree = parse_source(&RUST, source).unwrap();
        let catalog = test_catalog();
        let rules = catalog.default_rules(Profile::Strict);
        let options = RuleOptions::default();
        let path = if in_tests {
            Path::new("tests/case.rs")
        } else {
            Path::new("src/lib.rs")
        };
        let context = RuleContext::for_test(path, Some(&RUST), &options, &rules, &catalog)
            .with_tests(in_tests);
        let mut out = Vec::new();
        let mut cursor = tree.root_node().walk();
        for child in tree.root_node().children(&mut cursor) {
            if child.kind() == "function_item" {
                FunctionNamingRule.on_event(
                    LintEvent::NodeEnter(NodeEvent {
                        selector: NodeSelector::Function,
                        node: child,
                        bytes: source.as_bytes(),
                        line_offset: 0,
                    }),
                    &context,
                    &mut out,
                );
            }
        }
        out.into_iter().map(|diagnostic| diagnostic.rule).collect()
    }

    #[test]
    fn gates_function_naming_rules_by_test_scope() {
        let source = "\
fn process_issue_42(value: i32) -> bool {
    value > 0
}
";
        let prod_rules = run_function_checks(source, false);
        assert_eq!(
            prod_rules,
            vec!["naming/vague-function", "naming/boolean-predicate"]
        );
        let test_rules = run_function_checks(source, true);
        assert_eq!(test_rules, vec!["naming/ticket-test"]);
    }

    #[test]
    fn checks_predicate_word_boundaries_vague_verbs_and_banned_names() {
        assert!(is_predicate_name("isActive"));
        assert!(is_predicate_name("has_access"));
        assert!(is_predicate_name("validate"));
        assert!(!is_predicate_name("issue"));
        assert!(!is_predicate_name("fetchStatus"));

        assert!(is_vague_function_name("handleRequest"));
        assert!(is_vague_function_name("process_items"));
        assert!(!is_vague_function_name("parseHeader"));

        assert!(is_transition_name("legacy_token"));
        assert!(!is_transition_name("current_token"));

        assert!(is_banned_gof_suffix("AuthFactory"));
        assert!(!is_banned_gof_suffix("Analyzer"));

        assert!(is_ticket_test_name("test_issue_123"));
        assert!(is_ticket_test_name("testIssue42"));
        assert!(is_ticket_test_name("regression_pr_7"));
        assert!(!is_ticket_test_name("debug_42"));
        assert!(!is_ticket_test_name("issue_token"));
    }

    #[test]
    fn flags_abbreviations_single_letters_and_rust_closures() {
        let rs_source = "fn run(items: &[i32]) { let _ = items.iter().map(|diag| diag); let _ = items.iter().map(|a| a); let _ = items.iter().map(|mut c| c); let _ = items.iter().map(|&z| z); let _ = items.iter().map(|ref k| k); let _ = items.iter().map(|typed: A| typed); let _ = [(1, 2)].iter().map(|(x, _)| x); }\n";
        let rs_rules: Vec<(String, String)> =
            run_binding_checks(&RUST, "tests/sample.rs", rs_source, true)
                .into_iter()
                .map(|diagnostic| (diagnostic.rule, diagnostic.message))
                .collect();
        assert!(
            rs_rules.iter().any(
                |(rule, message)| rule == "naming/abbreviated-id" && message.contains("'diag'")
            ),
            "{rs_rules:?}"
        );
        for single in ["'a'", "'c'", "'x'", "'z'", "'k'"] {
            assert!(
                rs_rules
                    .iter()
                    .any(|(rule, message)| rule == "naming/single-letter-id"
                        && message.contains(single)),
                "missing {single}: {rs_rules:?}"
            );
        }
        assert!(!rs_rules.iter().any(|(_, message)| message.contains("'A'")));
    }

    #[test]
    fn exempts_tmp_path_only_in_tests_and_flags_abbreviations_in_tests() {
        let py_source = "def test_case(tmp_path):\n    cfg = tmp_path\n    return cfg\n";
        let py_test_hits = run_binding_checks(&PYTHON, "tests/test_case.py", py_source, true);
        let py_prod_hits = run_binding_checks(&PYTHON, "app.py", py_source, false);
        assert!(!py_test_hits
            .iter()
            .any(|diagnostic| diagnostic.message.contains("tmp_path")));
        assert!(py_test_hits
            .iter()
            .any(|diagnostic| diagnostic.rule == "naming/abbreviated-id"));
        assert!(py_prod_hits
            .iter()
            .any(|diagnostic| diagnostic.rule == "naming/transition-id"
                && diagnostic.message.contains("tmp_path")));
    }
}
