use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::engine::{
    Diagnostic, FileTarget, LintEvent, Rule, RuleContext, RuleDescriptor, Severity, Subscriptions,
    TestScope, WorkspaceRequirement,
};
use crate::parsers::markdown::MarkdownDocument;
use crate::parsers::{code_extensions, is_supported_code_file};
use crate::reference_graph::ReferenceGraph;

const GRAPH_DESCRIPTORS: &[RuleDescriptor] = &[
    RuleDescriptor::builtin(
        "graph/uncited-importers",
        Severity::Off,
        Severity::Off,
        TestScope::Enforced,
    ),
    RuleDescriptor::builtin(
        "graph/unresolved-refs",
        Severity::Off,
        Severity::Off,
        TestScope::Enforced,
    ),
];

const DOC_CONFIG_EXTENSIONS: &[&str] = &["md", "toml", "json", "yml", "yaml"];

pub struct GraphChecksRule;

impl Rule for GraphChecksRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        GRAPH_DESCRIPTORS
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
        WorkspaceRequirement::ReferenceGraph
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::Document(document_event) = event else {
            return;
        };
        let Some(graph) = context.reference_graph() else {
            return;
        };
        if context.is_active("graph/uncited-importers") {
            check_uncited_importers(document_event.document, graph, context, out);
        }
        if context.is_active("graph/unresolved-refs") {
            check_unresolved_refs(document_event.document, graph, context, out);
        }
    }
}

fn check_uncited_importers(
    document: &MarkdownDocument,
    graph: &ReferenceGraph,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let mut cited_lines: HashMap<PathBuf, usize> = HashMap::new();
    for line_ref in &document.line_refs {
        if let Some(resolved) = graph.resolve_existing_file(context.path, &line_ref.target) {
            if is_supported_code_file(&resolved) {
                cited_lines.entry(resolved).or_insert(line_ref.line);
            }
        }
    }
    let cited_files: HashSet<PathBuf> = cited_lines.keys().cloned().collect();
    let custom_prefix = context.options.graph.uncited_importers_message.as_deref();
    for hit in graph.find_uncited_importers(&cited_files) {
        let doc_line = cited_lines.get(&hit.target).copied().unwrap_or(1);
        let detail = format!(
            "'{}' imports cited file '{}' (line {}) without being cited",
            hit.caller.to_string_lossy(),
            hit.target.to_string_lossy(),
            hit.line
        );
        let message = match custom_prefix {
            Some(prefix) => format!("{prefix}: {detail}"),
            None => detail,
        };
        context.emit(doc_line, 1, "graph/uncited-importers", message, out);
    }
}

fn check_unresolved_refs(
    document: &MarkdownDocument,
    graph: &ReferenceGraph,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let graph_options = &context.options.graph;
    let known_extensions = collect_reference_extensions();
    for span in &document.inline_code {
        let token = span.text.trim();
        if should_ignore_token(
            token,
            &graph_options.unresolved_refs_glossary,
            &graph_options.unresolved_refs_allow,
        ) {
            continue;
        }
        if let Some(reason) = evaluate_inline_ref(token, &known_extensions, graph, context.path) {
            let message = match &graph_options.unresolved_refs_message {
                Some(prefix) => format!("{prefix}: {reason}"),
                None => reason,
            };
            context.emit(
                span.line,
                span.column,
                "graph/unresolved-refs",
                message,
                out,
            );
        }
    }
}

fn evaluate_inline_ref(
    token: &str,
    known_extensions: &[&str],
    graph: &ReferenceGraph,
    doc_path: &Path,
) -> Option<String> {
    if looks_like_path(token, known_extensions) {
        let path_part = strip_line_suffix(token);
        return (!graph.has_file(doc_path, path_part))
            .then(|| format!("Unresolved path reference '{token}'"));
    }
    if looks_like_symbol(token) {
        let leaf = extract_symbol_leaf(token);
        return (!leaf.is_empty() && !graph.has_symbol(leaf))
            .then(|| format!("Unresolved symbol reference '{token}'"));
    }
    None
}

fn collect_reference_extensions() -> Vec<&'static str> {
    let mut extensions = code_extensions();
    extensions.extend_from_slice(DOC_CONFIG_EXTENSIONS);
    extensions
}

fn should_ignore_token(token: &str, glossary: &[String], allow: &[String]) -> bool {
    if token.is_empty()
        || token.chars().any(char::is_whitespace)
        || token.starts_with('-')
        || token.contains("://")
        || token.starts_with("preset:")
    {
        return true;
    }
    if glossary.iter().any(|entry| entry == token) || allow.iter().any(|entry| entry == token) {
        return true;
    }
    !token
        .chars()
        .any(|character| character.is_ascii_alphabetic())
}

fn looks_like_path(token: &str, extensions: &[&str]) -> bool {
    if token.contains('/') {
        return true;
    }
    let stripped = strip_line_suffix(token);
    stripped
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extensions.contains(&extension.to_ascii_lowercase().as_str()))
}

fn strip_line_suffix(token: &str) -> &str {
    if let Some((prefix, suffix)) = token.rsplit_once('#') {
        if is_hash_line_anchor(suffix) {
            return prefix;
        }
    }
    let Some((prefix, suffix)) = token.rsplit_once(':') else {
        return token;
    };
    let is_line_range = match suffix.split_once('-') {
        Some((start, end)) => is_ascii_digits(start) && is_ascii_digits(end),
        None => is_ascii_digits(suffix),
    };
    if is_line_range {
        prefix
    } else {
        token
    }
}

fn is_hash_line_anchor(suffix: &str) -> bool {
    let Some(rest) = suffix.strip_prefix('L') else {
        return false;
    };
    match rest.split_once('-') {
        Some((start, end)) => {
            let end_digits = end.strip_prefix('L').unwrap_or(end);
            is_ascii_digits(start) && is_ascii_digits(end_digits)
        }
        None => is_ascii_digits(rest),
    }
}

fn is_ascii_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn looks_like_symbol(token: &str) -> bool {
    if token.contains("::") || token.contains('_') {
        return true;
    }
    let has_upper = token.bytes().any(|byte| byte.is_ascii_uppercase());
    let has_lower = token.bytes().any(|byte| byte.is_ascii_lowercase());
    has_upper && has_lower
}

fn extract_symbol_leaf(token: &str) -> &str {
    let trimmed = token.strip_suffix("()").unwrap_or(token);
    let after_scope = trimmed.rsplit("::").next().unwrap_or(trimmed);
    after_scope.rsplit('.').next().unwrap_or(after_scope)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;

    use globset::GlobSet;

    use crate::engine::{DocumentEvent, RuleCatalog, RuleOptions, WorkspaceIndex};
    use crate::parsers::markdown::parse_markdown;

    use super::*;

    struct BuiltWorkspace {
        root: PathBuf,
        graph: ReferenceGraph,
    }

    impl WorkspaceIndex for BuiltWorkspace {
        fn root(&self) -> &Path {
            &self.root
        }

        fn ensure_graph_indexed(&self) -> io::Result<()> {
            Ok(())
        }

        fn reference_graph(&self) -> Option<&ReferenceGraph> {
            Some(&self.graph)
        }
    }

    fn write_graph_fixture(base: &Path) -> (PathBuf, &'static str) {
        let _ = fs::remove_dir_all(base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::write(base.join("src/target.py"), "def known_fn():\n    pass\n").unwrap();
        fs::write(base.join("src/uncited.py"), "from target import known_fn\n").unwrap();
        fs::write(base.join("src/cited.py"), "from target import known_fn\n").unwrap();
        let doc_path = base.join("spec.md");
        let source = "\
See `src/target.py:1`, `src/target.py#L1-L2`, and `src/cited.py:1`.
Known `known_fn` and missing `missing_symbol` and `mod::MissingType`.
Missing path `src/nope.py:3`, `src/nope.py#L1`, `src/target.py:1-2-3`, flag `--verbose`, url `https://example.com`, word `json`.
Allowed `allowed_sym` and glossary `GlossaryTerm`.
";
        fs::write(&doc_path, source).unwrap();
        (doc_path, source)
    }

    #[test]
    fn reports_uncited_importers_and_unresolved_refs_respecting_allowlists() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-graph-checks");
        let (doc_path, source) = write_graph_fixture(&base);

        let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
        let workspace = BuiltWorkspace {
            root: base.clone(),
            graph,
        };
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(GraphChecksRule)];
        let catalog = RuleCatalog::from_rules(&rules);
        let mut rule_map = HashMap::new();
        rule_map.insert("graph/uncited-importers".to_string(), Severity::Warn);
        rule_map.insert("graph/unresolved-refs".to_string(), Severity::Warn);
        let mut options = RuleOptions::default();
        options.graph.unresolved_refs_allow = vec!["allowed_sym".to_string()];
        options.graph.unresolved_refs_glossary = vec!["GlossaryTerm".to_string()];
        let context = RuleContext::for_test(&doc_path, None, &options, &rule_map, &catalog)
            .with_workspace(&workspace);
        let document = parse_markdown(source);
        let mut out = Vec::new();
        GraphChecksRule.on_event(
            LintEvent::Document(DocumentEvent {
                document: &document,
            }),
            &context,
            &mut out,
        );

        let uncited: Vec<&Diagnostic> = out
            .iter()
            .filter(|diagnostic| diagnostic.rule == "graph/uncited-importers")
            .collect();
        assert_eq!(uncited.len(), 1, "{out:?}");
        assert!(uncited[0].message.contains("src/uncited.py"));

        let unresolved: Vec<&str> = out
            .iter()
            .filter(|diagnostic| diagnostic.rule == "graph/unresolved-refs")
            .map(|diagnostic| diagnostic.message.as_str())
            .collect();
        assert_eq!(unresolved.len(), 5, "{unresolved:?}");
        assert!(unresolved
            .iter()
            .any(|message| message.contains("missing_symbol")));
        assert!(unresolved
            .iter()
            .any(|message| message.contains("MissingType")));
        assert!(unresolved
            .iter()
            .any(|message| message.contains("src/nope.py:3")));
        assert!(unresolved
            .iter()
            .any(|message| message.contains("src/nope.py#L1")));
        assert!(unresolved
            .iter()
            .any(|message| message.contains("src/target.py:1-2-3")));

        let _ = fs::remove_dir_all(&base);
    }
}
