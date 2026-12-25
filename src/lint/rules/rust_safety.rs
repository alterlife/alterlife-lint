use crate::lint::rule_registry::{
    LintEvent, NodeSelector, Rule, RuleContext, RuleMeta, Subscriptions, TargetScope,
};
use crate::lint::Diagnostic;
use crate::parsers::{ParserKind, SafetyKind};

const RUST_ONLY: &[ParserKind] = &[ParserKind::Rust];
const ANY_NODE: &[NodeSelector] = &[NodeSelector::AnyNode];
const NO_UNSAFE_IDS: &[&str] = &["rust/no-unsafe"];
const NO_UNWRAP_IDS: &[&str] = &["rust/no-unwrap"];

pub static NO_UNSAFE_RULE: RustSafetyRule = RustSafetyRule {
    rule_ids: NO_UNSAFE_IDS,
    target_kind: SafetyKind::Unsafe,
};

pub static NO_UNWRAP_RULE: RustSafetyRule = RustSafetyRule {
    rule_ids: NO_UNWRAP_IDS,
    target_kind: SafetyKind::Unwrap,
};

pub struct RustSafetyRule {
    rule_ids: &'static [&'static str],
    target_kind: SafetyKind,
}

impl Rule for RustSafetyRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: self.rule_ids,
            applies_to: TargetScope::Parsers(RUST_ONLY),
            skip_in_test_scope: true,
        }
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
        let Some(analyzer) = context.analyzer else {
            return;
        };
        let Some(finding) = analyzer.check_safety(node_event.node, node_event.bytes) else {
            return;
        };
        if finding.kind == self.target_kind {
            let line = node_event.node.start_position().row + 1 + node_event.line_offset;
            let column = node_event.node.start_position().column + 1;
            context.emit(line, column, self.rule_ids[0], finding.message, out);
        }
    }
}
