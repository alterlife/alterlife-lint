mod bool_return;
mod ref_scan;
pub mod rule_registry;
pub mod rules;
mod types;

use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::file_discovery::read_utf8_if_text;
use crate::parsers::{
    analyzer_for, is_comment_kind, parse_source, path_extension, resolve_source_units_with_parser,
    SourceUnit,
};

use rule_registry::{
    Diagnostic, DispatchScope, FileEvent, FilePolicy, FileSettings, FileTarget, NodeEvent,
    NodeSelector, RuleRegistry, Severity, UnitEvent,
};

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

pub fn run_lint(
    files: &[PathBuf],
    registry: &RuleRegistry,
    policy: &dyn FilePolicy,
) -> io::Result<LintReport> {
    let mut diagnostics = Vec::new();
    for file in files {
        lint_file(file, registry, policy, &mut diagnostics)?;
    }
    Ok(LintReport { diagnostics })
}

fn lint_file(
    path: &Path,
    registry: &RuleRegistry,
    policy: &dyn FilePolicy,
    diagnostics: &mut Vec<Diagnostic>,
) -> io::Result<()> {
    let extension = path_extension(path);
    let settings = policy.resolve_file(path, &extension);
    let target = FileTarget {
        match_key: &settings.match_key,
        builtin_enabled: settings.builtin_enabled,
    };
    if !registry.matches_file(&target) {
        return Ok(());
    }
    let Some(content) = read_utf8_if_text(path)? else {
        return Ok(());
    };
    let file_scope = DispatchScope {
        path,
        settings: &settings,
        target,
        analyzer: None,
        in_tests: settings.in_tests,
    };
    registry.dispatch_file(FileEvent { content: &content }, &file_scope, diagnostics);
    if !settings.builtin_enabled {
        return Ok(());
    }
    for unit in resolve_source_units_with_parser(path, &content, settings.parser_override) {
        lint_source_unit(&unit, &settings, path, registry, diagnostics);
    }
    Ok(())
}

struct WalkEnv<'a> {
    bytes: &'a [u8],
    line_offset: usize,
    registry: &'a RuleRegistry,
    settings: &'a FileSettings,
    target: FileTarget<'a>,
    path: &'a Path,
}

fn lint_source_unit(
    unit: &SourceUnit,
    settings: &FileSettings,
    path: &Path,
    registry: &RuleRegistry,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let analyzer = analyzer_for(unit.kind);
    let Some(tree) = parse_source(analyzer, &unit.code) else {
        return;
    };
    let root = tree.root_node();
    let bytes = unit.code.as_bytes();
    let target = FileTarget {
        match_key: &settings.match_key,
        builtin_enabled: settings.builtin_enabled,
    };
    let walk_env = WalkEnv {
        bytes,
        line_offset: unit.line_offset,
        registry,
        settings,
        target,
        path,
    };
    walk_ast(root, analyzer, settings.in_tests, &walk_env, diagnostics);
    let exit_scope = DispatchScope {
        path,
        settings,
        target,
        analyzer: Some(analyzer),
        in_tests: settings.in_tests,
    };
    registry.dispatch_unit_exit(
        UnitEvent {
            root,
            bytes,
            line_offset: unit.line_offset,
        },
        &exit_scope,
        diagnostics,
    );
}

fn walk_ast(
    node: Node<'_>,
    analyzer: &'static dyn crate::parsers::Analyzer,
    parent_in_tests: bool,
    walk_env: &WalkEnv<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let in_tests = parent_in_tests || analyzer.is_test_module(node, walk_env.bytes);
    let scope = DispatchScope {
        path: walk_env.path,
        settings: walk_env.settings,
        target: walk_env.target,
        analyzer: Some(analyzer),
        in_tests,
    };
    if is_comment_kind(node.kind()) {
        walk_env.registry.dispatch_node_enter(
            NodeEvent {
                selector: NodeSelector::Comment,
                node,
                bytes: walk_env.bytes,
                line_offset: walk_env.line_offset,
            },
            &scope,
            diagnostics,
        );
        return;
    }
    dispatch_non_comment(node, walk_env, &scope, diagnostics);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, analyzer, in_tests, walk_env, diagnostics);
    }
}

fn dispatch_non_comment(
    node: Node<'_>,
    walk_env: &WalkEnv<'_>,
    scope: &DispatchScope<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(analyzer) = scope.analyzer else {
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
            scope,
            out,
        );
    };
    emit_selector(NodeSelector::AnyNode, diagnostics);
    if syntax.is_function(node.kind()) {
        emit_selector(NodeSelector::Function, diagnostics);
    }
    if analyzer.is_binding_identifier_node(node) {
        emit_selector(NodeSelector::BindingIdentifier, diagnostics);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::lint::rule_registry::{
        LintEvent, Profile, Rule, RuleCatalog, RuleContext, RuleDescriptor, RuleOptions,
        Subscriptions, TestScope,
    };

    struct FakePolicy {
        builtin_enabled: bool,
    }

    impl FilePolicy for FakePolicy {
        fn resolve_file(&self, path: &Path, _extension: &str) -> FileSettings {
            let mut rules = std::collections::HashMap::new();
            rules.insert("fake/file".to_string(), Severity::Warn);
            FileSettings {
                match_key: path.to_string_lossy().into_owned(),
                rules,
                parser_override: None,
                builtin_enabled: self.builtin_enabled,
                in_tests: false,
                options: RuleOptions::default(),
            }
        }
    }

    struct FakeRule {
        descriptors: [RuleDescriptor; 1],
    }

    impl Rule for FakeRule {
        fn descriptors(&self) -> &[RuleDescriptor] {
            &self.descriptors
        }

        fn subscriptions(&self) -> Subscriptions {
            Subscriptions {
                file: true,
                unit_exit: true,
                ..Subscriptions::none()
            }
        }

        fn on_event(
            &self,
            event: LintEvent<'_>,
            context: &RuleContext<'_>,
            out: &mut Vec<Diagnostic>,
        ) {
            let label = match event {
                LintEvent::File(_) => "file",
                LintEvent::UnitExit(_) => "unit_exit",
                LintEvent::NodeEnter(_) => return,
            };
            context.emit(1, 1, "fake/file", label, out);
        }
    }

    #[test]
    fn runs_injected_registry_and_policy_without_config_or_builtin_rules() {
        let work_dir = std::env::temp_dir().join("alterlife-lint-unit-runner-di");
        let _ = fs::remove_dir_all(&work_dir);
        fs::create_dir_all(&work_dir).unwrap();
        let file_path = work_dir.join("sample.rs");
        fs::write(&file_path, "fn run() {}\n").unwrap();

        let rules: Vec<Box<dyn Rule>> = vec![Box::new(FakeRule {
            descriptors: [RuleDescriptor::builtin(
                "fake/file",
                Severity::Error,
                Severity::Warn,
                TestScope::Enforced,
            )],
        })];
        let catalog = RuleCatalog::from_rules(&rules);
        assert_eq!(
            catalog.default_rules(Profile::Standard).get("fake/file"),
            Some(&Severity::Warn)
        );
        let registry = RuleRegistry::new(catalog, rules, Vec::new());
        let report = run_lint(
            &[file_path],
            &registry,
            &FakePolicy {
                builtin_enabled: true,
            },
        )
        .unwrap();
        assert!(!report.has_errors());
        let labels: Vec<&str> = report
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect();
        assert_eq!(labels, vec!["file", "unit_exit"]);

        let _ = fs::remove_dir_all(&work_dir);
    }
}
