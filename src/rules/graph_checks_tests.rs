use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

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

    fn warm(&self) -> io::Result<()> {
        Ok(())
    }

    fn reference_graph(&self) -> Option<&ReferenceGraph> {
        Some(&self.graph)
    }
}

fn write_graph_fixture(base: &Path) -> (std::path::PathBuf, &'static str) {
    let _ = fs::remove_dir_all(base);
    fs::create_dir_all(base.join("src")).unwrap();
    fs::write(base.join("src/target.py"), "def known_fn():\n    pass\n").unwrap();
    fs::write(base.join("src/uncited.py"), "from target import known_fn\n").unwrap();
    fs::write(base.join("src/cited.py"), "from target import known_fn\n").unwrap();
    let doc_path = base.join("spec.md");
    let source = "\
See `src/target.py:1` and `src/cited.py:1`.
Known `known_fn` and missing `missing_symbol` and `mod::MissingType`.
Missing path `src/nope.py:3`, flag `--verbose`, url `https://example.com`, word `json`.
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
    options.graph.allow = vec!["allowed_sym".to_string()];
    options.graph.glossary = vec!["GlossaryTerm".to_string()];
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
    assert_eq!(unresolved.len(), 3, "{unresolved:?}");
    assert!(unresolved.iter().any(|msg| msg.contains("missing_symbol")));
    assert!(unresolved.iter().any(|msg| msg.contains("MissingType")));
    assert!(unresolved.iter().any(|msg| msg.contains("src/nope.py:3")));

    let _ = fs::remove_dir_all(&base);
}
