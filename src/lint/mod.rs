mod bool_return;
mod chains;
mod ref_scan;
pub mod rule_registry;
pub mod rules;
mod scope;

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tree_sitter::Node;

use crate::config::{LintConfig, Profile, ResolvedFileConfig, Severity};
use crate::file_discovery::{collect_target_files, read_utf8_if_text};
use crate::parsers::{
    analyzer_for, is_comment_kind, parse_source, path_extension, resolve_source_units_with_parser,
    Analyzer, SourceUnit,
};

use rule_registry::{FileEvent, NodeEvent, NodeSelector, RuleContext, RuleRegistry, UnitEvent};

#[derive(Debug, Clone, Copy)]
pub struct SourcePos {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub rule: String,
    pub severity: Severity,
    pub message: String,
}

pub struct LintReport {
    pub diagnostics: Vec<Diagnostic>,
}

impl LintReport {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    }
}

pub struct LintSession<'a> {
    pub config: &'a LintConfig,
    pub path: &'a Path,
    resolved: Option<&'a ResolvedFileConfig>,
    pub diagnostics: Vec<Diagnostic>,
}

impl<'a> LintSession<'a> {
    #[cfg(test)]
    pub fn new(config: &'a LintConfig, path: &'a Path) -> Self {
        Self {
            config,
            path,
            resolved: None,
            diagnostics: Vec::new(),
        }
    }

    pub fn with_resolved(
        config: &'a LintConfig,
        path: &'a Path,
        resolved: &'a ResolvedFileConfig,
    ) -> Self {
        Self {
            config,
            path,
            resolved: Some(resolved),
            diagnostics: Vec::new(),
        }
    }

    pub fn effective_severity(&self, rule_id: &str) -> Severity {
        match self.resolved {
            Some(file_config) => file_config.severity(rule_id),
            None => self.config.effective_severity(self.path, rule_id),
        }
    }

    pub fn emit(&mut self, position: SourcePos, rule: &str, message: impl Into<String>) {
        let severity = self.effective_severity(rule);
        if severity == Severity::Off {
            return;
        }
        self.diagnostics.push(Diagnostic {
            path: self.path.to_string_lossy().into_owned(),
            line: position.line,
            column: position.column,
            rule: rule.to_string(),
            severity,
            message: message.into(),
        });
    }
}

pub struct AstContext<'a> {
    pub analyzer: &'static dyn Analyzer,
    pub bytes: &'a [u8],
    pub line_offset: usize,
    pub in_tests: bool,
}

pub fn run_lint(
    paths: &[PathBuf],
    explicit_config: Option<&Path>,
    profile: Option<Profile>,
) -> io::Result<LintReport> {
    let config = LintConfig::load(explicit_config, profile, paths)?;
    let files = collect_target_files(paths, &config.excludes, config.base_dir.as_deref())?;
    let registry = rules::build_default_registry();
    let mut diagnostics = Vec::new();
    for file in files {
        lint_file(&file, &config, &registry, &mut diagnostics)?;
    }
    Ok(LintReport { diagnostics })
}

fn lint_file(
    path: &Path,
    config: &LintConfig,
    registry: &RuleRegistry,
    diagnostics: &mut Vec<Diagnostic>,
) -> io::Result<()> {
    let extension = path_extension(path);
    let resolved = config.resolve_for_path(path, &extension);
    let has_custom = config.has_matching_custom_rule(&resolved.match_key);
    if !resolved.should_lint_builtin && !has_custom {
        return Ok(());
    }
    let Some(content) = read_utf8_if_text(path)? else {
        return Ok(());
    };
    if has_custom {
        run_custom_file_rules(path, &content, &resolved.match_key, config, diagnostics);
    }
    if !resolved.should_lint_builtin {
        return Ok(());
    }
    let file_context = RuleContext {
        config,
        file_config: &resolved,
        path,
        parser: None,
        analyzer: None,
        in_tests: resolved.in_tests,
    };
    registry.dispatch_file(
        FileEvent {
            content: &content,
            path,
        },
        &file_context,
        diagnostics,
    );

    for unit in resolve_source_units_with_parser(path, &content, resolved.parser_override) {
        lint_source_unit(&unit, &file_context, registry, diagnostics);
    }
    Ok(())
}

fn run_custom_file_rules(
    path: &Path,
    content: &str,
    match_key: &str,
    config: &LintConfig,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for custom_rule in &config.custom_rules {
        if custom_rule.severity == Severity::Off || !custom_rule.matches_key(match_key) {
            continue;
        }
        for (line, column) in custom_rule.find_matches(content) {
            diagnostics.push(Diagnostic {
                path: path.to_string_lossy().into_owned(),
                line,
                column,
                rule: custom_rule.id.clone(),
                severity: custom_rule.severity,
                message: custom_rule.message.clone(),
            });
        }
    }
}

struct WalkEnv<'a> {
    bytes: &'a [u8],
    line_offset: usize,
    registry: &'a RuleRegistry,
}

fn lint_source_unit(
    unit: &SourceUnit,
    file_context: &RuleContext<'_>,
    registry: &RuleRegistry,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let analyzer = analyzer_for(unit.kind);
    let Some(tree) = parse_source(analyzer, &unit.code) else {
        return;
    };
    let root = tree.root_node();
    let base_context = RuleContext {
        config: file_context.config,
        file_config: file_context.file_config,
        path: file_context.path,
        parser: Some(unit.kind),
        analyzer: Some(analyzer),
        in_tests: file_context.in_tests,
    };
    if root.has_error() {
        if let Some(error_node) = find_first_error(root) {
            base_context.emit(
                error_node.start_position().row + 1 + unit.line_offset,
                error_node.start_position().column + 1,
                "hygiene/syntax",
                "Syntax parse error",
                diagnostics,
            );
        }
    }
    let bytes = unit.code.as_bytes();
    let mut comment_lines = 0usize;
    let walk_env = WalkEnv {
        bytes,
        line_offset: unit.line_offset,
        registry,
    };
    walk_ast(
        root,
        &base_context,
        &walk_env,
        diagnostics,
        &mut comment_lines,
    );
    let exit_unit = UnitEvent {
        root,
        code: &unit.code,
        bytes,
        line_offset: unit.line_offset,
        comment_lines,
    };
    registry.dispatch_unit_exit(exit_unit, &base_context, diagnostics);
}

fn walk_ast(
    node: Node<'_>,
    context: &RuleContext<'_>,
    walk_env: &WalkEnv<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    comment_lines: &mut usize,
) {
    let Some(analyzer) = context.analyzer else {
        return;
    };
    let scoped_context = RuleContext {
        config: context.config,
        file_config: context.file_config,
        path: context.path,
        parser: context.parser,
        analyzer: context.analyzer,
        in_tests: context.in_tests || analyzer.is_test_module(node, walk_env.bytes),
    };
    if is_comment_kind(node.kind()) {
        *comment_lines += node.end_position().row - node.start_position().row + 1;
        walk_env.registry.dispatch_node_enter(
            NodeEvent {
                selector: NodeSelector::Comment,
                node,
                bytes: walk_env.bytes,
                line_offset: walk_env.line_offset,
            },
            &scoped_context,
            diagnostics,
        );
        return;
    }
    dispatch_non_comment(node, walk_env, &scoped_context, diagnostics);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, &scoped_context, walk_env, diagnostics, comment_lines);
    }
}

fn dispatch_non_comment(
    node: Node<'_>,
    walk_env: &WalkEnv<'_>,
    context: &RuleContext<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(analyzer) = context.analyzer else {
        return;
    };
    let syntax = analyzer.syntax();
    let emit_selector = |selector: NodeSelector, out: &mut Vec<Diagnostic>| {
        walk_env.registry.dispatch_node_enter(
            NodeEvent {
                selector,
                node,
                bytes: walk_env.bytes,
                line_offset: walk_env.line_offset,
            },
            context,
            out,
        );
    };
    emit_selector(NodeSelector::AnyNode, diagnostics);
    if syntax.is_block(node.kind()) {
        emit_selector(NodeSelector::Block, diagnostics);
    }
    if syntax.is_function(node.kind()) {
        emit_selector(NodeSelector::Function, diagnostics);
    }
    if rules::identifier_naming::is_binding_identifier_node(node, analyzer) {
        emit_selector(NodeSelector::BindingIdentifier, diagnostics);
    }
}

fn find_first_error(node: Node<'_>) -> Option<Node<'_>> {
    if node.is_error() || node.is_missing() {
        return Some(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.has_error() {
            if let Some(found) = find_first_error(child) {
                return Some(found);
            }
        }
    }
    None
}
