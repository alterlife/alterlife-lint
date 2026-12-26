use std::io;

use globset::GlobSet;
use regex::Regex;
use serde::Deserialize;

use crate::file_discovery::compile_glob_set;
use crate::lint::rule_registry::{
    Diagnostic, FileTarget, FixedDiagnostic, LintEvent, Rule, RuleContext, RuleDescriptor,
    Severity, Subscriptions,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomRuleSpec {
    pub id: String,
    #[serde(rename = "match")]
    pub match_kind: String,
    pub severity: Severity,
    pub message: String,
    #[serde(default)]
    pub files: Vec<String>,
    pub pattern: String,
}

#[derive(Debug, Clone)]
pub struct CompiledCustomRule {
    pub id: String,
    pub severity: Severity,
    pub message: String,
    descriptor: [RuleDescriptor; 1],
    files: Option<GlobSet>,
    pattern: Regex,
}

impl CompiledCustomRule {
    pub fn matches_key(&self, normalized_key: &str) -> bool {
        match &self.files {
            Some(glob_set) => glob_set.is_match(normalized_key),
            None => true,
        }
    }

    pub fn find_matches(&self, content: &str) -> Vec<(usize, usize)> {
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

impl Rule for CompiledCustomRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        &self.descriptor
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

pub fn compile_custom_rules(specs: Vec<CustomRuleSpec>) -> io::Result<Vec<CompiledCustomRule>> {
    let mut compiled = Vec::with_capacity(specs.len());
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
        let descriptor = [RuleDescriptor::custom(spec.id.clone(), spec.severity)];
        compiled.push(CompiledCustomRule {
            id: spec.id,
            severity: spec.severity,
            message: spec.message,
            descriptor,
            files,
            pattern,
        });
    }
    Ok(compiled)
}
