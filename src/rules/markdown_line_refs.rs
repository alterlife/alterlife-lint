use std::fs;
use std::path::{Path, PathBuf};

use crate::engine::{
    Diagnostic, FileTarget, LintEvent, Rule, RuleContext, RuleDescriptor, Severity, Subscriptions,
    TestScope,
};
use crate::file_discovery::{normalize_match_path, read_utf8_if_text};
use crate::parsers::markdown::CitationSpan;

const LINE_REFS_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "markdown/valid-line-refs",
    Severity::Off,
    Severity::Off,
    TestScope::Enforced,
)];

enum TargetResolution {
    ContainedFile(PathBuf),
    IgnoredOrExcluded,
    OutsideRoot,
    Missing,
}

pub struct ValidLineRefsRule;

impl Rule for ValidLineRefsRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        LINE_REFS_DESCRIPTORS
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

    fn is_file_index_rule(&self) -> bool {
        true
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::Document(document_event) = event else {
            return;
        };
        let markdown_options = &context.options.markdown;
        for citation in &document_event.document.citations {
            if should_skip_target(
                &citation.target,
                &markdown_options.line_ref_skip_extensions,
                &markdown_options.line_ref_skip_names,
            ) {
                continue;
            }
            if let Some(reason) = validate_line_ref(citation, context) {
                let message = match &markdown_options.line_refs_message {
                    Some(prefix) => format!("{prefix}: {reason}"),
                    None => reason,
                };
                context.emit(
                    citation.line,
                    citation.column,
                    "markdown/valid-line-refs",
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

fn validate_line_ref(citation: &CitationSpan, context: &RuleContext<'_>) -> Option<String> {
    let resolved = match resolve_line_ref_path(&citation.target, context) {
        TargetResolution::ContainedFile(path) => path,
        TargetResolution::IgnoredOrExcluded => {
            return Some(format!(
                "Line reference target '{}' is ignored or excluded from workspace",
                citation.target
            ));
        }
        TargetResolution::OutsideRoot => {
            return Some(format!(
                "Line reference target '{}' resolves outside the workspace root",
                citation.target
            ));
        }
        TargetResolution::Missing => {
            return Some(format!(
                "Line reference target '{}' does not exist",
                citation.target
            ));
        }
    };
    if !resolved.is_file() {
        return Some(format!(
            "Line reference target '{}' is not a regular file",
            citation.target
        ));
    }
    let content = match read_utf8_if_text(&resolved) {
        Ok(Some(text)) => text,
        Ok(None) => {
            return Some(format!(
                "Line reference target '{}' is a binary or non-UTF-8 file",
                citation.target
            ));
        }
        Err(_) => {
            return Some(format!(
                "Line reference target '{}' is unreadable",
                citation.target
            ));
        }
    };
    let line_count = content.lines().count();
    check_line_bounds(
        &citation.target,
        citation.start_line,
        citation.end_line,
        line_count,
    )
}

fn resolve_line_ref_path(target: &str, context: &RuleContext<'_>) -> TargetResolution {
    if Path::new(target).is_absolute() {
        return TargetResolution::OutsideRoot;
    }
    let workspace_root = context.workspace_root();
    let doc_path = context.path;
    let Some(canonical_root) = workspace_root
        .or_else(|| doc_path.parent())
        .and_then(|root| fs::canonicalize(root).ok())
    else {
        return TargetResolution::Missing;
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
        let Ok(relative) = canonical_candidate.strip_prefix(&canonical_root) else {
            saw_outside_root = true;
            continue;
        };
        let normalized_relative = PathBuf::from(normalize_match_path(relative));
        if canonical_candidate.is_file()
            && context.is_tracked_file(&normalized_relative) == Some(false)
        {
            return TargetResolution::IgnoredOrExcluded;
        }
        return TargetResolution::ContainedFile(canonical_candidate);
    }
    if saw_outside_root {
        TargetResolution::OutsideRoot
    } else {
        TargetResolution::Missing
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
            "Line reference '{target}:{start_line}' is out of bounds (file has {line_count} lines)"
        ));
    }
    if let Some(end) = end_line {
        if end < start_line {
            return Some(format!(
                "Line reference '{target}:{start_line}-{end}' has end line before start line"
            ));
        }
        if end > line_count {
            return Some(format!(
                "Line reference '{target}:{start_line}-{end}' is out of bounds (file has {line_count} lines)"
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::io;

    use crate::engine::{DocumentEvent, RuleCatalog, RuleOptions, WorkspaceIndex};
    use crate::parsers::markdown::parse_markdown;
    use crate::reference_graph::ReferenceGraph;

    use super::*;

    struct TestWorkspace {
        root: PathBuf,
        tracked: HashSet<PathBuf>,
    }

    impl WorkspaceIndex for TestWorkspace {
        fn root(&self) -> &Path {
            &self.root
        }

        fn ensure_indexed(&self) -> io::Result<()> {
            Ok(())
        }

        fn has_tracked_file(&self, relative_path: &Path) -> Option<bool> {
            Some(self.tracked.contains(relative_path))
        }

        fn reference_graph(&self) -> Option<&ReferenceGraph> {
            None
        }
    }

    fn write_fixture(base: &Path, outside: &Path) -> (String, TestWorkspace) {
        let _ = fs::remove_dir_all(base);
        let _ = fs::remove_dir_all(outside);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("dir.rs")).unwrap();
        fs::create_dir_all(outside).unwrap();
        fs::write(base.join("src/a.rs"), "line1\nline2\nline3\n").unwrap();
        fs::write(base.join("src/ignored.rs"), "line1\n").unwrap();
        fs::write(base.join("src/blob.bin"), [0xff_u8, 0x00, 0xfe]).unwrap();
        fs::write(base.join("Makefile"), "all:\n\techo ok\n").unwrap();
        let secret = outside.join("secret.rs");
        fs::write(&secret, "secret\n").unwrap();
        let tracked = HashSet::from([
            PathBuf::from("src/a.rs"),
            PathBuf::from("src/blob.bin"),
            PathBuf::from("Makefile"),
        ]);
        let source = format!(
            "\
src/a.rs:2
src/a.rs:0
src/a.rs:4
src/a.rs:3-1
src/a.rs:2-5
src/missing.rs:1
dir.rs:1
../alterlife-lint-unit-line-refs-outside/secret.rs:1
{}:1
src/ignored.rs:1
src/blob.bin:1
Makefile:9
[anchor](src/a.rs#L1-L5)
img.png:1
skip_me.rs:1
",
            secret.display()
        );
        (
            source,
            TestWorkspace {
                root: base.to_path_buf(),
                tracked,
            },
        )
    }

    #[test]
    fn validates_bounds_ignores_binaries_extensionless_anchors_and_outside_root() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-line-refs");
        let outside = std::env::temp_dir().join("alterlife-lint-unit-line-refs-outside");
        let (source, workspace) = write_fixture(&base, &outside);
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(ValidLineRefsRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let rule_map = HashMap::from([("markdown/valid-line-refs".to_string(), Severity::Error)]);
        let mut options = RuleOptions::default();
        options.markdown.line_ref_skip_names = vec!["skip_me".to_string()];
        options.markdown.line_refs_message = Some("Bad ref".to_string());
        let doc_path = base.join("README.md");
        let context = RuleContext::for_test(&doc_path, None, &options, &rule_map, &catalog)
            .with_workspace(&workspace);
        let document = parse_markdown(&source);
        let mut out = Vec::new();
        ValidLineRefsRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );
        let lines: Vec<usize> = out.iter().map(|diagnostic| diagnostic.line).collect();
        assert_eq!(
            lines,
            vec![2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
            "{out:?}"
        );
        assert!(out[6].message.contains("outside the workspace root"));
        assert!(out[7].message.contains("outside the workspace root"));
        assert!(out[8].message.contains("ignored or excluded"));
        assert!(out[9].message.contains("binary or non-UTF-8"));
        assert!(out[10].message.contains("Makefile:9"));
        assert!(out[11].message.contains("src/a.rs:1-5"));
        assert!(out
            .iter()
            .all(|diagnostic| diagnostic.message.starts_with("Bad ref:")));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }
}
