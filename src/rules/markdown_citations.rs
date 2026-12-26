use std::fs;
use std::path::{Path, PathBuf};

use crate::engine::{
    Diagnostic, FileTarget, LintEvent, Rule, RuleContext, RuleDescriptor, Severity, Subscriptions,
    TestScope,
};
use crate::parsers::markdown::CitationSpan;

const CITATIONS_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "markdown/valid-citations",
    Severity::Off,
    Severity::Off,
    TestScope::Enforced,
)];

pub struct ValidCitationsRule;

impl Rule for ValidCitationsRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        CITATIONS_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            document: true,
            ..Subscriptions::none()
        }
    }

    fn matches_target(&self, target: &FileTarget<'_>) -> bool {
        target.is_markdown
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::Document(doc_event) = event else {
            return;
        };
        let md_opts = &context.options.markdown;
        let base_root = context.workspace_root().or_else(|| context.path.parent());
        for citation in &doc_event.document.citations {
            if should_skip_target(
                &citation.target,
                &md_opts.skip_extensions,
                &md_opts.skip_names,
            ) {
                continue;
            }
            if let Some(reason) = validate_citation(citation, base_root, context.path) {
                let message = match &md_opts.citations_message {
                    Some(template) => format!("{template}: {reason}"),
                    None => reason,
                };
                context.emit(
                    citation.line,
                    citation.column,
                    "markdown/valid-citations",
                    message,
                    out,
                );
            }
        }
    }
}

fn should_skip_target(target: &str, skip_extensions: &[String], skip_names: &[String]) -> bool {
    let lower = target.to_ascii_lowercase();
    if skip_extensions
        .iter()
        .any(|extension| lower.ends_with(&extension.to_ascii_lowercase()))
    {
        return true;
    }
    skip_names.iter().any(|needle| target.contains(needle))
}

fn validate_citation(
    citation: &CitationSpan,
    workspace_root: Option<&Path>,
    doc_path: &Path,
) -> Option<String> {
    let resolved = resolve_citation_path(&citation.target, workspace_root, doc_path)?;
    if !resolved.exists() {
        return Some(format!(
            "Citation target '{}' does not exist",
            citation.target
        ));
    }
    if !resolved.is_file() {
        return Some(format!(
            "Citation target '{}' is not a regular file",
            citation.target
        ));
    }
    let Ok(content) = fs::read_to_string(&resolved) else {
        return Some(format!(
            "Citation target '{}' is unreadable",
            citation.target
        ));
    };
    let line_count = content.lines().count();
    check_line_bounds(
        &citation.target,
        citation.start_line,
        citation.end_line,
        line_count,
    )
}

fn resolve_citation_path(
    target: &str,
    workspace_root: Option<&Path>,
    doc_path: &Path,
) -> Option<PathBuf> {
    let stripped = target.trim_start_matches("./");
    if let Some(root) = workspace_root {
        let from_root = root.join(stripped);
        if from_root.exists() {
            return Some(from_root);
        }
    }
    if let Some(parent) = doc_path.parent() {
        let from_doc = parent.join(stripped);
        if from_doc.exists() {
            return Some(from_doc);
        }
    }
    workspace_root
        .map(|root| root.join(stripped))
        .or_else(|| doc_path.parent().map(|parent| parent.join(stripped)))
}

fn check_line_bounds(
    target: &str,
    start_line: usize,
    end_line: Option<usize>,
    line_count: usize,
) -> Option<String> {
    if start_line == 0 || start_line > line_count {
        return Some(format!(
            "Citation '{target}:{start_line}' is out of bounds (file has {line_count} lines)"
        ));
    }
    if let Some(end) = end_line {
        if end < start_line {
            return Some(format!(
                "Citation '{target}:{start_line}-{end}' has end line before start line"
            ));
        }
        if end > line_count {
            return Some(format!(
                "Citation '{target}:{start_line}-{end}' is out of bounds (file has {line_count} lines)"
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io;

    use crate::engine::{DocumentEvent, RuleCatalog, RuleOptions, WorkspaceIndex};
    use crate::parsers::markdown::parse_markdown;
    use crate::reference_graph::ReferenceGraph;

    use super::*;

    struct TestWorkspace(PathBuf);

    impl WorkspaceIndex for TestWorkspace {
        fn root(&self) -> &Path {
            &self.0
        }

        fn warm(&self) -> io::Result<()> {
            Ok(())
        }

        fn reference_graph(&self) -> Option<&ReferenceGraph> {
            None
        }
    }

    #[test]
    fn validates_paths_bounds_skips_and_custom_message() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-valid-citations");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("dir.rs")).unwrap();
        fs::write(base.join("src/a.rs"), "line1\nline2\nline3\n").unwrap();

        let source = "\
src/a.rs:2
src/a.rs:0
src/a.rs:4
src/a.rs:3-1
src/a.rs:2-5
src/missing.rs:1
dir.rs:1
img.png:1
skip_me.rs:1
";
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(ValidCitationsRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let mut rule_map = HashMap::new();
        rule_map.insert("markdown/valid-citations".to_string(), Severity::Error);
        let mut options = RuleOptions::default();
        options.markdown.skip_names = vec!["skip_me".to_string()];
        options.markdown.citations_message = Some("Bad cite".to_string());
        let workspace = TestWorkspace(base.clone());
        let doc_path = base.join("README.md");
        let context = RuleContext::for_test(&doc_path, None, &options, &rule_map, &catalog)
            .with_workspace(&workspace);
        let document = parse_markdown(source);
        let mut out = Vec::new();
        ValidCitationsRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );
        let lines: Vec<usize> = out.iter().map(|diagnostic| diagnostic.line).collect();
        assert_eq!(lines, vec![2, 3, 4, 5, 6, 7], "{out:?}");
        assert!(out
            .iter()
            .all(|diagnostic| diagnostic.message.starts_with("Bad cite:")));
        let _ = fs::remove_dir_all(&base);
    }
}
