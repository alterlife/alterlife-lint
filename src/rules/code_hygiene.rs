use tree_sitter::Node;

use crate::engine::{
    Diagnostic, LintEvent, NodeEvent, NodeSelector, Rule, RuleContext, RuleDescriptor, Severity,
    Subscriptions, TestScope,
};

const SYNTAX_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "hygiene/syntax",
    Severity::Error,
    Severity::Error,
    TestScope::Enforced,
)];

const NO_SUPPRESSION_DESCRIPTOR: RuleDescriptor = RuleDescriptor::builtin(
    "hygiene/no-suppression",
    Severity::Error,
    Severity::Error,
    TestScope::Skipped,
);

const COMMENT_HYGIENE_DESCRIPTORS: &[RuleDescriptor] = &[
    RuleDescriptor::builtin(
        "hygiene/no-todo",
        Severity::Error,
        Severity::Error,
        TestScope::Enforced,
    ),
    RuleDescriptor::builtin(
        "hygiene/no-commented-code",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
    NO_SUPPRESSION_DESCRIPTOR,
    RuleDescriptor::builtin(
        "hygiene/no-narration-comment",
        Severity::Error,
        Severity::Warn,
        TestScope::Enforced,
    ),
];

const SUPPRESSION_ATTR_DESCRIPTORS: &[RuleDescriptor] = &[NO_SUPPRESSION_DESCRIPTOR];

const COMMENT_NODES: &[NodeSelector] = &[NodeSelector::Comment];
const ANY_NODE: &[NodeSelector] = &[NodeSelector::AnyNode];

pub struct SyntaxRule;

impl Rule for SyntaxRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        SYNTAX_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            unit_enter: true,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::UnitEnter(unit_event) = event else {
            return;
        };
        if !unit_event.root.has_error() {
            return;
        }
        if let Some(error_node) = find_first_error(unit_event.root) {
            context.emit(
                error_node.start_position().row + 1 + unit_event.line_offset,
                error_node.start_position().column + 1,
                "hygiene/syntax",
                "Syntax parse error",
                out,
            );
        }
    }
}

fn find_first_error(node: Node<'_>) -> Option<Node<'_>> {
    if node.is_error() || node.is_missing() {
        return Some(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.has_error() {
            if let Some(found) = find_first_error(child) {
                return Some(found);
            }
        }
    }
    None
}

pub struct SuppressionAttrRule;

impl Rule for SuppressionAttrRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        SUPPRESSION_ATTR_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            node_enter: ANY_NODE,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::NodeEnter(node_event) = event else {
            return;
        };
        let Some(language) = context.language else {
            return;
        };
        if language.is_suppressed_attr(node_event.node, node_event.bytes) {
            context.emit(
                node_event.node.start_position().row + 1 + node_event.line_offset,
                node_event.node.start_position().column + 1,
                "hygiene/no-suppression",
                "Lint suppression attribute is disallowed outside tests",
                out,
            );
        }
    }
}

pub struct CommentHygieneRule;

impl Rule for CommentHygieneRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        COMMENT_HYGIENE_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            node_enter: COMMENT_NODES,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::NodeEnter(node_event) = event else {
            return;
        };
        check_comment(node_event, context, out);
    }
}

fn check_comment(node_event: NodeEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
    let Ok(text) = node_event.node.utf8_text(node_event.bytes) else {
        return;
    };
    let line = node_event.node.start_position().row + 1 + node_event.line_offset;
    let column = node_event.node.start_position().column + 1;
    check_comment_markers(text, line, column, context, out);
    if is_suppression_comment(text) {
        context.emit(
            line,
            column,
            "hygiene/no-suppression",
            "Lint or type suppression comment is disallowed outside tests",
            out,
        );
    }
    if is_narration_comment(text) {
        context.emit(
            line,
            column,
            "hygiene/no-narration-comment",
            "Comment narrates process steps or diff history",
            out,
        );
    }
}

fn check_comment_markers(
    text: &str,
    line: usize,
    column: usize,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let upper = text.to_ascii_uppercase();
    if contains_marker_word(&upper, "TODO") || contains_marker_word(&upper, "FIXME") {
        context.emit(
            line,
            column,
            "hygiene/no-todo",
            "TODO/FIXME comment left in source",
            out,
        );
    }
    if looks_like_commented_code(text) {
        context.emit(
            line,
            column,
            "hygiene/no-commented-code",
            "Commented-out code should be deleted",
            out,
        );
    }
}

fn contains_marker_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(offset, _)| {
        let before_ok = offset == 0 || !text.as_bytes()[offset - 1].is_ascii_alphanumeric();
        let after_offset = offset + word.len();
        let after_ok =
            after_offset >= text.len() || !text.as_bytes()[after_offset].is_ascii_alphanumeric();
        before_ok && after_ok
    })
}

fn looks_like_commented_code(raw: &str) -> bool {
    let inner = raw.trim_start_matches(['/', '#', '*', ' ']).trim();
    if inner.is_empty() || inner.starts_with("http://") || inner.starts_with("https://") {
        return false;
    }
    let code_prefixes = [
        "fn ", "pub fn ", "def ", "const ", "let ", "import ", "export ", "return ", "if (",
        "for (",
    ];
    if code_prefixes
        .iter()
        .any(|keyword| inner.starts_with(keyword))
    {
        return true;
    }
    let has_block_tail = matches!(inner.chars().last(), Some(';') | Some('{'));
    inner == "}" || (has_block_tail && inner.contains('('))
}

fn is_suppression_comment(raw: &str) -> bool {
    if is_doc_comment(raw) {
        return false;
    }
    let body = raw.trim_start_matches(['/', '#', '*', ' ']).trim();
    let lower = body.to_ascii_lowercase();
    let ts_or_eslint = [
        "@ts-ignore",
        "@ts-expect-error",
        "@ts-nocheck",
        "eslint-disable",
    ]
    .iter()
    .any(|marker| lower.starts_with(marker));
    ts_or_eslint
        || has_directive_prefix(&lower, "noqa")
        || has_directive_prefix(&lower, "type: ignore")
}

fn has_directive_prefix(lower: &str, directive: &str) -> bool {
    lower
        .strip_prefix(directive)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '[', ' ', '\t']))
}

fn is_doc_comment(raw: &str) -> bool {
    raw.starts_with("///")
        || raw.starts_with("//!")
        || raw.starts_with("/**")
        || raw.starts_with("/*!")
}

fn is_narration_comment(raw: &str) -> bool {
    if is_doc_comment(raw) {
        return false;
    }
    let inner = raw.trim_start_matches(['/', '#', '*', ' ']).trim();
    let lower = inner.to_ascii_lowercase();
    if is_numbered_step_prefix(&lower) {
        return true;
    }
    [
        "changed to ",
        "changed from ",
        "renamed from ",
        "renamed to ",
        "switched from ",
        "switched to ",
        "migrated from ",
        "migrated to ",
        "fix for ",
        "fixes #",
        "per review",
    ]
    .iter()
    .any(|phrase| contains_phrase_with_boundary(&lower, phrase))
}

fn contains_phrase_with_boundary(text: &str, phrase: &str) -> bool {
    let mut search_from = 0;
    while let Some(relative_index) = text[search_from..].find(phrase) {
        let start = search_from + relative_index;
        let has_boundary = start == 0 || !text.as_bytes()[start - 1].is_ascii_alphanumeric();
        if has_boundary {
            return true;
        }
        search_from = start + 1;
    }
    false
}

fn is_numbered_step_prefix(lower: &str) -> bool {
    lower.strip_prefix("step ").is_some_and(|rest| {
        rest.chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::engine::{Profile, RuleCatalog, RuleOptions, UnitEvent};
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;
    use crate::parsers::rust::RUST;

    use super::*;

    fn test_catalog() -> RuleCatalog {
        let builtin: Vec<Box<dyn Rule>> = vec![
            Box::new(SyntaxRule),
            Box::new(CommentHygieneRule),
            Box::new(SuppressionAttrRule),
        ];
        RuleCatalog::from_rules(&builtin)
    }

    #[test]
    fn flags_commented_code_and_skips_urls() {
        assert!(looks_like_commented_code("// fn dead_code() {}"));
        assert!(looks_like_commented_code("# def dead():"));
        assert!(!looks_like_commented_code("// https://example.com/a(b);"));
    }

    #[test]
    fn checks_comment_suppressions_narration_and_test_exemptions() {
        let source = "\
# noqa: F401
# type: ignore[misc]
# Step 1: fetch batch
# changed to batch API
# First byte is a version tag
# Key used to sign webhook payloads
# explains why eslint-disable is banned
";
        let tree = parse_source(&PYTHON, source).unwrap();
        let catalog = test_catalog();
        let rules = catalog.default_rules(Profile::Strict);
        let options = RuleOptions::default();
        let prod_context = RuleContext::for_test(
            Path::new("app.py"),
            Some(&PYTHON),
            &options,
            &rules,
            &catalog,
        );
        let test_context = RuleContext::for_test(
            Path::new("tests/test_app.py"),
            Some(&PYTHON),
            &options,
            &rules,
            &catalog,
        )
        .with_tests(true);
        let mut prod_out = Vec::new();
        let mut test_out = Vec::new();
        let mut cursor = tree.root_node().walk();
        for child in tree.root_node().children(&mut cursor) {
            if child.kind() == "comment" {
                let event = LintEvent::NodeEnter(NodeEvent {
                    selector: NodeSelector::Comment,
                    node: child,
                    bytes: source.as_bytes(),
                    line_offset: 0,
                });
                CommentHygieneRule.on_event(event, &prod_context, &mut prod_out);
                CommentHygieneRule.on_event(event, &test_context, &mut test_out);
            }
        }
        let prod_rules: Vec<(&str, usize)> = prod_out
            .iter()
            .map(|diagnostic| (diagnostic.rule.as_str(), diagnostic.line))
            .collect();
        assert_eq!(
            prod_rules,
            vec![
                ("hygiene/no-suppression", 1),
                ("hygiene/no-suppression", 2),
                ("hygiene/no-narration-comment", 3),
                ("hygiene/no-narration-comment", 4),
            ]
        );
        assert!(!test_out
            .iter()
            .any(|diagnostic| diagnostic.rule == "hygiene/no-suppression"));
    }

    #[test]
    fn emits_syntax_error_via_unit_enter() {
        let source = "fn broken( {\n";
        let tree = parse_source(&RUST, source).unwrap();
        let catalog = test_catalog();
        let rules = catalog.default_rules(Profile::Strict);
        let options = RuleOptions::default();
        let context =
            RuleContext::for_test(Path::new("bad.rs"), Some(&RUST), &options, &rules, &catalog);
        let mut out = Vec::new();
        SyntaxRule.on_event(
            LintEvent::UnitEnter(UnitEvent {
                kind: crate::parsers::ParserKind::Rust,
                root: tree.root_node(),
                bytes: source.as_bytes(),
                line_offset: 0,
            }),
            &context,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rule, "hygiene/syntax");
        assert_eq!(out[0].severity, Severity::Error);
    }

    #[test]
    fn respects_narration_word_boundaries() {
        assert!(!is_narration_comment("// prefix for relative paths"));
        assert!(!is_narration_comment("// unchanged to avoid churn"));
        assert!(!is_narration_comment("// proper review required"));
    }
}
