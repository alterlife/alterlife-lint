use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::engine::{
    Diagnostic, FileTarget, LintEvent, Rule, RuleContext, RuleDescriptor, Severity, Subscriptions,
    TestScope, WorkspaceRequirement,
};
use crate::file_discovery::read_utf8_if_text;
use crate::parsers::markdown::LineRefSpan;
use crate::reference_graph::{resolve_workspace_path, WorkspacePathResolution};

const LINE_REFS_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "markdown/valid-line-refs",
    Severity::Off,
    Severity::Off,
    TestScope::Enforced,
)];

enum TargetReadError {
    BinaryOrNonUtf8,
    Unreadable,
}

impl TargetReadError {
    fn message(&self, target: &str) -> String {
        match self {
            TargetReadError::BinaryOrNonUtf8 => {
                format!("Line reference target '{target}' is a binary or non-UTF-8 file")
            }
            TargetReadError::Unreadable => {
                format!("Line reference target '{target}' is unreadable")
            }
        }
    }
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

    fn workspace_requirement(&self) -> WorkspaceRequirement {
        WorkspaceRequirement::FileIndex
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::Document(document_event) = event else {
            return;
        };
        let markdown_options = &context.options.markdown;
        let canonical_root = context
            .workspace_root()
            .or_else(|| {
                context.path.parent().map(|parent| {
                    if parent.as_os_str().is_empty() {
                        Path::new(".")
                    } else {
                        parent
                    }
                })
            })
            .and_then(|root| fs::canonicalize(root).ok());
        let mut line_count_cache: HashMap<PathBuf, Result<usize, TargetReadError>> = HashMap::new();
        for line_ref in &document_event.document.line_refs {
            if should_skip_target(
                &line_ref.target,
                &markdown_options.line_refs_skip_extensions,
                &markdown_options.line_refs_skip_names,
            ) {
                continue;
            }
            if let Some(reason) = validate_line_ref(
                line_ref,
                canonical_root.as_deref(),
                context,
                &mut line_count_cache,
            ) {
                let message = match &markdown_options.line_refs_message {
                    Some(prefix) => format!("{prefix}: {reason}"),
                    None => reason,
                };
                context.emit(
                    line_ref.line,
                    line_ref.column,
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
    for raw_extension in skip_extensions {
        let trimmed = raw_extension.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = if trimmed.starts_with('.') {
            trimmed.to_ascii_lowercase()
        } else {
            format!(".{}", trimmed.to_ascii_lowercase())
        };
        if lower.ends_with(&normalized) {
            return true;
        }
    }
    skip_names
        .iter()
        .any(|needle| !needle.is_empty() && target.contains(needle.as_str()))
}

fn validate_line_ref(
    line_ref: &LineRefSpan,
    canonical_root: Option<&Path>,
    context: &RuleContext<'_>,
    line_count_cache: &mut HashMap<PathBuf, Result<usize, TargetReadError>>,
) -> Option<String> {
    let Some(root) = canonical_root else {
        return Some(format!(
            "Line reference target '{}' does not exist",
            line_ref.target
        ));
    };
    let resolved = resolve_workspace_path(root, context.path, &line_ref.target, |relative| {
        context.is_tracked_file(relative) != Some(false)
    });
    let canonical = match resolved {
        WorkspacePathResolution::TrackedFile { canonical, .. } => canonical,
        WorkspacePathResolution::UntrackedFile => {
            return Some(format!(
                "Line reference target '{}' is ignored or excluded from workspace",
                line_ref.target
            ));
        }
        WorkspacePathResolution::NotRegularFile => {
            return Some(format!(
                "Line reference target '{}' is not a regular file",
                line_ref.target
            ));
        }
        WorkspacePathResolution::OutsideRoot => {
            return Some(format!(
                "Line reference target '{}' resolves outside the workspace root",
                line_ref.target
            ));
        }
        WorkspacePathResolution::Missing => {
            return Some(format!(
                "Line reference target '{}' does not exist",
                line_ref.target
            ));
        }
    };
    let cached_count = line_count_cache
        .entry(canonical.clone())
        .or_insert_with(|| match read_utf8_if_text(&canonical) {
            Ok(Some(text)) => Ok(text.lines().count()),
            Ok(None) => Err(TargetReadError::BinaryOrNonUtf8),
            Err(_) => Err(TargetReadError::Unreadable),
        });
    let line_count = match cached_count {
        Ok(count) => *count,
        Err(error) => return Some(error.message(&line_ref.target)),
    };
    check_line_bounds(
        &line_ref.target,
        line_ref.start_line,
        line_ref.end_line,
        line_count,
    )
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
    use std::path::{Path, PathBuf};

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

        fn ensure_graph_indexed(&self) -> io::Result<()> {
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
        options.markdown.line_refs_skip_names = vec!["skip_me".to_string()];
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

    #[test]
    fn handles_skip_guards_doc_relative_fallback_empty_file_anchors_and_scoped_paths() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-line-refs-edge");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("docs/sub")).unwrap();
        fs::create_dir_all(base.join("@scope/pkg")).unwrap();
        fs::create_dir_all(base.join("helper.rs")).unwrap();
        fs::write(base.join("docs/helper.rs"), "pub fn ok() {}\n").unwrap();
        fs::write(base.join("docs/empty.rs"), "").unwrap();
        fs::write(base.join("docs/appng"), "not a png\n").unwrap();
        fs::write(base.join("@scope/pkg/index.ts"), "export const x = 1;\n").unwrap();
        let tracked = HashSet::from([
            PathBuf::from("docs/helper.rs"),
            PathBuf::from("docs/empty.rs"),
            PathBuf::from("docs/appng"),
            PathBuf::from("@scope/pkg/index.ts"),
        ]);
        let workspace = TestWorkspace {
            root: base.clone(),
            tracked,
        };
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(ValidLineRefsRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let rule_map = HashMap::from([("markdown/valid-line-refs".to_string(), Severity::Error)]);
        let mut options = RuleOptions::default();
        options.markdown.line_refs_skip_extensions = vec!["png".to_string()];
        options.markdown.line_refs_skip_names = vec![String::new()];
        let doc_path = base.join("docs/sub/guide.md");
        let source = "\
../helper.rs:1
../empty.rs:1
../appng:9
@scope/pkg/index.ts:1
[anchor](../helper.rs#L1)
helper.rs:1
";
        let context = RuleContext::for_test(&doc_path, None, &options, &rule_map, &catalog)
            .with_workspace(&workspace);
        let document = parse_markdown(source);
        let mut out = Vec::new();
        ValidLineRefsRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );
        let lines: Vec<usize> = out.iter().map(|diagnostic| diagnostic.line).collect();
        assert_eq!(lines, vec![2, 3, 6], "{out:?}");
        assert!(out[0].message.contains("file has 0 lines"));
        assert!(out[1].message.contains("docs/appng") || out[1].message.contains("appng:9"));
        assert!(out[2].message.contains("not a regular file"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn falls_back_past_ignored_root_file_to_tracked_doc_relative_file() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-line-refs-shadow");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("docs")).unwrap();
        fs::write(base.join("helper.rs"), "ignored\n").unwrap();
        fs::write(base.join("docs/helper.rs"), "tracked\n").unwrap();
        let workspace = TestWorkspace {
            root: base.clone(),
            tracked: HashSet::from([PathBuf::from("docs/helper.rs")]),
        };
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(ValidLineRefsRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let rule_map = HashMap::from([("markdown/valid-line-refs".to_string(), Severity::Error)]);
        let options = RuleOptions::default();
        let doc_path = base.join("docs/guide.md");
        let document = parse_markdown("helper.rs:1\n");
        let context = RuleContext::for_test(&doc_path, None, &options, &rule_map, &catalog)
            .with_workspace(&workspace);
        let mut out = Vec::new();
        ValidLineRefsRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );
        assert!(out.is_empty(), "{out:?}");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escaping_workspace_root() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-line-refs-symlink");
        let outside = std::env::temp_dir().join("alterlife-lint-unit-line-refs-symlink-outside");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let secret = outside.join("secret.rs");
        fs::write(&secret, "secret\n").unwrap();
        std::os::unix::fs::symlink(&secret, base.join("escape.rs")).unwrap();
        let workspace = TestWorkspace {
            root: base.clone(),
            tracked: HashSet::new(),
        };
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(ValidLineRefsRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let rule_map = HashMap::from([("markdown/valid-line-refs".to_string(), Severity::Error)]);
        let options = RuleOptions::default();
        let doc_path = base.join("README.md");
        let document = parse_markdown("escape.rs:1\n");
        let context = RuleContext::for_test(&doc_path, None, &options, &rule_map, &catalog)
            .with_workspace(&workspace);
        let mut out = Vec::new();
        ValidLineRefsRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].message.contains("outside the workspace root"));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }
}
