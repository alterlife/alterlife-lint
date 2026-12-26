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

enum CitationResolution {
    ContainedFile(PathBuf),
    OutsideRoot,
    Missing,
}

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
        let LintEvent::Document(document_event) = event else {
            return;
        };
        let markdown_options = &context.options.markdown;
        let base_root = context.workspace_root().or_else(|| context.path.parent());
        for citation in &document_event.document.citations {
            if should_skip_target(
                &citation.target,
                &markdown_options.citation_skip_extensions,
                &markdown_options.citation_skip_names,
            ) {
                continue;
            }
            if let Some(reason) = validate_citation(citation, base_root, context.path) {
                let message = match &markdown_options.citations_message {
                    Some(prefix) => format!("{prefix}: {reason}"),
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
    let resolved = match resolve_citation_path(&citation.target, workspace_root, doc_path) {
        CitationResolution::ContainedFile(path) => path,
        CitationResolution::OutsideRoot => {
            return Some(format!(
                "Citation target '{}' resolves outside the workspace root",
                citation.target
            ));
        }
        CitationResolution::Missing => {
            return Some(format!(
                "Citation target '{}' does not exist",
                citation.target
            ));
        }
    };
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
) -> CitationResolution {
    if Path::new(target).is_absolute() {
        return CitationResolution::OutsideRoot;
    }
    let Some(canonical_root) = workspace_root
        .or_else(|| doc_path.parent())
        .and_then(|root| fs::canonicalize(root).ok())
    else {
        return CitationResolution::Missing;
    };
    let stripped = target.trim_start_matches("./");
    let candidates = [
        workspace_root.map(|root| root.join(stripped)),
        doc_path.parent().map(|parent| parent.join(stripped)),
    ];
    let mut saw_outside_root = false;
    for candidate in candidates.into_iter().flatten() {
        let Ok(canonical_candidate) = fs::canonicalize(&candidate) else {
            continue;
        };
        if !canonical_candidate.starts_with(&canonical_root) {
            saw_outside_root = true;
            continue;
        }
        return CitationResolution::ContainedFile(canonical_candidate);
    }
    if saw_outside_root {
        CitationResolution::OutsideRoot
    } else {
        CitationResolution::Missing
    }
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

        fn ensure_indexed(&self) -> io::Result<()> {
            Ok(())
        }

        fn reference_graph(&self) -> Option<&ReferenceGraph> {
            None
        }
    }

    #[test]
    fn validates_paths_bounds_skips_and_blocks_outside_root_targets() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-valid-citations");
        let outside = std::env::temp_dir().join("alterlife-lint-unit-citations-outside");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("dir.rs")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(base.join("src/a.rs"), "line1\nline2\nline3\n").unwrap();
        let secret = outside.join("secret.rs");
        fs::write(&secret, "secret\n").unwrap();

        let source = format!(
            "\
src/a.rs:2
src/a.rs:0
src/a.rs:4
src/a.rs:3-1
src/a.rs:2-5
src/missing.rs:1
dir.rs:1
../alterlife-lint-unit-citations-outside/secret.rs:1
{}:1
img.png:1
skip_me.rs:1
",
            secret.display()
        );
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(ValidCitationsRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let rule_map = HashMap::from([("markdown/valid-citations".to_string(), Severity::Error)]);
        let mut options = RuleOptions::default();
        options.markdown.citation_skip_names = vec!["skip_me".to_string()];
        options.markdown.citations_message = Some("Bad cite".to_string());
        let workspace = TestWorkspace(base.clone());
        let doc_path = base.join("README.md");
        let context = RuleContext::for_test(&doc_path, None, &options, &rule_map, &catalog)
            .with_workspace(&workspace);
        let document = parse_markdown(&source);
        let mut out = Vec::new();
        ValidCitationsRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );
        let lines: Vec<usize> = out.iter().map(|diagnostic| diagnostic.line).collect();
        assert_eq!(lines, vec![2, 3, 4, 5, 6, 7, 8, 9], "{out:?}");
        assert!(out[6].message.contains("outside the workspace root"));
        assert!(out[7].message.contains("outside the workspace root"));
        assert!(out
            .iter()
            .all(|diagnostic| diagnostic.message.starts_with("Bad cite:")));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }
}
