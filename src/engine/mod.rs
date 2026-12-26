pub mod catalog;
pub mod registry;
pub mod rule;
pub mod types;

use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::file_discovery::read_utf8_if_text;
use crate::parsers::markdown::{is_markdown_extension, parse_markdown};
use crate::parsers::{
    is_comment_kind, lint_language_for, parse_source, path_extension,
    resolve_source_units_with_parser, LintLanguage, SourceUnit,
};

pub use catalog::RuleCatalog;
pub use registry::{RuleFrame, RuleRegistry};
pub use rule::{FixedDiagnostic, Rule, RuleContext};
pub use types::{
    AllowedCharsOptions, Diagnostic, DocumentEvent, FileEvent, FilePlan, FilePolicy, FileTarget,
    GraphOptions, LimitsConfig, LintEvent, MarkdownOptions, NamingConfig, NodeEvent, NodeSelector,
    Profile, RuleDescriptor, RuleOptions, Severity, Subscriptions, TestScope, UnitEvent,
    WorkspaceIndex, WorkspaceRequirement,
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
    workspace: Option<&dyn WorkspaceIndex>,
) -> io::Result<LintReport> {
    if let Some(index) = workspace {
        let max_requirement = max_workspace_requirement(files, registry, policy, index);
        ensure_workspace_requirement(max_requirement, Some(index))?;
    }
    let mut diagnostics = Vec::new();
    for file in files {
        lint_file(file, registry, policy, workspace, &mut diagnostics)?;
    }
    Ok(LintReport { diagnostics })
}

fn max_workspace_requirement(
    files: &[PathBuf],
    registry: &RuleRegistry,
    policy: &dyn FilePolicy,
    workspace: &dyn WorkspaceIndex,
) -> WorkspaceRequirement {
    let mut max_requirement = WorkspaceRequirement::None;
    for file in files {
        let extension = path_extension(file);
        if !is_markdown_extension(&extension) {
            continue;
        }
        let plan = policy.resolve_file(file, &extension);
        let frame = RuleFrame {
            path: file,
            plan: &plan,
            language: None,
            in_tests: plan.in_tests,
            is_markdown: true,
            workspace: Some(workspace),
        };
        max_requirement = max_requirement.max(registry.document_requirement(&frame));
        if max_requirement == WorkspaceRequirement::ReferenceGraph {
            break;
        }
    }
    max_requirement
}

fn lint_file(
    path: &Path,
    registry: &RuleRegistry,
    policy: &dyn FilePolicy,
    workspace: Option<&dyn WorkspaceIndex>,
    diagnostics: &mut Vec<Diagnostic>,
) -> io::Result<()> {
    let extension = path_extension(path);
    let is_markdown = is_markdown_extension(&extension);
    let plan = policy.resolve_file(path, &extension);
    let target = plan.target_for(is_markdown);
    if !registry.matches_file(&target) {
        return Ok(());
    }
    let Some(content) = read_utf8_if_text(path)? else {
        return Ok(());
    };
    let file_frame = RuleFrame {
        path,
        plan: &plan,
        language: None,
        in_tests: plan.in_tests,
        is_markdown,
        workspace,
    };
    registry.dispatch(
        LintEvent::File(FileEvent { content: &content }),
        &file_frame,
        diagnostics,
    );
    if is_markdown {
        let requirement = registry.document_requirement(&file_frame);
        if requirement != WorkspaceRequirement::None {
            ensure_workspace_requirement(requirement, workspace)?;
            let document = parse_markdown(&content);
            registry.dispatch(
                LintEvent::Document(DocumentEvent {
                    document: &document,
                }),
                &file_frame,
                diagnostics,
            );
        }
    }
    if !plan.builtin_enabled {
        return Ok(());
    }
    for unit in resolve_source_units_with_parser(path, &content, plan.parser_override) {
        lint_source_unit(&unit, &file_frame, registry, diagnostics);
    }
    Ok(())
}

fn ensure_workspace_requirement(
    requirement: WorkspaceRequirement,
    workspace: Option<&dyn WorkspaceIndex>,
) -> io::Result<()> {
    let Some(index) = workspace else {
        return Ok(());
    };
    match requirement {
        WorkspaceRequirement::ReferenceGraph => index.ensure_graph_indexed(),
        WorkspaceRequirement::FileIndex => index.ensure_files_indexed(),
        WorkspaceRequirement::None | WorkspaceRequirement::ParseOnly => Ok(()),
    }
}

struct WalkEnv<'a> {
    bytes: &'a [u8],
    line_offset: usize,
    registry: &'a RuleRegistry,
    path: &'a Path,
    plan: &'a FilePlan,
    workspace: Option<&'a dyn WorkspaceIndex>,
}

fn lint_source_unit(
    unit: &SourceUnit,
    file_frame: &RuleFrame<'_>,
    registry: &RuleRegistry,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let language = lint_language_for(unit.kind);
    let Some(tree) = parse_source(language, &unit.code) else {
        return;
    };
    let root = tree.root_node();
    let bytes = unit.code.as_bytes();
    let unit_event = UnitEvent {
        kind: unit.kind,
        root,
        bytes,
        line_offset: unit.line_offset,
    };
    let unit_frame = RuleFrame {
        path: file_frame.path,
        plan: file_frame.plan,
        language: Some(language),
        in_tests: file_frame.in_tests,
        is_markdown: file_frame.is_markdown,
        workspace: file_frame.workspace,
    };
    registry.dispatch(LintEvent::UnitEnter(unit_event), &unit_frame, diagnostics);
    let walk_env = WalkEnv {
        bytes,
        line_offset: unit.line_offset,
        registry,
        path: file_frame.path,
        plan: file_frame.plan,
        workspace: file_frame.workspace,
    };
    walk_ast(root, language, file_frame.in_tests, &walk_env, diagnostics);
    registry.dispatch(LintEvent::UnitExit(unit_event), &unit_frame, diagnostics);
}

fn walk_ast(
    node: Node<'_>,
    language: &'static dyn LintLanguage,
    parent_in_tests: bool,
    walk_env: &WalkEnv<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let in_tests = parent_in_tests || language.is_test_module(node, walk_env.bytes);
    let frame = RuleFrame {
        path: walk_env.path,
        plan: walk_env.plan,
        language: Some(language),
        in_tests,
        is_markdown: false,
        workspace: walk_env.workspace,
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
    dispatch_non_comment(node, language, walk_env, &frame, diagnostics);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, language, in_tests, walk_env, diagnostics);
    }
}

fn dispatch_non_comment(
    node: Node<'_>,
    language: &'static dyn LintLanguage,
    walk_env: &WalkEnv<'_>,
    frame: &RuleFrame<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let syntax = language.syntax();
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
    if language.is_binding_identifier_node(node) {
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
                unit_enter: true,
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
                LintEvent::Document(_) => "document",
                LintEvent::UnitEnter(_) => "unit_enter",
                LintEvent::UnitExit(_) => "unit_exit",
                LintEvent::NodeEnter(_) => return,
            };
            context.emit(1, 1, "fake/file", label, out);
        }
    }

    #[test]
    fn runs_injected_registry_and_policy_in_event_order() {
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
        let report = run_lint(&[file_path], &registry, &FakePolicy, None).unwrap();
        assert!(!report.has_errors());
        let labels: Vec<&str> = report
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect();
        assert_eq!(labels, vec!["file", "unit_enter", "unit_exit"]);

        let _ = fs::remove_dir_all(&work_dir);
    }
}
