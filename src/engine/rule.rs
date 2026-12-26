use std::collections::HashMap;
use std::path::Path;

use crate::parsers::LintLanguage;
use crate::reference_graph::ReferenceGraph;

use super::catalog::RuleCatalog;
use super::registry::RuleFrame;
use super::types::{
    Diagnostic, FileTarget, LintEvent, RuleDescriptor, RuleOptions, Severity, Subscriptions,
    WorkspaceIndex, WorkspaceRequirement,
};

pub struct FixedDiagnostic<'a> {
    pub line: usize,
    pub column: usize,
    pub rule_id: &'a str,
    pub severity: Severity,
    pub message: &'a str,
}

struct DiagnosticSite<'a> {
    line: usize,
    column: usize,
    rule_id: &'a str,
    severity: Severity,
    message: String,
}

pub struct RuleContext<'a> {
    pub path: &'a Path,
    pub language: Option<&'static dyn LintLanguage>,
    pub in_tests: bool,
    pub options: &'a RuleOptions,
    rules: &'a HashMap<String, Severity>,
    catalog: &'a RuleCatalog,
    workspace: Option<&'a dyn WorkspaceIndex>,
}

impl<'a> RuleContext<'a> {
    pub(super) fn new(frame: &'a RuleFrame<'a>, catalog: &'a RuleCatalog) -> Self {
        Self {
            path: frame.path,
            language: frame.language,
            in_tests: frame.in_tests,
            options: &frame.plan.options,
            rules: &frame.plan.rules,
            catalog,
            workspace: frame.workspace,
        }
    }

    pub fn workspace_root(&self) -> Option<&Path> {
        self.workspace.map(WorkspaceIndex::root)
    }

    pub fn is_tracked_file(&self, relative_path: &Path) -> Option<bool> {
        self.workspace
            .and_then(|workspace| workspace.has_tracked_file(relative_path))
    }

    pub fn reference_graph(&self) -> Option<&ReferenceGraph> {
        self.workspace.and_then(WorkspaceIndex::reference_graph)
    }

    pub fn is_active(&self, rule_id: &str) -> bool {
        self.active_severity(rule_id).is_some()
    }

    pub fn emit(
        &self,
        line: usize,
        column: usize,
        rule_id: &str,
        message: impl Into<String>,
        out: &mut Vec<Diagnostic>,
    ) {
        if let Some(severity) = self.active_severity(rule_id) {
            self.push_diagnostic(
                DiagnosticSite {
                    line,
                    column,
                    rule_id,
                    severity,
                    message: message.into(),
                },
                out,
            );
        }
    }

    pub fn emit_review(
        &self,
        line: usize,
        column: usize,
        rule_id: &str,
        message: impl Into<String>,
        out: &mut Vec<Diagnostic>,
    ) {
        if self.active_severity(rule_id).is_some() {
            self.push_diagnostic(
                DiagnosticSite {
                    line,
                    column,
                    rule_id,
                    severity: Severity::Review,
                    message: message.into(),
                },
                out,
            );
        }
    }

    pub fn emit_fixed(&self, diagnostic: FixedDiagnostic<'_>, out: &mut Vec<Diagnostic>) {
        if diagnostic.severity != Severity::Off {
            self.push_diagnostic(
                DiagnosticSite {
                    line: diagnostic.line,
                    column: diagnostic.column,
                    rule_id: diagnostic.rule_id,
                    severity: diagnostic.severity,
                    message: diagnostic.message.to_string(),
                },
                out,
            );
        }
    }

    fn severity(&self, rule_id: &str) -> Severity {
        self.rules.get(rule_id).copied().unwrap_or(Severity::Off)
    }

    fn active_severity(&self, rule_id: &str) -> Option<Severity> {
        let scope = self.catalog.test_scope(rule_id)?;
        if !scope.allows(self.in_tests) {
            return None;
        }
        let severity = self.severity(rule_id);
        (severity != Severity::Off).then_some(severity)
    }

    fn push_diagnostic(&self, site: DiagnosticSite<'_>, out: &mut Vec<Diagnostic>) {
        out.push(Diagnostic {
            path: self.path.to_string_lossy().into_owned(),
            line: site.line,
            column: site.column,
            rule: site.rule_id.to_string(),
            severity: site.severity,
            message: site.message,
        });
    }

    #[cfg(test)]
    pub fn for_test(
        path: &'a Path,
        language: Option<&'static dyn LintLanguage>,
        options: &'a RuleOptions,
        rules: &'a HashMap<String, Severity>,
        catalog: &'a RuleCatalog,
    ) -> Self {
        Self {
            path,
            language,
            in_tests: false,
            options,
            rules,
            catalog,
            workspace: None,
        }
    }

    #[cfg(test)]
    pub fn with_tests(mut self, in_tests: bool) -> Self {
        self.in_tests = in_tests;
        self
    }

    #[cfg(test)]
    pub fn with_workspace(mut self, workspace: &'a dyn WorkspaceIndex) -> Self {
        self.workspace = Some(workspace);
        self
    }
}

pub trait Rule: Sync {
    fn descriptors(&self) -> &[RuleDescriptor];
    fn subscriptions(&self) -> Subscriptions;

    fn matches_target(&self, target: &FileTarget<'_>) -> bool {
        target.builtin_enabled
    }

    fn workspace_requirement(&self) -> WorkspaceRequirement {
        WorkspaceRequirement::None
    }

    fn is_enabled(&self, context: &RuleContext<'_>) -> bool {
        self.descriptors().iter().any(|descriptor| {
            descriptor.test_scope.allows(context.in_tests)
                && context.severity(descriptor.id.as_ref()) != Severity::Off
        })
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>);
}
