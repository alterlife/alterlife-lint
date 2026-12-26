use crate::engine::{
    Diagnostic, FileTarget, LintEvent, Rule, RuleContext, RuleDescriptor, Severity, Subscriptions,
    TestScope,
};

const FRONTMATTER_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "markdown/require-frontmatter",
    Severity::Off,
    Severity::Off,
    TestScope::Enforced,
)];

pub struct RequireFrontmatterRule;

impl Rule for RequireFrontmatterRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        FRONTMATTER_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            document: true,
            ..Subscriptions::none()
        }
    }

    fn matches_target(&self, target: &FileTarget<'_>) -> bool {
        target.is_markdown
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::Document(document_event) = event else {
            return;
        };
        let keys = &context.options.markdown.frontmatter_keys;
        if keys.is_empty() {
            return;
        }
        let Some(frontmatter) = &document_event.document.frontmatter else {
            context.emit(
                1,
                1,
                "markdown/require-frontmatter",
                "Missing YAML frontmatter block",
                out,
            );
            return;
        };
        if !frontmatter.closed {
            context.emit(
                frontmatter.start_line,
                1,
                "markdown/require-frontmatter",
                "Unclosed YAML frontmatter block",
                out,
            );
            return;
        }
        for key in keys {
            if !has_top_level_key(&frontmatter.raw, key) {
                context.emit(
                    frontmatter.start_line,
                    1,
                    "markdown/require-frontmatter",
                    format!("Missing required frontmatter key '{key}'"),
                    out,
                );
            }
        }
    }
}

fn has_top_level_key(raw: &str, key: &str) -> bool {
    raw.lines().any(|line| {
        let Some(after_key) = line.trim_end().strip_prefix(key) else {
            return false;
        };
        let Some(after_colon) = after_key.strip_prefix(':') else {
            return false;
        };
        after_colon.is_empty() || after_colon.starts_with([' ', '\t'])
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use crate::engine::{DocumentEvent, RuleCatalog, RuleOptions};
    use crate::parsers::markdown::parse_markdown;

    use super::*;

    fn run_rule(source: &str, keys: &[&str]) -> Vec<Diagnostic> {
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(RequireFrontmatterRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let mut rule_map = HashMap::new();
        rule_map.insert("markdown/require-frontmatter".to_string(), Severity::Error);
        let mut options = RuleOptions::default();
        options.markdown.frontmatter_keys = keys.iter().map(|key| (*key).to_string()).collect();
        let context =
            RuleContext::for_test(Path::new("SKILL.md"), None, &options, &rule_map, &catalog);
        let document = parse_markdown(source);
        let mut out = Vec::new();
        RequireFrontmatterRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );
        out
    }

    #[test]
    fn validates_missing_unclosed_and_key_presence() {
        assert!(run_rule("# Plain\n", &[]).is_empty());
        assert!(run_rule("# Plain\n", &["name"])[0]
            .message
            .contains("Missing YAML frontmatter"));
        assert!(run_rule("---\nname: skill\n", &["name"])[0]
            .message
            .contains("Unclosed YAML frontmatter"));
        let missing = run_rule("---\nname: skill\n---\n\nBody\n", &["name", "description"]);
        assert_eq!(missing.len(), 1);
        assert!(missing[0].message.contains("description"));
        assert!(run_rule(
            "---\nname: skill\ndescription: ok\n---\n",
            &["name", "description"]
        )
        .is_empty());
        let nested = run_rule("---\n  name: indented\n---\n", &["name"]);
        assert_eq!(nested.len(), 1);
        assert!(run_rule("---\nname:\ttabbed\n---\n", &["name"]).is_empty());
    }
}
