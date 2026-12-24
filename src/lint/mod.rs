mod bool_return;
mod chains;
pub mod complexity;
pub mod hygiene;
pub mod naming;
mod ref_scan;
mod scope;
pub mod text;
pub mod unused;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tree_sitter::Node;

use crate::config::{LintConfig, Profile, Severity};
use crate::languages::markup::is_markup_extension;
use crate::languages::{
    analyzer_for, is_comment_kind, is_supported_code_file, parse_source, path_extension,
    resolve_source_units, Analyzer,
};
use crate::walker::collect_target_files;

const TEXT_EXTENSIONS: &[&str] = &[
    "rs", "ts", "mts", "cts", "tsx", "js", "mjs", "cjs", "jsx", "py", "json", "md", "yml", "yaml",
    "toml", "css", "astro", "svelte",
];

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
    pub diagnostics: Vec<Diagnostic>,
}

impl<'a> LintSession<'a> {
    pub fn new(config: &'a LintConfig, path: &'a Path) -> Self {
        Self {
            config,
            path,
            diagnostics: Vec::new(),
        }
    }

    pub fn emit(&mut self, position: SourcePos, rule: &str, message: impl Into<String>) {
        let severity = self.config.rule_severity(rule);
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

/// Runs text gates and analyzer AST lint passes over all matching files under `paths`.
pub fn run_lint(
    paths: &[PathBuf],
    explicit_config: Option<&Path>,
    profile: Option<Profile>,
) -> io::Result<LintReport> {
    let config = LintConfig::load(explicit_config, profile, paths)?;
    let files = collect_target_files(paths, &config.exclude)?;
    let mut diagnostics = Vec::new();
    for file in files {
        lint_file(&file, &config, &mut diagnostics)?;
    }
    Ok(LintReport { diagnostics })
}

fn lint_file(
    path: &Path,
    config: &LintConfig,
    diagnostics: &mut Vec<Diagnostic>,
) -> io::Result<()> {
    let extension = path_extension(path);
    if !TEXT_EXTENSIONS.contains(&extension.as_str()) {
        return Ok(());
    }

    let content = fs::read_to_string(path)?;
    let mut session = LintSession::new(config, path);
    text::check_text_gates(&content, &extension, path, &mut session);
    if is_supported_code_file(path) {
        lint_code_units(&content, path, &mut session);
    }
    diagnostics.extend(session.diagnostics);
    Ok(())
}

fn lint_code_units(content: &str, path: &Path, session: &mut LintSession<'_>) {
    let in_tests = is_test_path(path);
    let is_embedded = is_markup_extension(&path_extension(path));
    if !in_tests {
        text::check_file_line_limit(content, session);
    }
    for unit in resolve_source_units(path, content) {
        lint_source_unit(&unit, in_tests, is_embedded, session);
    }
}

fn lint_source_unit(
    unit: &crate::languages::SourceUnit,
    in_tests: bool,
    is_embedded: bool,
    session: &mut LintSession<'_>,
) {
    let analyzer = analyzer_for(unit.kind);
    let Some(tree) = parse_source(analyzer, &unit.code) else {
        return;
    };
    let root = tree.root_node();
    if root.has_error() {
        if let Some(err_node) = find_first_error(root) {
            session.emit(
                SourcePos {
                    line: err_node.start_position().row + 1 + unit.line_offset,
                    column: err_node.start_position().column + 1,
                },
                "syntax",
                "Syntax parse error",
            );
        }
    }
    let ast_ctx = AstContext {
        analyzer,
        bytes: unit.code.as_bytes(),
        line_offset: unit.line_offset,
        in_tests,
    };
    let mut comment_lines = 0usize;
    walk_ast(root, &ast_ctx, session, &mut comment_lines);
    if !is_embedded {
        unused::check_file_unused(root, &ast_ctx, session);
    }
    if !in_tests {
        hygiene::check_comment_ratio(&unit.code, comment_lines, unit.line_offset, session);
    }
}

fn walk_ast(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    session: &mut LintSession<'_>,
    comment_lines: &mut usize,
) {
    let scoped_ctx = AstContext {
        analyzer: ast_ctx.analyzer,
        bytes: ast_ctx.bytes,
        line_offset: ast_ctx.line_offset,
        in_tests: ast_ctx.in_tests || ast_ctx.analyzer.is_test_module(node, ast_ctx.bytes),
    };
    let position = SourcePos {
        line: node.start_position().row + 1 + scoped_ctx.line_offset,
        column: node.start_position().column + 1,
    };
    if is_comment_kind(node.kind()) {
        *comment_lines += node.end_position().row - node.start_position().row + 1;
        hygiene::check_comment(node, &scoped_ctx, position, session);
        return;
    }
    inspect_non_comment_node(node, &scoped_ctx, position, session);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, &scoped_ctx, session, comment_lines);
    }
}

fn inspect_non_comment_node(
    node: Node<'_>,
    ast_ctx: &AstContext<'_>,
    position: SourcePos,
    session: &mut LintSession<'_>,
) {
    let syntax = ast_ctx.analyzer.syntax();
    if !ast_ctx.in_tests {
        if let Some((rule, message)) = ast_ctx.analyzer.check_safety(node, ast_ctx.bytes) {
            session.emit(position, rule, message);
        }
        if ast_ctx.analyzer.is_suppressed_attr(node, ast_ctx.bytes) {
            session.emit(
                position,
                "no-suppression",
                "Lint suppression attribute is disallowed outside tests",
            );
        }
        if let Some(message) = ast_ctx.analyzer.check_swallowed_error(node, ast_ctx.bytes) {
            session.emit(position, "no-swallowed-error", message);
        }
    }
    hygiene::check_terse_patterns(node, ast_ctx, position, session);
    if syntax.is_block(node.kind()) {
        unused::check_unreachable_in_block(node, ast_ctx, session);
    }
    if syntax.is_function(node.kind()) {
        complexity::check_function_limits(node, ast_ctx, position, session);
        naming::check_function_name(node, ast_ctx, session);
        unused::check_unused_locals(node, ast_ctx, session);
    }
    if naming::is_binding_identifier_node(node, ast_ctx.analyzer) {
        naming::check_binding_identifier(node, ast_ctx, position, session);
    }
}

fn is_test_path(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .and_then(|os_str| os_str.to_str())
        .unwrap_or("");
    path.components()
        .any(|component| component.as_os_str() == "tests")
        || file_name == "tests.rs"
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_test.py")
        || file_name.contains(".test.")
        || file_name.contains(".spec.")
        || file_name.starts_with("test_")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_standard_and_language_specific_test_paths() {
        for p in [
            "tests/index.rs",
            "src/languages/rust/tests.rs",
            "pkg/auth_test.rs",
            "pkg/auth_test.py",
            "src/app.test.ts",
            "src/app.spec.tsx",
            "test_runner.py",
        ] {
            assert!(is_test_path(Path::new(p)), "expected test path: {p}");
        }
        assert!(!is_test_path(Path::new("src/config.rs")));
    }
}
