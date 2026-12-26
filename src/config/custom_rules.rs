use std::io;

use globset::GlobSet;
use regex::Regex;
use serde::Deserialize;

use crate::file_discovery::compile_glob_set;

use super::Severity;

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
        compiled.push(CompiledCustomRule {
            id: spec.id,
            severity: spec.severity,
            message: spec.message,
            files,
            pattern,
        });
    }
    Ok(compiled)
}
