use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    pub max_file_lines: usize,
    pub max_function_lines: usize,
    pub max_statements: usize,
    pub max_complexity: usize,
    pub max_cognitive_complexity: usize,
    pub max_nesting: usize,
    pub max_params: usize,
    pub max_returns: usize,
    pub max_chain_depth: usize,
    pub max_comment_pct: usize,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_file_lines: 500,
            max_function_lines: 75,
            max_statements: 30,
            max_complexity: 10,
            max_cognitive_complexity: 15,
            max_nesting: 3,
            max_params: 5,
            max_returns: 4,
            max_chain_depth: 5,
            max_comment_pct: 15,
        }
    }
}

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
    max_returns: Option<usize>,
    max_chain_depth: Option<usize>,
    max_comment_pct: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NamingConfig {
    pub allow_identifiers: Vec<String>,
    pub allow_functions: Vec<String>,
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
    target.max_returns = incoming.max_returns.unwrap_or(target.max_returns);
    target.max_chain_depth = incoming.max_chain_depth.unwrap_or(target.max_chain_depth);
    target.max_comment_pct = incoming.max_comment_pct.unwrap_or(target.max_comment_pct);
}

pub fn merge_naming_config(target: &mut NamingConfig, incoming: NamingConfig) {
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
