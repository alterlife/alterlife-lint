use std::path::Path;

use crate::parsers::LintLanguage;

use super::catalog::RuleCatalog;
use super::rule::{Rule, RuleContext};
use super::types::{Diagnostic, FilePlan, FileTarget, LintEvent, NodeSelector};

pub struct RuleFrame<'a> {
    pub path: &'a Path,
    pub plan: &'a FilePlan,
    pub language: Option<&'static dyn LintLanguage>,
    pub in_tests: bool,
}

pub struct RuleRegistry {
    catalog: RuleCatalog,
    rules: Vec<Box<dyn Rule>>,
    file_rules: Vec<usize>,
    unit_enter_rules: Vec<usize>,
    unit_exit_rules: Vec<usize>,
    comment_rules: Vec<usize>,
    function_rules: Vec<usize>,
    binding_rules: Vec<usize>,
    any_node_rules: Vec<usize>,
}

impl RuleRegistry {
    pub fn new(
        catalog: RuleCatalog,
        builtin_rules: Vec<Box<dyn Rule>>,
        mut custom_rules: Vec<Box<dyn Rule>>,
    ) -> Self {
        let mut rules = builtin_rules;
        rules.append(&mut custom_rules);
        let mut registry = Self {
            catalog,
            rules: Vec::new(),
            file_rules: Vec::new(),
            unit_enter_rules: Vec::new(),
            unit_exit_rules: Vec::new(),
            comment_rules: Vec::new(),
            function_rules: Vec::new(),
            binding_rules: Vec::new(),
            any_node_rules: Vec::new(),
        };
        for (index, rule) in rules.iter().enumerate() {
            let subscriptions = rule.subscriptions();
            if subscriptions.file {
                registry.file_rules.push(index);
            }
            if subscriptions.unit_enter {
                registry.unit_enter_rules.push(index);
            }
            if subscriptions.unit_exit {
                registry.unit_exit_rules.push(index);
            }
            for selector in subscriptions.node_enter {
                match selector {
                    NodeSelector::Comment => registry.comment_rules.push(index),
                    NodeSelector::Function => registry.function_rules.push(index),
                    NodeSelector::BindingIdentifier => registry.binding_rules.push(index),
                    NodeSelector::AnyNode => registry.any_node_rules.push(index),
                }
            }
        }
        registry.rules = rules;
        registry
    }

    pub fn matches_file(&self, target: &FileTarget<'_>) -> bool {
        self.rules.iter().any(|rule| rule.matches_target(target))
    }

    pub fn dispatch(&self, event: LintEvent<'_>, frame: &RuleFrame<'_>, out: &mut Vec<Diagnostic>) {
        let indices = self.bucket_for(event);
        if indices.is_empty() {
            return;
        }
        let target = frame.plan.target();
        let context = RuleContext::new(frame, &self.catalog);
        for &index in indices {
            let rule = &self.rules[index];
            if !rule.matches_target(&target) || !rule.is_enabled(&context) {
                continue;
            }
            rule.on_event(event, &context, out);
        }
    }

    fn bucket_for(&self, event: LintEvent<'_>) -> &[usize] {
        match event {
            LintEvent::File(_) => &self.file_rules,
            LintEvent::UnitEnter(_) => &self.unit_enter_rules,
            LintEvent::UnitExit(_) => &self.unit_exit_rules,
            LintEvent::NodeEnter(node_event) => match node_event.selector {
                NodeSelector::Comment => &self.comment_rules,
                NodeSelector::Function => &self.function_rules,
                NodeSelector::BindingIdentifier => &self.binding_rules,
                NodeSelector::AnyNode => &self.any_node_rules,
            },
        }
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

    struct BuiltinTestRule {
        descriptors: Vec<RuleDescriptor>,
    }

    impl Rule for BuiltinTestRule {
        fn descriptors(&self) -> &[RuleDescriptor] {
            &self.descriptors
        }

        fn subscriptions(&self) -> Subscriptions {
            Subscriptions {
                file: true,
                ..Subscriptions::none()
            }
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
            for descriptor in &self.descriptors {
                context.emit(1, 1, descriptor.id.as_ref(), "hit", out);
                context.emit_review(2, 1, descriptor.id.as_ref(), "review hit", out);
            }
            assert!(!context.is_active("r/unregistered"));
            context.emit(3, 1, "r/unregistered", "unregistered hit", out);
            context.emit_review(4, 1, "r/unregistered", "unregistered review hit", out);
        }
    }

    struct CustomTestRule {
        id: &'static str,
        suffix: &'static str,
    }

    impl Rule for CustomTestRule {
        fn descriptors(&self) -> &[RuleDescriptor] {
            &[]
        }

        fn subscriptions(&self) -> Subscriptions {
            Subscriptions {
                file: true,
                ..Subscriptions::none()
            }
        }

        fn matches_target(&self, target: &FileTarget<'_>) -> bool {
            target.match_key.ends_with(self.suffix)
        }

        fn is_enabled(&self, _context: &RuleContext<'_>) -> bool {
            true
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
            context.emit_fixed(
                FixedDiagnostic {
                    line: 1,
                    column: 1,
                    rule_id: self.id,
                    severity: Severity::Warn,
                    message: "custom hit",
                },
                out,
            );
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
            Box::new(BuiltinTestRule {
                descriptors: vec![shared.clone()],
            }),
            Box::new(BuiltinTestRule {
                descriptors: vec![shared],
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
            Box::new(BuiltinTestRule {
                descriptors: vec![RuleDescriptor::builtin(
                    "hygiene/dup",
                    Severity::Error,
                    Severity::Warn,
                    TestScope::Enforced,
                )],
            }),
            Box::new(BuiltinTestRule {
                descriptors: vec![RuleDescriptor::builtin(
                    "hygiene/dup",
                    Severity::Error,
                    Severity::Error,
                    TestScope::Enforced,
                )],
            }),
        ];
        let _ = RuleCatalog::from_rules(&rules);
    }

    fn scope_registry() -> (RuleRegistry, HashMap<String, Severity>) {
        let builtin: Vec<Box<dyn Rule>> = vec![Box::new(BuiltinTestRule {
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
        })];
        let catalog = RuleCatalog::from_rules(&builtin);
        let custom: Vec<Box<dyn Rule>> = vec![Box::new(CustomTestRule {
            id: "custom/hit",
            suffix: ".custom",
        })];
        let mut rules_map = catalog.default_rules(Profile::Strict);
        rules_map.insert("r/off".to_string(), Severity::Off);
        rules_map.insert("r/unregistered".to_string(), Severity::Error);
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
            language: None,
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
    fn gates_test_scopes_off_severity_and_unregistered_rules() {
        let (registry, rules_map) = scope_registry();
        let plan = FilePlan {
            match_key: "test.rs".to_string(),
            rules: rules_map.clone(),
            parser_override: None,
            builtin_enabled: true,
            in_tests: true,
            options: RuleOptions::default(),
        };
        let test_frame = RuleFrame {
            path: Path::new("test.rs"),
            plan: &plan,
            language: None,
            in_tests: true,
        };
        let mut test_out = Vec::new();
        registry.dispatch(
            LintEvent::File(FileEvent { content: "x" }),
            &test_frame,
            &mut test_out,
        );
        let test_pairs: Vec<(&str, Severity)> = test_out
            .iter()
            .map(|diagnostic| (diagnostic.rule.as_str(), diagnostic.severity))
            .collect();
        assert_eq!(
            test_pairs,
            vec![
                ("r/enforced", Severity::Error),
                ("r/enforced", Severity::Review),
                ("r/only", Severity::Error),
                ("r/only", Severity::Review),
            ]
        );

        let prod_plan = FilePlan {
            in_tests: false,
            rules: rules_map,
            ..plan
        };
        let prod_frame = RuleFrame {
            path: Path::new("lib.rs"),
            plan: &prod_plan,
            language: None,
            in_tests: false,
        };
        let mut prod_out = Vec::new();
        registry.dispatch(
            LintEvent::File(FileEvent { content: "x" }),
            &prod_frame,
            &mut prod_out,
        );
        let prod_pairs: Vec<(&str, Severity)> = prod_out
            .iter()
            .map(|diagnostic| (diagnostic.rule.as_str(), diagnostic.severity))
            .collect();
        assert_eq!(
            prod_pairs,
            vec![
                ("r/enforced", Severity::Error),
                ("r/enforced", Severity::Review),
                ("r/skipped", Severity::Error),
                ("r/skipped", Severity::Review),
            ]
        );
    }
}
