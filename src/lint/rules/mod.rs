pub mod code_hygiene;
pub mod complexity_limits;
pub mod identifier_naming;
pub mod rust_safety;
pub mod text_encoding;
pub mod unused_code;

use crate::lint::rule_registry::{
    LintEvent, NodeSelector, Rule, RuleContext, RuleMeta, RuleRegistry, Subscriptions, TargetScope,
};
use crate::lint::{AstContext, Diagnostic, LintSession, SourcePos};

const COMMENT_NODES: &[NodeSelector] = &[NodeSelector::Comment];
const FUNCTION_NODES: &[NodeSelector] = &[NodeSelector::Function];
const BLOCK_NODES: &[NodeSelector] = &[NodeSelector::Block];
const BINDING_NODES: &[NodeSelector] = &[NodeSelector::BindingIdentifier];
const ANY_NODE: &[NodeSelector] = &[NodeSelector::AnyNode];

pub fn build_default_registry() -> RuleRegistry {
    RuleRegistry::new(vec![
        &text_encoding::ASCII_RULE,
        &text_encoding::MAX_FILE_LINES_RULE,
        &rust_safety::NO_UNSAFE_RULE,
        &rust_safety::NO_UNWRAP_RULE,
        &COMMENT_HYGIENE_RULE,
        &NODE_HYGIENE_RULE,
        &COMMENT_RATIO_RULE,
        &FUNCTION_LIMITS_RULE,
        &FUNCTION_NAMING_RULE,
        &BINDING_NAMING_RULE,
        &UNREACHABLE_CODE_RULE,
        &UNUSED_LOCAL_RULE,
        &FILE_UNUSED_RULE,
    ])
}

static COMMENT_HYGIENE_RULE: CommentHygieneRule = CommentHygieneRule;
static NODE_HYGIENE_RULE: NodeHygieneRule = NodeHygieneRule;
static COMMENT_RATIO_RULE: CommentRatioRule = CommentRatioRule;
static FUNCTION_LIMITS_RULE: FunctionLimitsRule = FunctionLimitsRule;
static FUNCTION_NAMING_RULE: FunctionNamingRule = FunctionNamingRule;
static BINDING_NAMING_RULE: BindingNamingRule = BindingNamingRule;
static UNREACHABLE_CODE_RULE: UnreachableCodeRule = UnreachableCodeRule;
static UNUSED_LOCAL_RULE: UnusedLocalRule = UnusedLocalRule;
static FILE_UNUSED_RULE: FileUnusedRule = FileUnusedRule;

const COMMENT_HYGIENE_IDS: &[&str] = &[
    "hygiene/no-todo",
    "hygiene/section-divider",
    "hygiene/no-commented-code",
    "hygiene/no-suppression",
    "hygiene/no-narration-comment",
];
const NODE_HYGIENE_IDS: &[&str] = &[
    "hygiene/no-suppression",
    "hygiene/no-swallowed-error",
    "hygiene/no-debug-print",
    "hygiene/no-else-after-return",
    "hygiene/no-redundant-boolean",
];
const COMMENT_RATIO_IDS: &[&str] = &["hygiene/max-comment-ratio"];
const FUNCTION_LIMIT_IDS: &[&str] = &[
    "complexity/max-function-lines",
    "complexity/max-statements",
    "complexity/max-cyclomatic",
    "complexity/max-cognitive",
    "complexity/max-nesting",
    "complexity/max-params",
    "complexity/max-returns",
    "complexity/max-chain-depth",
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
const UNREACHABLE_CODE_IDS: &[&str] = &["hygiene/unreachable-code"];
const UNUSED_LOCAL_IDS: &[&str] = &["hygiene/unused-local"];
const FILE_UNUSED_IDS: &[&str] = &["hygiene/unused-import", "hygiene/unused-private-fn"];

struct CommentHygieneRule;
impl Rule for CommentHygieneRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: COMMENT_HYGIENE_IDS,
            applies_to: TargetScope::AnyFile,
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

struct NodeHygieneRule;
impl Rule for NodeHygieneRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: NODE_HYGIENE_IDS,
            applies_to: TargetScope::AnyFile,
            skip_in_test_scope: false,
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
        if !context.in_tests {
            if analyzer.is_suppressed_attr(node_event.node, node_event.bytes) {
                session.emit(
                    position,
                    "hygiene/no-suppression",
                    "Lint suppression attribute is disallowed outside tests",
                );
            }
            if let Some(message) = analyzer.check_swallowed_error(node_event.node, node_event.bytes)
            {
                session.emit(position, "hygiene/no-swallowed-error", message);
            }
        }
        code_hygiene::check_terse_patterns(node_event.node, &ast_context, position, &mut session);
        out.extend(session.diagnostics);
    }
}

struct CommentRatioRule;
impl Rule for CommentRatioRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: COMMENT_RATIO_IDS,
            applies_to: TargetScope::AnyFile,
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
        let mut session =
            LintSession::with_resolved(context.config, context.path, context.file_config);
        code_hygiene::check_comment_ratio(
            unit_event.code,
            unit_event.comment_lines,
            unit_event.line_offset,
            &mut session,
        );
        out.extend(session.diagnostics);
    }
}

struct FunctionLimitsRule;
impl Rule for FunctionLimitsRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: FUNCTION_LIMIT_IDS,
            applies_to: TargetScope::AnyFile,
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
            applies_to: TargetScope::AnyFile,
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
            applies_to: TargetScope::AnyFile,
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

struct UnreachableCodeRule;
impl Rule for UnreachableCodeRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: UNREACHABLE_CODE_IDS,
            applies_to: TargetScope::AnyFile,
            skip_in_test_scope: false,
        }
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            node_enter: BLOCK_NODES,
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
        unused_code::check_unreachable_in_block(node_event.node, &ast_context, &mut session);
        out.extend(session.diagnostics);
    }
}

struct UnusedLocalRule;
impl Rule for UnusedLocalRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: UNUSED_LOCAL_IDS,
            applies_to: TargetScope::AnyFile,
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
        unused_code::check_unused_locals(node_event.node, &ast_context, &mut session);
        out.extend(session.diagnostics);
    }
}

struct FileUnusedRule;
impl Rule for FileUnusedRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: FILE_UNUSED_IDS,
            applies_to: TargetScope::AnyFile,
            skip_in_test_scope: false,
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
        unused_code::check_file_unused(unit_event.root, &ast_context, &mut session);
        out.extend(session.diagnostics);
    }
}
