pub mod code_hygiene;
pub mod complexity_limits;
pub mod identifier_naming;
mod naming_terms;
pub mod text_encoding;
pub mod unused_code;

use crate::lint::rule_registry::{
    LintEvent, NodeSelector, Rule, RuleContext, RuleMeta, RuleRegistry, Subscriptions,
};
use crate::lint::{AstContext, Diagnostic, LintSession, SourcePos};

const COMMENT_NODES: &[NodeSelector] = &[NodeSelector::Comment];
const FUNCTION_NODES: &[NodeSelector] = &[NodeSelector::Function];
const BINDING_NODES: &[NodeSelector] = &[NodeSelector::BindingIdentifier];
const ANY_NODE: &[NodeSelector] = &[NodeSelector::AnyNode];

pub fn build_default_registry() -> RuleRegistry {
    RuleRegistry::new(vec![
        &text_encoding::ASCII_RULE,
        &text_encoding::MAX_FILE_LINES_RULE,
        &COMMENT_HYGIENE_RULE,
        &SUPPRESSION_ATTR_RULE,
        &FUNCTION_LIMITS_RULE,
        &FUNCTION_NAMING_RULE,
        &BINDING_NAMING_RULE,
        &UNUSED_PRIVATE_FN_RULE,
    ])
}

static COMMENT_HYGIENE_RULE: CommentHygieneRule = CommentHygieneRule;
static SUPPRESSION_ATTR_RULE: SuppressionAttrRule = SuppressionAttrRule;
static FUNCTION_LIMITS_RULE: FunctionLimitsRule = FunctionLimitsRule;
static FUNCTION_NAMING_RULE: FunctionNamingRule = FunctionNamingRule;
static BINDING_NAMING_RULE: BindingNamingRule = BindingNamingRule;
static UNUSED_PRIVATE_FN_RULE: UnusedPrivateFnRule = UnusedPrivateFnRule;

const COMMENT_HYGIENE_IDS: &[&str] = &[
    "hygiene/no-todo",
    "hygiene/no-commented-code",
    "hygiene/no-suppression",
    "hygiene/no-narration-comment",
];
const SUPPRESSION_ATTR_IDS: &[&str] = &["hygiene/no-suppression"];
const FUNCTION_LIMIT_IDS: &[&str] = &[
    "complexity/max-function-lines",
    "complexity/max-statements",
    "complexity/max-cyclomatic",
    "complexity/max-cognitive",
    "complexity/max-nesting",
    "complexity/max-params",
];
const FUNCTION_NAMING_IDS: &[&str] = &[
    "naming/vague-function",
    "naming/boolean-predicate",
    "naming/ticket-test",
];
const BINDING_NAMING_IDS: &[&str] = &[
    "naming/transition-id",
    "naming/gof-pattern",
    "naming/vague-id",
    "naming/abbreviated-id",
    "naming/single-letter-id",
];
const UNUSED_PRIVATE_FN_IDS: &[&str] = &["hygiene/unused-private-fn"];

struct CommentHygieneRule;
impl Rule for CommentHygieneRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: COMMENT_HYGIENE_IDS,
            skip_in_test_scope: false,
        }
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
        let Some(analyzer) = context.analyzer else {
            return;
        };
        let ast_context = AstContext {
            analyzer,
            bytes: node_event.bytes,
            line_offset: node_event.line_offset,
            in_tests: context.in_tests,
        };
        let position = SourcePos {
            line: node_event.node.start_position().row + 1 + node_event.line_offset,
            column: node_event.node.start_position().column + 1,
        };
        let mut session =
            LintSession::with_resolved(context.config, context.path, context.file_config);
        code_hygiene::check_comment(node_event.node, &ast_context, position, &mut session);
        out.extend(session.diagnostics);
    }
}

struct SuppressionAttrRule;
impl Rule for SuppressionAttrRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: SUPPRESSION_ATTR_IDS,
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
        if analyzer.is_suppressed_attr(node_event.node, node_event.bytes) {
            let line = node_event.node.start_position().row + 1 + node_event.line_offset;
            let column = node_event.node.start_position().column + 1;
            context.emit(
                line,
                column,
                "hygiene/no-suppression",
                "Lint suppression attribute is disallowed outside tests",
                out,
            );
        }
    }
}

struct FunctionLimitsRule;
impl Rule for FunctionLimitsRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: FUNCTION_LIMIT_IDS,
            skip_in_test_scope: false,
        }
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
        let Some(analyzer) = context.analyzer else {
            return;
        };
        let ast_context = AstContext {
            analyzer,
            bytes: node_event.bytes,
            line_offset: node_event.line_offset,
            in_tests: context.in_tests,
        };
        let position = SourcePos {
            line: node_event.node.start_position().row + 1 + node_event.line_offset,
            column: node_event.node.start_position().column + 1,
        };
        let mut session =
            LintSession::with_resolved(context.config, context.path, context.file_config);
        complexity_limits::check_function_limits(
            node_event.node,
            &ast_context,
            position,
            &mut session,
        );
        out.extend(session.diagnostics);
    }
}

struct FunctionNamingRule;
impl Rule for FunctionNamingRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: FUNCTION_NAMING_IDS,
            skip_in_test_scope: false,
        }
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
        let Some(analyzer) = context.analyzer else {
            return;
        };
        let ast_context = AstContext {
            analyzer,
            bytes: node_event.bytes,
            line_offset: node_event.line_offset,
            in_tests: context.in_tests,
        };
        let mut session =
            LintSession::with_resolved(context.config, context.path, context.file_config);
        identifier_naming::check_function_name(node_event.node, &ast_context, &mut session);
        out.extend(session.diagnostics);
    }
}

struct BindingNamingRule;
impl Rule for BindingNamingRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: BINDING_NAMING_IDS,
            skip_in_test_scope: false,
        }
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
        let Some(analyzer) = context.analyzer else {
            return;
        };
        let ast_context = AstContext {
            analyzer,
            bytes: node_event.bytes,
            line_offset: node_event.line_offset,
            in_tests: context.in_tests,
        };
        let position = SourcePos {
            line: node_event.node.start_position().row + 1 + node_event.line_offset,
            column: node_event.node.start_position().column + 1,
        };
        let mut session =
            LintSession::with_resolved(context.config, context.path, context.file_config);
        identifier_naming::check_binding_identifier(
            node_event.node,
            &ast_context,
            position,
            &mut session,
        );
        out.extend(session.diagnostics);
    }
}

struct UnusedPrivateFnRule;
impl Rule for UnusedPrivateFnRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: UNUSED_PRIVATE_FN_IDS,
            skip_in_test_scope: true,
        }
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            unit_exit: true,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::UnitExit(unit_event) = event else {
            return;
        };
        let Some(analyzer) = context.analyzer else {
            return;
        };
        let ast_context = AstContext {
            analyzer,
            bytes: unit_event.bytes,
            line_offset: unit_event.line_offset,
            in_tests: context.in_tests,
        };
        let mut session =
            LintSession::with_resolved(context.config, context.path, context.file_config);
        unused_code::check_unused_private_fns(unit_event.root, &ast_context, &mut session);
        out.extend(session.diagnostics);
    }
}
