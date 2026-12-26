use globset::GlobSet;
use regex::Regex;

use crate::engine::{
    Diagnostic, FileTarget, FixedDiagnostic, LintEvent, NodeSelector, Rule, RuleContext,
    RuleDescriptor, Severity, Subscriptions,
};
use crate::parsers::markdown::TextSpan;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeTextSelector {
    Prose,
    Heading,
    InlineCode,
    Link,
    Comment,
}

impl NodeTextSelector {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "prose" => Some(Self::Prose),
            "heading" => Some(Self::Heading),
            "inline_code" => Some(Self::InlineCode),
            "link" => Some(Self::Link),
            "comment" => Some(Self::Comment),
            _ => None,
        }
    }
}

pub struct RegexFileRule {
    id: String,
    severity: Severity,
    message: String,
    files: Option<GlobSet>,
    pattern: Regex,
}

impl RegexFileRule {
    pub fn new(
        id: String,
        severity: Severity,
        message: String,
        files: Option<GlobSet>,
        pattern: Regex,
    ) -> Self {
        Self {
            id,
            severity,
            message,
            files,
            pattern,
        }
    }

    fn matches_key(&self, normalized_key: &str) -> bool {
        matches_optional_glob(&self.files, normalized_key)
    }

    fn find_matches(&self, content: &str) -> Vec<(usize, usize)> {
        let mut line_starts = vec![0usize];
        for (byte_index, byte) in content.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(byte_index + 1);
            }
        }
        let mut hits = Vec::new();
        for found in self.pattern.find_iter(content) {
            let line_index = line_starts
                .partition_point(|&start| start <= found.start())
                .saturating_sub(1);
            let line_start = line_starts[line_index];
            hits.push((line_index + 1, found.start() - line_start + 1));
        }
        hits
    }
}

impl Rule for RegexFileRule {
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
        self.severity != Severity::Off && self.matches_key(target.match_key)
    }

    fn is_enabled(&self, _context: &RuleContext<'_>) -> bool {
        self.severity != Severity::Off
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::File(file_event) = event else {
            return;
        };
        for (line, column) in self.find_matches(file_event.content) {
            context.emit_fixed(
                FixedDiagnostic {
                    line,
                    column,
                    rule_id: &self.id,
                    severity: self.severity,
                    message: &self.message,
                },
                out,
            );
        }
    }
}

const COMMENT_SELECTORS: &[NodeSelector] = &[NodeSelector::Comment];

pub struct NodeTextRuleSpec {
    pub id: String,
    pub severity: Severity,
    pub message: String,
    pub files: Option<GlobSet>,
    pub selector: NodeTextSelector,
    pub pattern: Regex,
}

pub struct NodeTextRule {
    id: String,
    severity: Severity,
    message: String,
    files: Option<GlobSet>,
    selector: NodeTextSelector,
    pattern: Regex,
}

impl NodeTextRule {
    pub fn new(spec: NodeTextRuleSpec) -> Self {
        Self {
            id: spec.id,
            severity: spec.severity,
            message: spec.message,
            files: spec.files,
            selector: spec.selector,
            pattern: spec.pattern,
        }
    }

    fn emit_comment_matches(
        &self,
        node_event: crate::engine::NodeEvent<'_>,
        context: &RuleContext<'_>,
        out: &mut Vec<Diagnostic>,
    ) {
        let Ok(text) = node_event.node.utf8_text(node_event.bytes) else {
            return;
        };
        let start = node_event.node.start_position();
        for found in self.pattern.find_iter(text) {
            let prefix = &text[..found.start()];
            let newline_count = prefix.bytes().filter(|&byte| byte == b'\n').count();
            let column = match prefix.rfind('\n') {
                Some(offset) => found.start() - offset,
                None => start.column + 1 + found.start(),
            };
            context.emit_fixed(
                FixedDiagnostic {
                    line: start.row + 1 + node_event.line_offset + newline_count,
                    column,
                    rule_id: &self.id,
                    severity: self.severity,
                    message: &self.message,
                },
                out,
            );
        }
    }

    fn emit_span_matches(
        &self,
        spans: &[TextSpan],
        context: &RuleContext<'_>,
        out: &mut Vec<Diagnostic>,
    ) {
        for span in spans {
            for found in self.pattern.find_iter(&span.text) {
                context.emit_fixed(
                    FixedDiagnostic {
                        line: span.line,
                        column: span.column + found.start(),
                        rule_id: &self.id,
                        severity: self.severity,
                        message: &self.message,
                    },
                    out,
                );
            }
        }
    }
}

impl Rule for NodeTextRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        &[]
    }

    fn subscriptions(&self) -> Subscriptions {
        if self.selector == NodeTextSelector::Comment {
            Subscriptions {
                node_enter: COMMENT_SELECTORS,
                ..Subscriptions::none()
            }
        } else {
            Subscriptions {
                document: true,
                ..Subscriptions::none()
            }
        }
    }

    fn matches_target(&self, target: &FileTarget<'_>) -> bool {
        if self.severity == Severity::Off || !matches_optional_glob(&self.files, target.match_key) {
            return false;
        }
        if self.selector == NodeTextSelector::Comment {
            target.builtin_enabled
        } else {
            target.is_markdown
        }
    }

    fn is_enabled(&self, _context: &RuleContext<'_>) -> bool {
        self.severity != Severity::Off
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        match event {
            LintEvent::Document(doc_event) => {
                let spans = match self.selector {
                    NodeTextSelector::Prose => &doc_event.document.prose_lines,
                    NodeTextSelector::Heading => &doc_event.document.headings,
                    NodeTextSelector::InlineCode => &doc_event.document.inline_code,
                    NodeTextSelector::Link => &doc_event.document.links,
                    NodeTextSelector::Comment => return,
                };
                self.emit_span_matches(spans, context, out);
            }
            LintEvent::NodeEnter(node_event)
                if self.selector == NodeTextSelector::Comment
                    && node_event.selector == NodeSelector::Comment =>
            {
                self.emit_comment_matches(node_event, context, out);
            }
            _ => {}
        }
    }
}

fn matches_optional_glob(files: &Option<GlobSet>, normalized_key: &str) -> bool {
    match files {
        Some(glob_set) => glob_set.is_match(normalized_key),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use crate::engine::{DocumentEvent, FileEvent, RuleCatalog, RuleOptions};
    use crate::parsers::markdown::parse_markdown;
    use crate::rules::custom_rule::{compile_custom_rules, CustomRuleSpec};

    use super::*;

    fn file_spec() -> CustomRuleSpec {
        CustomRuleSpec {
            id: "custom/tag".to_string(),
            match_kind: "file".to_string(),
            severity: Severity::Warn,
            message: "remove marker".to_string(),
            files: vec!["**/*.md".to_string()],
            pattern: Some(r"START[\s\S]*?END".to_string()),
            selector: None,
            languages: Vec::new(),
            query: None,
        }
    }

    #[test]
    fn filters_file_rule_and_reports_multiline_positions() {
        let rules = compile_custom_rules(vec![file_spec()]).unwrap();
        let rule = &rules[0];
        assert!(rule.matches_target(&FileTarget {
            match_key: "docs/note.md",
            builtin_enabled: false,
            is_markdown: true,
        }));
        assert!(!rule.matches_target(&FileTarget {
            match_key: "src/main.rs",
            builtin_enabled: true,
            is_markdown: false,
        }));

        let catalog = RuleCatalog::default();
        let options = RuleOptions::default();
        let rule_map = HashMap::new();
        let context = RuleContext::for_test(
            Path::new("docs/note.md"),
            None,
            &options,
            &rule_map,
            &catalog,
        );
        let mut out = Vec::new();
        rule.on_event(
            LintEvent::File(FileEvent {
                content: "header\n  START\nbody END\n",
            }),
            &context,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].line, 2);
        assert_eq!(out[0].column, 3);
        assert_eq!(out[0].rule, "custom/tag");
        assert_eq!(out[0].severity, Severity::Warn);
    }

    #[test]
    fn matches_node_text_selectors_across_markdown_spans() {
        let source = "\
# Avoid magic heading

> **Why it matters:** check `foo_bar` [doc](http://insecure.test).

```text
Why it matters inside fence
```
";
        let doc = parse_markdown(source);
        let catalog = RuleCatalog::default();
        let options = RuleOptions::default();
        let rule_map = HashMap::new();
        let context =
            RuleContext::for_test(Path::new("note.md"), None, &options, &rule_map, &catalog);
        let event = LintEvent::Document(DocumentEvent { document: &doc });
        let cases = [
            (
                "prose",
                r"(?i)^\s*(?:>\s*)?(?:#+|\*\*|[-*]\s+\*\*)?\s*why\s+it\s+matters\b",
                3,
            ),
            ("heading", "magic", 1),
            ("inline_code", "foo_bar", 3),
            ("link", "http://", 3),
        ];
        for (selector, pattern, expected_line) in cases {
            let compiled = compile_custom_rules(vec![CustomRuleSpec {
                id: format!("custom/{selector}"),
                match_kind: "node_text".to_string(),
                severity: Severity::Warn,
                message: "hit".to_string(),
                files: Vec::new(),
                pattern: Some(pattern.to_string()),
                selector: Some(selector.to_string()),
                languages: Vec::new(),
                query: None,
            }])
            .unwrap();
            let mut out = Vec::new();
            compiled[0].on_event(event, &context, &mut out);
            assert_eq!(out.len(), 1, "selector={selector} out={out:?}");
            assert_eq!(out[0].line, expected_line, "selector={selector}");
        }
    }
}
