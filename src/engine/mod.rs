pub mod catalog;
pub mod registry;
pub mod rule;
pub mod types;

use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::file_discovery::read_utf8_if_text;
use crate::parsers::{
    analyzer_for, is_comment_kind, parse_source, path_extension, resolve_source_units_with_parser,
    Analyzer, SourceUnit,
};

pub use catalog::RuleCatalog;
pub use registry::{RuleFrame, RuleRegistry};
pub use rule::{FixedDiagnostic, Rule, RuleContext};
pub use types::{
    CustomRuleDef, Diagnostic, FileEvent, FilePlan, FilePolicy, FileTarget, LimitsConfig,
    LintEvent, NamingConfig, NodeEvent, NodeSelector, Profile, RuleDescriptor, RuleOptions,
    Severity, Subscriptions, TestScope, UnitEvent,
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
    let plan = policy.resolve_file(path, &extension);
    if !registry.matches_file(&plan.target()) {
        return Ok(());
    }
    let Some(content) = read_utf8_if_text(path)? else {
        return Ok(());
    };
    let file_frame = RuleFrame {
        path,
        plan: &plan,
        analyzer: None,
        in_tests: plan.in_tests,
    };
    registry.dispatch(
        LintEvent::File(FileEvent { content: &content }),
        &file_frame,
        diagnostics,
    );
    if !plan.builtin_enabled {
        return Ok(());
    }
    for unit in resolve_source_units_with_parser(path, &content, plan.parser_override) {
        lint_source_unit(&unit, path, &plan, registry, diagnostics);
    }
    Ok(())
}

struct WalkEnv<'a> {
    bytes: &'a [u8],
    line_offset: usize,
    registry: &'a RuleRegistry,
    path: &'a Path,
    plan: &'a FilePlan,
}

fn lint_source_unit(
    unit: &SourceUnit,
    path: &Path,
    plan: &FilePlan,
    registry: &RuleRegistry,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let analyzer = analyzer_for(unit.kind);
    let Some(tree) = parse_source(analyzer, &unit.code) else {
        return;
    };
    let root = tree.root_node();
    let bytes = unit.code.as_bytes();
    let walk_env = WalkEnv {
        bytes,
        line_offset: unit.line_offset,
        registry,
        path,
        plan,
    };
    walk_ast(root, analyzer, plan.in_tests, &walk_env, diagnostics);
    let exit_frame = RuleFrame {
        path,
        plan,
        analyzer: Some(analyzer),
        in_tests: plan.in_tests,
    };
    registry.dispatch(
        LintEvent::UnitExit(UnitEvent {
            root,
            bytes,
            line_offset: unit.line_offset,
        }),
        &exit_frame,
        diagnostics,
    );
}

fn walk_ast(
    node: Node<'_>,
    analyzer: &'static dyn Analyzer,
    parent_in_tests: bool,
    walk_env: &WalkEnv<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let in_tests = parent_in_tests || analyzer.is_test_module(node, walk_env.bytes);
    let frame = RuleFrame {
        path: walk_env.path,
        plan: walk_env.plan,
        analyzer: Some(analyzer),
        in_tests,
    };
    if is_comment_kind(node.kind()) {
        walk_env.registry.dispatch(
            LintEvent::NodeEnter(NodeEvent {
                selector: NodeSelector::Comment,
                node,
                bytes: walk_env.bytes,
                line_offset: walk_env.line_offset,
            }),
            &frame,
            diagnostics,
        );
        return;
    }
    dispatch_non_comment(node, walk_env, &frame, diagnostics);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, analyzer, in_tests, walk_env, diagnostics);
    }
}

fn dispatch_non_comment(
    node: Node<'_>,
    walk_env: &WalkEnv<'_>,
    frame: &RuleFrame<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(analyzer) = frame.analyzer else {
        return;
    };
    let syntax = analyzer.syntax();
    let emit_selector = |selector: NodeSelector, out: &mut Vec<Diagnostic>| {
        walk_env.registry.dispatch(
            LintEvent::NodeEnter(NodeEvent {
                selector,
                node,
                bytes: walk_env.bytes,
                line_offset: walk_env.line_offset,
            }),
            frame,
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
    use std::collections::HashMap;
    use std::fs;

    use super::*;

    struct FakePolicy;

    impl FilePolicy for FakePolicy {
        fn resolve_file(&self, path: &Path, _extension: &str) -> FilePlan {
            let mut rules = HashMap::new();
            rules.insert("fake/file".to_string(), Severity::Warn);
            FilePlan {
                match_key: path.to_string_lossy().into_owned(),
                rules,
                parser_override: None,
                builtin_enabled: true,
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
        let work_dir = std::env::temp_dir().join("alterlife-lint-unit-engine-di");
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
        let report = run_lint(&[file_path], &registry, &FakePolicy).unwrap();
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
