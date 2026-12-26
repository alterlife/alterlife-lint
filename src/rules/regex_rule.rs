use std::io;

use globset::GlobSet;
use regex::Regex;

use crate::engine::{
    Diagnostic, FileTarget, FixedDiagnostic, LintEvent, Rule, RuleContext, RuleDescriptor,
    Severity, Subscriptions,
};
use crate::file_discovery::compile_glob_set;

#[derive(Debug, Clone)]
pub struct RegexRuleSpec {
    pub id: String,
    pub match_kind: String,
    pub severity: Severity,
    pub message: String,
    pub files: Vec<String>,
    pub pattern: String,
}

pub struct RegexFileRule {
    id: String,
    severity: Severity,
    message: String,
    files: Option<GlobSet>,
    pattern: Regex,
}

impl RegexFileRule {
    fn matches_key(&self, normalized_key: &str) -> bool {
        match &self.files {
            Some(glob_set) => glob_set.is_match(normalized_key),
            None => true,
        }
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

pub fn compile_custom_rules(specs: Vec<RegexRuleSpec>) -> io::Result<Vec<Box<dyn Rule>>> {
    let mut compiled: Vec<Box<dyn Rule>> = Vec::with_capacity(specs.len());
    for spec in specs {
        if spec.match_kind != "file" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Unsupported custom rule match '{}' for '{}'; expected 'file'",
                    spec.match_kind, spec.id
                ),
            ));
        }
        if spec.id.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Custom rule id must not be empty",
            ));
        }
        let files = if spec.files.is_empty() {
            None
        } else {
            Some(compile_glob_set(&spec.files)?)
        };
        let pattern = Regex::new(&spec.pattern).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Invalid regex pattern in custom rule '{}': {error}",
                    spec.id
                ),
            )
        })?;
        compiled.push(Box::new(RegexFileRule {
            id: spec.id,
            severity: spec.severity,
            message: spec.message,
            files,
            pattern,
        }));
    }
    Ok(compiled)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use crate::engine::{FileEvent, RuleCatalog, RuleOptions};

    use super::*;

    fn base_spec() -> RegexRuleSpec {
        RegexRuleSpec {
            id: "custom/tag".to_string(),
            match_kind: "file".to_string(),
            severity: Severity::Warn,
            message: "remove marker".to_string(),
            files: vec!["**/*.md".to_string()],
            pattern: r"START[\s\S]*?END".to_string(),
        }
    }

    #[test]
    fn rejects_invalid_match_kind_empty_id_glob_and_regex() {
        let bad_match = RegexRuleSpec {
            match_kind: "ast_query".to_string(),
            ..base_spec()
        };
        assert!(compile_custom_rules(vec![bad_match]).is_err());

        let empty_id = RegexRuleSpec {
            id: "   ".to_string(),
            ..base_spec()
        };
        assert!(compile_custom_rules(vec![empty_id]).is_err());

        let bad_glob = RegexRuleSpec {
            files: vec!["[unclosed".to_string()],
            ..base_spec()
        };
        assert!(compile_custom_rules(vec![bad_glob]).is_err());

        let bad_regex = RegexRuleSpec {
            pattern: "(".to_string(),
            ..base_spec()
        };
        assert!(compile_custom_rules(vec![bad_regex]).is_err());
    }

    #[test]
    fn filters_by_glob_and_off_and_reports_multiline_positions() {
        let rules = compile_custom_rules(vec![base_spec()]).unwrap();
        let rule = &rules[0];
        assert!(rule.matches_target(&FileTarget {
            match_key: "docs/note.md",
            builtin_enabled: false,
        }));
        assert!(!rule.matches_target(&FileTarget {
            match_key: "src/main.rs",
            builtin_enabled: true,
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

        let off_rules = compile_custom_rules(vec![RegexRuleSpec {
            severity: Severity::Off,
            ..base_spec()
        }])
        .unwrap();
        assert!(!off_rules[0].matches_target(&FileTarget {
            match_key: "docs/note.md",
            builtin_enabled: false,
        }));
        assert!(!off_rules[0].is_enabled(&context));
    }
}
