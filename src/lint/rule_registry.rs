use std::collections::HashMap;
use std::path::Path;

use crate::parsers::Analyzer;

pub use super::types::{
    Diagnostic, DispatchScope, FileEvent, FilePolicy, FileSettings, FileTarget, LimitsConfig,
    LintEvent, NamingConfig, NodeEvent, NodeSelector, Profile, RuleDescriptor, RuleOptions,
    Severity, Subscriptions, TestScope, UnitEvent,
};

#[derive(Debug, Clone, Default)]
pub struct RuleCatalog {
    by_id: HashMap<String, RuleDescriptor>,
}

impl RuleCatalog {
    pub fn from_rules(rules: &[Box<dyn Rule>]) -> Self {
        let mut by_id: HashMap<String, RuleDescriptor> = HashMap::new();
        for rule in rules {
            for descriptor in rule.descriptors() {
                if let Some(existing) = by_id.get(descriptor.id.as_ref()) {
                    assert_eq!(
                        existing, descriptor,
                        "Conflicting rule descriptor for '{}'",
                        descriptor.id
                    );
                    continue;
                }
                by_id.insert(descriptor.id.to_string(), descriptor.clone());
            }
        }
        Self { by_id }
    }

    pub fn contains(&self, rule_id: &str) -> bool {
        self.by_id.contains_key(rule_id)
    }

    pub fn default_rules(&self, profile: Profile) -> HashMap<String, Severity> {
        self.by_id
            .iter()
            .map(|(rule_id, descriptor)| (rule_id.clone(), descriptor.default_severity(profile)))
            .collect()
    }

    pub fn test_scope(&self, rule_id: &str) -> Option<TestScope> {
        self.by_id
            .get(rule_id)
            .map(|descriptor| descriptor.test_scope)
    }
}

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
    pub analyzer: Option<&'static dyn Analyzer>,
    pub in_tests: bool,
    pub options: &'a RuleOptions,
    rules: &'a HashMap<String, Severity>,
    catalog: &'a RuleCatalog,
}

impl<'a> RuleContext<'a> {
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
        if let Some(scope) = self.catalog.test_scope(rule_id) {
            if !scope.allows(self.in_tests) {
                return None;
            }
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
        analyzer: Option<&'static dyn Analyzer>,
        options: &'a RuleOptions,
        rules: &'a HashMap<String, Severity>,
        catalog: &'a RuleCatalog,
    ) -> Self {
        Self {
            path,
            analyzer,
            in_tests: false,
            options,
            rules,
            catalog,
        }
    }

    #[cfg(test)]
    pub fn with_tests(mut self, in_tests: bool) -> Self {
        self.in_tests = in_tests;
        self
    }
}

pub trait Rule: Sync {
    fn descriptors(&self) -> &[RuleDescriptor];
    fn subscriptions(&self) -> Subscriptions;

    fn matches_target(&self, target: &FileTarget<'_>) -> bool {
        target.builtin_enabled
    }

    fn is_enabled(&self, context: &RuleContext<'_>) -> bool {
        self.descriptors().iter().any(|descriptor| {
            descriptor.test_scope.allows(context.in_tests)
                && context.severity(descriptor.id.as_ref()) != Severity::Off
        })
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>);
}

pub struct RuleRegistry {
    catalog: RuleCatalog,
    rules: Vec<Box<dyn Rule>>,
}

impl RuleRegistry {
    pub fn new(
        catalog: RuleCatalog,
        mut builtin_rules: Vec<Box<dyn Rule>>,
        mut custom_rules: Vec<Box<dyn Rule>>,
    ) -> Self {
        builtin_rules.append(&mut custom_rules);
        Self {
            catalog,
            rules: builtin_rules,
        }
    }

    pub fn matches_file(&self, target: &FileTarget<'_>) -> bool {
        self.rules.iter().any(|rule| rule.matches_target(target))
    }

    pub fn dispatch_file(
        &self,
        event: FileEvent<'_>,
        scope: &DispatchScope<'_>,
        out: &mut Vec<Diagnostic>,
    ) {
        let context = self.context_for(scope);
        for rule in &self.rules {
            if !rule.subscriptions().file
                || !rule.matches_target(&scope.target)
                || !rule.is_enabled(&context)
            {
                continue;
            }
            rule.on_event(LintEvent::File(event), &context, out);
        }
    }

    pub fn dispatch_unit_exit(
        &self,
        event: UnitEvent<'_>,
        scope: &DispatchScope<'_>,
        out: &mut Vec<Diagnostic>,
    ) {
        let context = self.context_for(scope);
        for rule in &self.rules {
            if !rule.subscriptions().unit_exit
                || !rule.matches_target(&scope.target)
                || !rule.is_enabled(&context)
            {
                continue;
            }
            rule.on_event(LintEvent::UnitExit(event), &context, out);
        }
    }

    pub fn dispatch_node_enter(
        &self,
        event: NodeEvent<'_>,
        scope: &DispatchScope<'_>,
        out: &mut Vec<Diagnostic>,
    ) {
        let context = self.context_for(scope);
        for rule in &self.rules {
            if !rule.subscriptions().node_enter.contains(&event.selector)
                || !rule.matches_target(&scope.target)
                || !rule.is_enabled(&context)
            {
                continue;
            }
            rule.on_event(LintEvent::NodeEnter(event), &context, out);
        }
    }

    fn context_for<'a>(&'a self, scope: &'a DispatchScope<'a>) -> RuleContext<'a> {
        RuleContext {
            path: scope.path,
            analyzer: scope.analyzer,
            in_tests: scope.in_tests,
            options: &scope.settings.options,
            rules: &scope.settings.rules,
            catalog: &self.catalog,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestRule {
        descriptors: Vec<RuleDescriptor>,
        custom_only: bool,
    }

    impl Rule for TestRule {
        fn descriptors(&self) -> &[RuleDescriptor] {
            &self.descriptors
        }

        fn subscriptions(&self) -> Subscriptions {
            Subscriptions {
                file: true,
                ..Subscriptions::none()
            }
        }

        fn matches_target(&self, target: &FileTarget<'_>) -> bool {
            if self.custom_only {
                target.match_key.ends_with(".custom")
            } else {
                target.builtin_enabled
            }
        }

        fn is_enabled(&self, context: &RuleContext<'_>) -> bool {
            self.custom_only
                || self.descriptors.iter().any(|descriptor| {
                    descriptor.test_scope.allows(context.in_tests)
                        && context.severity(descriptor.id.as_ref()) != Severity::Off
                })
        }

        fn on_event(
            &self,
            event: LintEvent<'_>,
            context: &RuleContext<'_>,
            out: &mut Vec<Diagnostic>,
        ) {
            if !matches!(event, LintEvent::File(_)) {
                return;
            }
            if self.custom_only {
                context.emit_fixed(
                    FixedDiagnostic {
                        line: 1,
                        column: 1,
                        rule_id: "custom/hit",
                        severity: Severity::Warn,
                        message: "custom hit",
                    },
                    out,
                );
                return;
            }
            for descriptor in &self.descriptors {
                context.emit(1, 1, descriptor.id.as_ref(), "hit", out);
                context.emit_review(2, 1, descriptor.id.as_ref(), "review hit", out);
            }
        }
    }

    #[test]
    fn deduplicates_identical_descriptors_and_builds_profile_defaults() {
        let shared = RuleDescriptor::builtin(
            "hygiene/dup",
            Severity::Error,
            Severity::Warn,
            TestScope::Skipped,
        );
        let rules: Vec<Box<dyn Rule>> = vec![
            Box::new(TestRule {
                descriptors: vec![shared.clone()],
                custom_only: false,
            }),
            Box::new(TestRule {
                descriptors: vec![shared],
                custom_only: false,
            }),
        ];
        let catalog = RuleCatalog::from_rules(&rules);
        assert!(catalog.contains("hygiene/dup"));
        assert_eq!(
            catalog.default_rules(Profile::Strict).get("hygiene/dup"),
            Some(&Severity::Error)
        );
        assert_eq!(
            catalog.default_rules(Profile::Standard).get("hygiene/dup"),
            Some(&Severity::Warn)
        );
        assert_eq!(catalog.test_scope("hygiene/dup"), Some(TestScope::Skipped));
    }

    #[test]
    #[should_panic(expected = "Conflicting rule descriptor")]
    fn panics_on_conflicting_descriptors() {
        let rules: Vec<Box<dyn Rule>> = vec![
            Box::new(TestRule {
                descriptors: vec![RuleDescriptor::builtin(
                    "hygiene/dup",
                    Severity::Error,
                    Severity::Warn,
                    TestScope::Enforced,
                )],
                custom_only: false,
            }),
            Box::new(TestRule {
                descriptors: vec![RuleDescriptor::builtin(
                    "hygiene/dup",
                    Severity::Error,
                    Severity::Error,
                    TestScope::Enforced,
                )],
                custom_only: false,
            }),
        ];
        let _ = RuleCatalog::from_rules(&rules);
    }

    fn scope_registry() -> (RuleRegistry, HashMap<String, Severity>) {
        let builtin: Vec<Box<dyn Rule>> = vec![Box::new(TestRule {
            descriptors: vec![
                RuleDescriptor::builtin(
                    "r/enforced",
                    Severity::Error,
                    Severity::Warn,
                    TestScope::Enforced,
                ),
                RuleDescriptor::builtin(
                    "r/skipped",
                    Severity::Error,
                    Severity::Warn,
                    TestScope::Skipped,
                ),
                RuleDescriptor::builtin("r/only", Severity::Error, Severity::Warn, TestScope::Only),
                RuleDescriptor::builtin(
                    "r/off",
                    Severity::Error,
                    Severity::Warn,
                    TestScope::Enforced,
                ),
            ],
            custom_only: false,
        })];
        let catalog = RuleCatalog::from_rules(&builtin);
        let custom: Vec<Box<dyn Rule>> = vec![Box::new(TestRule {
            descriptors: vec![RuleDescriptor::custom(
                "custom/hit".to_string(),
                Severity::Warn,
            )],
            custom_only: true,
        })];
        let mut rules_map = catalog.default_rules(Profile::Strict);
        rules_map.insert("r/off".to_string(), Severity::Off);
        (RuleRegistry::new(catalog, builtin, custom), rules_map)
    }

    #[test]
    fn runs_custom_rules_without_enabling_builtins() {
        let (registry, rules_map) = scope_registry();
        let target = FileTarget {
            match_key: "notes.custom",
            builtin_enabled: false,
        };
        assert!(registry.matches_file(&target));
        let settings = FileSettings {
            match_key: "notes.custom".to_string(),
            rules: rules_map,
            parser_override: None,
            builtin_enabled: false,
            in_tests: true,
            options: RuleOptions::default(),
        };
        let scope = DispatchScope {
            path: Path::new("notes.custom"),
            settings: &settings,
            target,
            analyzer: None,
            in_tests: true,
        };
        let mut out = Vec::new();
        registry.dispatch_file(FileEvent { content: "x" }, &scope, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rule, "custom/hit");
    }

    #[test]
    fn gates_test_scopes_and_off_severity() {
        let (registry, rules_map) = scope_registry();
        let target = FileTarget {
            match_key: "test.rs",
            builtin_enabled: true,
        };
        let settings = FileSettings {
            match_key: "test.rs".to_string(),
            rules: rules_map,
            parser_override: None,
            builtin_enabled: true,
            in_tests: true,
            options: RuleOptions::default(),
        };
        let scope = DispatchScope {
            path: Path::new("test.rs"),
            settings: &settings,
            target,
            analyzer: None,
            in_tests: true,
        };
        let mut out = Vec::new();
        registry.dispatch_file(FileEvent { content: "x" }, &scope, &mut out);
        let pairs: Vec<(&str, Severity)> = out
            .iter()
            .map(|diagnostic| (diagnostic.rule.as_str(), diagnostic.severity))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("r/enforced", Severity::Error),
                ("r/enforced", Severity::Review),
                ("r/only", Severity::Error),
                ("r/only", Severity::Review),
            ]
        );
    }
}
