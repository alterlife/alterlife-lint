use std::path::Path;

use tree_sitter::Node;

use crate::config::{LintConfig, ResolvedFileConfig, Severity};
use crate::parsers::{Analyzer, ParserKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetScope {
    AnyFile,
    Parsers(&'static [ParserKind]),
}

impl TargetScope {
    pub fn matches_parser(self, parser: ParserKind) -> bool {
        match self {
            TargetScope::AnyFile => true,
            TargetScope::Parsers(parsers) => parsers.contains(&parser),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleMeta {
    pub rule_ids: &'static [&'static str],
    pub applies_to: TargetScope,
    pub skip_in_test_scope: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeSelector {
    Comment,
    Function,
    Block,
    BindingIdentifier,
    AnyNode,
}

#[derive(Debug, Clone, Copy)]
pub struct Subscriptions {
    pub file: bool,
    pub unit_exit: bool,
    pub node_enter: &'static [NodeSelector],
}

impl Subscriptions {
    pub const fn none() -> Self {
        Self {
            file: false,
            unit_exit: false,
            node_enter: &[],
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FileEvent<'a> {
    pub content: &'a str,
    pub path: &'a Path,
}

#[derive(Debug, Clone, Copy)]
pub struct UnitEvent<'a> {
    pub root: Node<'a>,
    pub code: &'a str,
    pub bytes: &'a [u8],
    pub line_offset: usize,
    pub comment_lines: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct NodeEvent<'a> {
    pub selector: NodeSelector,
    pub node: Node<'a>,
    pub bytes: &'a [u8],
    pub line_offset: usize,
}

#[derive(Debug, Clone, Copy)]
pub enum LintEvent<'a> {
    File(FileEvent<'a>),
    UnitExit(UnitEvent<'a>),
    NodeEnter(NodeEvent<'a>),
}

pub struct RuleContext<'a> {
    pub config: &'a LintConfig,
    pub file_config: &'a ResolvedFileConfig,
    pub path: &'a Path,
    pub parser: Option<ParserKind>,
    pub analyzer: Option<&'static dyn Analyzer>,
    pub in_tests: bool,
}

impl<'a> RuleContext<'a> {
    pub fn emit(
        &self,
        line: usize,
        column: usize,
        rule_id: &str,
        message: impl Into<String>,
        out: &mut Vec<super::Diagnostic>,
    ) {
        let severity = self.file_config.severity(rule_id);
        if severity == Severity::Off {
            return;
        }
        out.push(super::Diagnostic {
            path: self.path.to_string_lossy().into_owned(),
            line,
            column,
            rule: rule_id.to_string(),
            severity,
            message: message.into(),
        });
    }
}

pub trait Rule: Sync {
    fn meta(&self) -> RuleMeta;
    fn subscriptions(&self) -> Subscriptions;
    fn on_event(
        &self,
        event: LintEvent<'_>,
        context: &RuleContext<'_>,
        out: &mut Vec<super::Diagnostic>,
    );
}

pub struct RuleRegistry {
    rules: Vec<&'static dyn Rule>,
}

impl RuleRegistry {
    pub fn new(rules: Vec<&'static dyn Rule>) -> Self {
        Self { rules }
    }

    pub fn dispatch_file(
        &self,
        event: FileEvent<'_>,
        context: &RuleContext<'_>,
        out: &mut Vec<super::Diagnostic>,
    ) {
        for rule in &self.rules {
            if !rule.subscriptions().file || is_skipped(rule.meta(), context) {
                continue;
            }
            rule.on_event(LintEvent::File(event), context, out);
        }
    }

    pub fn dispatch_unit_exit(
        &self,
        event: UnitEvent<'_>,
        context: &RuleContext<'_>,
        out: &mut Vec<super::Diagnostic>,
    ) {
        for rule in &self.rules {
            if !rule.subscriptions().unit_exit || is_skipped(rule.meta(), context) {
                continue;
            }
            rule.on_event(LintEvent::UnitExit(event), context, out);
        }
    }

    pub fn dispatch_node_enter(
        &self,
        event: NodeEvent<'_>,
        context: &RuleContext<'_>,
        out: &mut Vec<super::Diagnostic>,
    ) {
        for rule in &self.rules {
            let subscriptions = rule.subscriptions();
            if !subscriptions.node_enter.contains(&event.selector)
                || is_skipped(rule.meta(), context)
            {
                continue;
            }
            rule.on_event(LintEvent::NodeEnter(event), context, out);
        }
    }
}

fn is_skipped(meta: RuleMeta, context: &RuleContext<'_>) -> bool {
    if meta.skip_in_test_scope && context.in_tests {
        return true;
    }
    if let Some(parser) = context.parser {
        if !meta.applies_to.matches_parser(parser) {
            return true;
        }
    } else if meta.applies_to != TargetScope::AnyFile {
        return true;
    }
    meta.rule_ids
        .iter()
        .all(|rule_id| context.file_config.severity(rule_id) == Severity::Off)
}
