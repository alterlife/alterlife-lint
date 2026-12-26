use std::collections::HashMap;
use std::io;

use globset::GlobSet;
use tree_sitter::{Query, QueryCursor, StreamingIterator};

use crate::engine::{
    FileTarget, FixedDiagnostic, LintEvent, Rule, RuleContext, RuleDescriptor, Severity,
    Subscriptions,
};
use crate::parsers::{lint_language_for, ParserKind};

struct CompiledQuery {
    query: Query,
    capture_index: u32,
}

pub struct AstQuerySpec {
    pub id: String,
    pub severity: Severity,
    pub message: String,
    pub files: Option<GlobSet>,
}

pub struct AstQueryRule {
    id: String,
    severity: Severity,
    message: String,
    files: Option<GlobSet>,
    queries: HashMap<ParserKind, CompiledQuery>,
}

impl AstQueryRule {
    pub fn compile(
        spec: AstQuerySpec,
        languages: &[ParserKind],
        query_source: &str,
    ) -> io::Result<Self> {
        let id = spec.id;
        let mut queries = HashMap::new();
        for &kind in languages {
            let grammar = lint_language_for(kind).grammar();
            let query = Query::new(&grammar, query_source).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Invalid Tree-sitter query in custom rule '{id}': {error}"),
                )
            })?;
            let capture_names = query.capture_names();
            if capture_names.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Custom rule '{id}' ast_query must define at least one capture"),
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
        Ok(Self {
            id,
            severity: spec.severity,
            message: spec.message,
            files: spec.files,
            queries,
        })
    }

    fn matches_key(&self, normalized_key: &str) -> bool {
        match &self.files {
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
        self.severity != Severity::Off
            && target.builtin_enabled
            && self.matches_key(target.match_key)
    }

    fn is_enabled(&self, _context: &RuleContext<'_>) -> bool {
        self.severity != Severity::Off
    }

    fn on_event(
        &self,
        event: LintEvent<'_>,
        context: &RuleContext<'_>,
        out: &mut Vec<crate::engine::Diagnostic>,
    ) {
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::engine::{RuleCatalog, RuleOptions, UnitEvent};
    use crate::parsers::{ecmascript::TYPESCRIPT, parse_source, rust::RUST};

    use super::*;

    #[test]
    fn rejects_invalid_and_captureless_queries() {
        let bad_syntax = AstQueryRule::compile(
            AstQuerySpec {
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
            AstQuerySpec {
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
            AstQuerySpec {
                id: "custom/no-unsafe".to_string(),
                severity: Severity::Error,
                message: "no unsafe".to_string(),
                files: None,
            },
            &[ParserKind::Rust],
            "(unsafe_block) @match",
        )
        .unwrap();
        let rust_src = "fn demo() {\n    unsafe {}\n}\n";
        let rust_tree = parse_source(&RUST, rust_src).unwrap();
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
                bytes: rust_src.as_bytes(),
                line_offset: 5,
            }),
            &context,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].line, 7);
        assert_eq!(out[0].column, 5);

        let ts_rule = AstQueryRule::compile(
            AstQuerySpec {
                id: "custom/no-debugger".to_string(),
                severity: Severity::Warn,
                message: "remove debugger".to_string(),
                files: None,
            },
            &[ParserKind::TypeScript],
            "(debugger_statement) @hit",
        )
        .unwrap();
        let ts_src = "debugger;\n";
        let ts_tree = parse_source(&TYPESCRIPT, ts_src).unwrap();
        let ts_ctx = RuleContext::for_test(
            Path::new("app.ts"),
            Some(&TYPESCRIPT),
            &options,
            &rules,
            &catalog,
        );
        let mut ts_out = Vec::new();
        ts_rule.on_event(
            LintEvent::UnitEnter(UnitEvent {
                kind: ParserKind::TypeScript,
                root: ts_tree.root_node(),
                bytes: ts_src.as_bytes(),
                line_offset: 3,
            }),
            &ts_ctx,
            &mut ts_out,
        );
        assert_eq!(ts_out.len(), 1);
        assert_eq!(ts_out[0].line, 4);
    }
}
