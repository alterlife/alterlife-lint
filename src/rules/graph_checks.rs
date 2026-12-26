use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::engine::{
    Diagnostic, FileTarget, LintEvent, Rule, RuleContext, RuleDescriptor, Severity, Subscriptions,
    TestScope,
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

    fn is_graph_rule(&self) -> bool {
        true
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::Document(doc_event) = event else {
            return;
        };
        let Some(graph) = context.reference_graph() else {
            return;
        };
        if context.is_active("graph/uncited-importers") {
            check_uncited_importers(doc_event.document, graph, context, out);
        }
        if context.is_active("graph/unresolved-refs") {
            check_unresolved_refs(doc_event.document, graph, context, out);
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
    for citation in &document.citations {
        if let Some(resolved) = graph.resolve_existing_file(context.path, &citation.target) {
            if is_supported_code_file(&resolved) {
                cited_lines.entry(resolved).or_insert(citation.line);
            }
        }
    }
    let cited_files: HashSet<PathBuf> = cited_lines.keys().cloned().collect();
    let custom_prefix = context.options.graph.uncited_importers_message.as_deref();
    for hit in graph.uncited_importers(&cited_files) {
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
    let graph_opts = &context.options.graph;
    let known_extensions = ref_extensions();
    for span in &document.inline_code {
        let token = span.text.trim();
        if should_ignore_token(token, &graph_opts.glossary, &graph_opts.allow) {
            continue;
        }
        if let Some(reason) = evaluate_inline_ref(token, &known_extensions, graph, context.path) {
            let message = match &graph_opts.unresolved_refs_message {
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
    doc_path: &std::path::Path,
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

fn ref_extensions() -> Vec<&'static str> {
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
    let Some((prefix, suffix)) = token.rsplit_once(':') else {
        return token;
    };
    let is_line_range = !suffix.is_empty()
        && suffix
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if is_line_range {
        prefix
    } else {
        token
    }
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
#[path = "graph_checks_tests.rs"]
mod tests;
