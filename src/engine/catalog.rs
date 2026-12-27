use std::collections::HashMap;

use super::rule::Rule;
use super::types::{Profile, RuleDescriptor, Severity, TestScope};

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

    pub fn rule_ids(&self) -> impl Iterator<Item = &str> {
        self.by_id.keys().map(String::as_str)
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
