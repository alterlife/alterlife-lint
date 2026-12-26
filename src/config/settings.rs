use serde::Deserialize;

use crate::engine::{LimitsConfig, NamingConfig};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PartialLimitsConfig {
    max_file_lines: Option<usize>,
    max_function_lines: Option<usize>,
    max_statements: Option<usize>,
    max_complexity: Option<usize>,
    max_cognitive_complexity: Option<usize>,
    max_nesting: Option<usize>,
    max_params: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RawNamingConfig {
    allow_identifiers: Vec<String>,
    allow_functions: Vec<String>,
}

pub fn merge_limits_config(target: &mut LimitsConfig, incoming: PartialLimitsConfig) {
    target.max_file_lines = incoming.max_file_lines.unwrap_or(target.max_file_lines);
    target.max_function_lines = incoming
        .max_function_lines
        .unwrap_or(target.max_function_lines);
    target.max_statements = incoming.max_statements.unwrap_or(target.max_statements);
    target.max_complexity = incoming.max_complexity.unwrap_or(target.max_complexity);
    target.max_cognitive_complexity = incoming
        .max_cognitive_complexity
        .unwrap_or(target.max_cognitive_complexity);
    target.max_nesting = incoming.max_nesting.unwrap_or(target.max_nesting);
    target.max_params = incoming.max_params.unwrap_or(target.max_params);
}

pub fn merge_naming_config(target: &mut NamingConfig, incoming: RawNamingConfig) {
    for identifier in incoming.allow_identifiers {
        if !target.allow_identifiers.contains(&identifier) {
            target.allow_identifiers.push(identifier);
        }
    }
    for function_name in incoming.allow_functions {
        if !target.allow_functions.contains(&function_name) {
            target.allow_functions.push(function_name);
        }
    }
}
