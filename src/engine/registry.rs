use std::path::Path;

use crate::parsers::Analyzer;

use super::catalog::RuleCatalog;
use super::rule::{Rule, RuleContext};
use super::types::{Diagnostic, FilePlan, FileTarget, LintEvent};

pub struct RuleFrame<'a> {
    pub path: &'a Path,
    pub plan: &'a FilePlan,
    pub analyzer: Option<&'static dyn Analyzer>,
    pub in_tests: bool,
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

    pub fn dispatch(&self, event: LintEvent<'_>, frame: &RuleFrame<'_>, out: &mut Vec<Diagnostic>) {
        let target = frame.plan.target();
        let context = RuleContext::new(frame, &self.catalog);
        for rule in &self.rules {
            if !is_subscribed(rule.as_ref(), event)
                || !rule.matches_target(&target)
                || !rule.is_enabled(&context)
            {
                continue;
            }
            rule.on_event(event, &context, out);
        }
    }
}

fn is_subscribed(rule: &dyn Rule, event: LintEvent<'_>) -> bool {
    let subscriptions = rule.subscriptions();
    match event {
        LintEvent::File(_) => subscriptions.file,
        LintEvent::UnitExit(_) => subscriptions.unit_exit,
        LintEvent::NodeEnter(node_event) => subscriptions.node_enter.contains(&node_event.selector),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::engine::rule::FixedDiagnostic;
    use crate::engine::types::{
        FileEvent, Profile, RuleDescriptor, RuleOptions, Severity, Subscriptions, TestScope,
    };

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
        let plan = FilePlan {
            match_key: "notes.custom".to_string(),
            rules: rules_map,
            parser_override: None,
            builtin_enabled: false,
            in_tests: true,
            options: RuleOptions::default(),
        };
        assert!(registry.matches_file(&plan.target()));
        let frame = RuleFrame {
            path: Path::new("notes.custom"),
            plan: &plan,
            analyzer: None,
            in_tests: true,
        };
        let mut out = Vec::new();
        registry.dispatch(
            LintEvent::File(FileEvent { content: "x" }),
            &frame,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rule, "custom/hit");
    }

    #[test]
    fn gates_test_scopes_and_off_severity() {
        let (registry, rules_map) = scope_registry();
        let plan = FilePlan {
            match_key: "test.rs".to_string(),
            rules: rules_map,
            parser_override: None,
            builtin_enabled: true,
            in_tests: true,
            options: RuleOptions::default(),
        };
        let frame = RuleFrame {
            path: Path::new("test.rs"),
            plan: &plan,
            analyzer: None,
            in_tests: true,
        };
        let mut out = Vec::new();
        registry.dispatch(
            LintEvent::File(FileEvent { content: "x" }),
            &frame,
            &mut out,
        );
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
