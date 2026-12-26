use std::collections::HashMap;
use std::io;

use tree_sitter::{Query, QueryCursor, StreamingIterator};

use crate::engine::{
    Diagnostic, FileTarget, FixedDiagnostic, LintEvent, Rule, RuleContext, RuleDescriptor,
    Severity, Subscriptions,
};
use crate::parsers::{lint_language_for, ParserKind};

use super::custom_rule::CustomRuleMeta;

struct CompiledQuery {
    query: Query,
    capture_index: u32,
}

pub struct AstQueryRule {
    meta: CustomRuleMeta,
    queries: HashMap<ParserKind, CompiledQuery>,
}

impl AstQueryRule {
    pub fn compile(
        meta: CustomRuleMeta,
        languages: &[ParserKind],
        query_source: &str,
    ) -> io::Result<Self> {
        let mut queries = HashMap::new();
        for &kind in languages {
            let grammar = lint_language_for(kind).grammar();
            let query = Query::new(&grammar, query_source).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Invalid Tree-sitter query in custom rule '{}': {error}",
                        meta.id
                    ),
                )
            })?;
            let capture_names = query.capture_names();
            if capture_names.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Custom rule '{}' ast_query must define at least one capture",
                        meta.id
                    ),
                ));
            }
            let capture_index = capture_names
                .iter()
                .position(|name| *name == "match")
                .unwrap_or(0) as u32;
            queries.insert(
                kind,
                CompiledQuery {
                    query,
                    capture_index,
                },
            );
        }
        Ok(Self { meta, queries })
    }

    fn matches_key(&self, normalized_key: &str) -> bool {
        match &self.meta.files {
            Some(glob_set) => glob_set.is_match(normalized_key),
            None => true,
        }
    }
}

impl Rule for AstQueryRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        &[]
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            unit_enter: true,
            ..Subscriptions::none()
        }
    }

    fn matches_target(&self, target: &FileTarget<'_>) -> bool {
        self.meta.severity != Severity::Off
            && target.builtin_enabled
            && self.matches_key(target.match_key)
    }

    fn is_enabled(&self, _context: &RuleContext<'_>) -> bool {
        self.meta.severity != Severity::Off
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::UnitEnter(unit_event) = event else {
            return;
        };
        let Some(compiled) = self.queries.get(&unit_event.kind) else {
            return;
        };
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(&compiled.query, unit_event.root, unit_event.bytes);
        while let Some(found_match) = matches.next() {
            for capture in found_match.captures {
                if capture.index != compiled.capture_index {
                    continue;
                }
                let position = capture.node.start_position();
                context.emit_fixed(
                    FixedDiagnostic {
                        line: position.row + 1 + unit_event.line_offset,
                        column: position.column + 1,
                        rule_id: &self.meta.id,
                        severity: self.meta.severity,
                        message: &self.meta.message,
                    },
                    out,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::engine::{RuleCatalog, RuleOptions, UnitEvent};
    use crate::parsers::{ecmascript::TYPESCRIPT, parse_source, rust::RUST};

    use super::*;

    #[test]
    fn rejects_invalid_and_captureless_queries() {
        let bad_syntax = AstQueryRule::compile(
            CustomRuleMeta {
                id: "custom/bad".to_string(),
                severity: Severity::Error,
                message: "bad".to_string(),
                files: None,
            },
            &[ParserKind::Rust],
            "(unsafe_block",
        );
        assert!(bad_syntax.is_err());

        let no_capture = AstQueryRule::compile(
            CustomRuleMeta {
                id: "custom/nocap".to_string(),
                severity: Severity::Error,
                message: "nocap".to_string(),
                files: None,
            },
            &[ParserKind::Rust],
            "(unsafe_block)",
        );
        assert!(no_capture.is_err());
    }

    #[test]
    fn matches_named_capture_with_line_offset_on_rust_and_typescript() {
        let rust_rule = AstQueryRule::compile(
            CustomRuleMeta {
                id: "custom/no-unsafe".to_string(),
                severity: Severity::Error,
                message: "no unsafe".to_string(),
                files: None,
            },
            &[ParserKind::Rust],
            "(unsafe_block) @match",
        )
        .unwrap();
        let rust_source = "fn demo() {\n    unsafe {}\n}\n";
        let rust_tree = parse_source(&RUST, rust_source).unwrap();
        let catalog = RuleCatalog::default();
        let options = RuleOptions::default();
        let rules = HashMap::new();
        let context = RuleContext::for_test(
            Path::new("demo.rs"),
            Some(&RUST),
            &options,
            &rules,
            &catalog,
        );
        let mut out = Vec::new();
        rust_rule.on_event(
            LintEvent::UnitEnter(UnitEvent {
                kind: ParserKind::Rust,
                root: rust_tree.root_node(),
                bytes: rust_source.as_bytes(),
                line_offset: 5,
            }),
            &context,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].line, 7);
        assert_eq!(out[0].column, 5);

        let typescript_rule = AstQueryRule::compile(
            CustomRuleMeta {
                id: "custom/no-debugger".to_string(),
                severity: Severity::Warn,
                message: "remove debugger".to_string(),
                files: None,
            },
            &[ParserKind::TypeScript],
            "(debugger_statement) @hit",
        )
        .unwrap();
        let typescript_source = "debugger;\n";
        let typescript_tree = parse_source(&TYPESCRIPT, typescript_source).unwrap();
        let typescript_context = RuleContext::for_test(
            Path::new("app.ts"),
            Some(&TYPESCRIPT),
            &options,
            &rules,
            &catalog,
        );
        let mut typescript_out = Vec::new();
        typescript_rule.on_event(
            LintEvent::UnitEnter(UnitEvent {
                kind: ParserKind::TypeScript,
                root: typescript_tree.root_node(),
                bytes: typescript_source.as_bytes(),
                line_offset: 3,
            }),
            &typescript_context,
            &mut typescript_out,
        );
        assert_eq!(typescript_out.len(), 1);
        assert_eq!(typescript_out[0].line, 4);
    }
}
