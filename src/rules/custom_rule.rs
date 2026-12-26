use std::io;

use globset::GlobSet;
use regex::Regex;

use crate::engine::{Rule, Severity};
use crate::file_discovery::compile_glob_set;
use crate::parsers::{parser_kind_from_name, ParserKind};

use super::ast_query_rule::AstQueryRule;
use super::pattern_rules::{NodeTextRule, NodeTextSelector, RegexFileRule};

pub struct CustomRuleMeta {
    pub id: String,
    pub severity: Severity,
    pub message: String,
    pub files: Option<GlobSet>,
}

#[derive(Debug, Clone)]
pub struct CustomRuleSpec {
    pub id: String,
    pub match_kind: String,
    pub severity: Severity,
    pub message: String,
    pub files: Vec<String>,
    pub pattern: Option<String>,
    pub selector: Option<String>,
    pub languages: Vec<String>,
    pub query: Option<String>,
}

pub fn compile_custom_rules(specs: Vec<CustomRuleSpec>) -> io::Result<Vec<Box<dyn Rule>>> {
    let mut compiled: Vec<Box<dyn Rule>> = Vec::with_capacity(specs.len());
    for spec in specs {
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
        let rule: Box<dyn Rule> = match spec.match_kind.as_str() {
            "file" => compile_file_rule(spec, files)?,
            "node_text" => compile_node_text_rule(spec, files)?,
            "ast_query" => compile_ast_query_rule(spec, files)?,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Unsupported custom rule match '{other}' for '{}'; expected 'file', 'node_text', or 'ast_query'",
                        spec.id
                    ),
                ));
            }
        };
        compiled.push(rule);
    }
    Ok(compiled)
}

fn compile_file_rule(spec: CustomRuleSpec, files: Option<GlobSet>) -> io::Result<Box<dyn Rule>> {
    reject_field(&spec.id, "file", "selector", spec.selector.is_some())?;
    reject_field(&spec.id, "file", "languages", !spec.languages.is_empty())?;
    reject_field(&spec.id, "file", "query", spec.query.is_some())?;
    let pattern = compile_required_regex(&spec.id, spec.pattern)?;
    Ok(Box::new(RegexFileRule::new(
        CustomRuleMeta {
            id: spec.id,
            severity: spec.severity,
            message: spec.message,
            files,
        },
        pattern,
    )))
}

fn compile_node_text_rule(
    spec: CustomRuleSpec,
    files: Option<GlobSet>,
) -> io::Result<Box<dyn Rule>> {
    reject_field(
        &spec.id,
        "node_text",
        "languages",
        !spec.languages.is_empty(),
    )?;
    reject_field(&spec.id, "node_text", "query", spec.query.is_some())?;
    let selector_name = spec.selector.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Custom rule '{}' with match='node_text' requires 'selector'",
                spec.id
            ),
        )
    })?;
    let selector = NodeTextSelector::parse(&selector_name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Invalid selector '{selector_name}' in custom rule '{}'; expected 'prose', 'heading', 'inline_code', 'link', or 'comment'",
                spec.id
            ),
        )
    })?;
    let pattern = compile_required_regex(&spec.id, spec.pattern)?;
    Ok(Box::new(NodeTextRule::new(
        CustomRuleMeta {
            id: spec.id,
            severity: spec.severity,
            message: spec.message,
            files,
        },
        selector,
        pattern,
    )))
}

fn compile_ast_query_rule(
    spec: CustomRuleSpec,
    files: Option<GlobSet>,
) -> io::Result<Box<dyn Rule>> {
    reject_field(&spec.id, "ast_query", "pattern", spec.pattern.is_some())?;
    reject_field(&spec.id, "ast_query", "selector", spec.selector.is_some())?;
    if spec.languages.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Custom rule '{}' with match='ast_query' requires non-empty 'languages'",
                spec.id
            ),
        ));
    }
    let query = spec.query.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Custom rule '{}' with match='ast_query' requires 'query'",
                spec.id
            ),
        )
    })?;
    let mut parsed_languages: Vec<ParserKind> = Vec::with_capacity(spec.languages.len());
    for name in &spec.languages {
        let kind = parser_kind_from_name(name).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Unknown language '{name}' in custom rule '{}'", spec.id),
            )
        })?;
        parsed_languages.push(kind);
    }
    Ok(Box::new(AstQueryRule::compile(
        CustomRuleMeta {
            id: spec.id,
            severity: spec.severity,
            message: spec.message,
            files,
        },
        &parsed_languages,
        &query,
    )?))
}

fn compile_required_regex(id: &str, raw_pattern: Option<String>) -> io::Result<Regex> {
    let source = raw_pattern.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Custom rule '{id}' requires 'pattern'"),
        )
    })?;
    Regex::new(&source).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid regex pattern in custom rule '{id}': {error}"),
        )
    })
}

fn reject_field(id: &str, match_kind: &str, field: &str, present: bool) -> io::Result<()> {
    if present {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Field '{field}' is not allowed for match='{match_kind}' in custom rule '{id}'"
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_spec(match_kind: &str) -> CustomRuleSpec {
        CustomRuleSpec {
            id: "custom/test".to_string(),
            match_kind: match_kind.to_string(),
            severity: Severity::Error,
            message: "message".to_string(),
            files: Vec::new(),
            pattern: None,
            selector: None,
            languages: Vec::new(),
            query: None,
        }
    }

    #[test]
    fn validates_required_and_disallowed_fields_per_match_kind() {
        assert!(compile_custom_rules(vec![empty_spec("bogus")]).is_err());
        assert!(compile_custom_rules(vec![CustomRuleSpec {
            id: "  ".to_string(),
            pattern: Some("x".to_string()),
            ..empty_spec("file")
        }])
        .is_err());
        assert!(compile_custom_rules(vec![CustomRuleSpec {
            pattern: Some("x".to_string()),
            selector: Some("prose".to_string()),
            ..empty_spec("file")
        }])
        .is_err());
        assert!(compile_custom_rules(vec![CustomRuleSpec {
            pattern: Some("x".to_string()),
            selector: Some("invalid".to_string()),
            ..empty_spec("node_text")
        }])
        .is_err());
        assert!(compile_custom_rules(vec![CustomRuleSpec {
            pattern: Some("x".to_string()),
            ..empty_spec("ast_query")
        }])
        .is_err());
        assert!(compile_custom_rules(vec![CustomRuleSpec {
            languages: vec!["cobol".to_string()],
            query: Some("(foo) @match".to_string()),
            ..empty_spec("ast_query")
        }])
        .is_err());
        assert!(compile_custom_rules(vec![CustomRuleSpec {
            query: Some("(unsafe_block) @match".to_string()),
            ..empty_spec("ast_query")
        }])
        .is_err());
    }
}
