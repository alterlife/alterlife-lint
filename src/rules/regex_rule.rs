use std::io;

use globset::GlobSet;
use regex::Regex;

use crate::engine::{
    CustomRuleDef, Diagnostic, FileTarget, FixedDiagnostic, LintEvent, Rule, RuleContext,
    RuleDescriptor, Severity, Subscriptions,
};
use crate::file_discovery::compile_glob_set;

pub struct RegexFileRule {
    id: String,
    severity: Severity,
    message: String,
    descriptor: [RuleDescriptor; 1],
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

pub fn compile_custom_rules(defs: Vec<CustomRuleDef>) -> io::Result<Vec<Box<dyn Rule>>> {
    let mut compiled: Vec<Box<dyn Rule>> = Vec::with_capacity(defs.len());
    for def in defs {
        if def.match_kind != "file" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Unsupported custom rule match '{}' for '{}'; expected 'file'",
                    def.match_kind, def.id
                ),
            ));
        }
        if def.id.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Custom rule id must not be empty",
            ));
        }
        let files = if def.files.is_empty() {
            None
        } else {
            Some(compile_glob_set(&def.files)?)
        };
        let pattern = Regex::new(&def.pattern).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid regex pattern in custom rule '{}': {error}", def.id),
            )
        })?;
        let descriptor = [RuleDescriptor::custom(def.id.clone(), def.severity)];
        compiled.push(Box::new(RegexFileRule {
            id: def.id,
            severity: def.severity,
            message: def.message,
            descriptor,
            files,
            pattern,
        }));
    }
    Ok(compiled)
}
