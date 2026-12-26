use std::collections::HashSet;

use tree_sitter::Node;

use crate::engine::{
    Diagnostic, LintEvent, Rule, RuleContext, RuleDescriptor, Severity, Subscriptions, TestScope,
};
use crate::parsers::LintLanguage;
use crate::rules::ref_scan::visit_ref_idents;

const UNUSED_PRIVATE_FN_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "hygiene/unused-private-fn",
    Severity::Error,
    Severity::Warn,
    TestScope::Skipped,
)];

pub struct UnusedPrivateFnRule;

impl Rule for UnusedPrivateFnRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        UNUSED_PRIVATE_FN_DESCRIPTORS
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            unit_exit: true,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::UnitExit(unit_event) = event else {
            return;
        };
        check_unused_private_fns(unit_event, context, out);
    }
}

fn check_unused_private_fns(
    unit_event: crate::engine::UnitEvent<'_>,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let Some(language) = context.language else {
        return;
    };
    let priv_fns = language.collect_private_functions(unit_event.root, unit_event.bytes);
    if priv_fns.is_empty() {
        return;
    }
    let mut references = HashSet::new();
    collect_value_refs(unit_event.root, language, unit_event.bytes, &mut references);
    for fn_site in &priv_fns {
        if !references.contains(&fn_site.name) {
            context.emit(
                fn_site.line + unit_event.line_offset,
                fn_site.column,
                "hygiene/unused-private-fn",
                format!("Private function '{}' is never referenced", fn_site.name),
                out,
            );
        }
    }
}

fn collect_value_refs(
    node: Node<'_>,
    language: &dyn LintLanguage,
    bytes: &[u8],
    references: &mut HashSet<String>,
) {
    visit_ref_idents(node, language, bytes, |name| {
        references.insert(name.to_string());
    });
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_value_refs(child, language, bytes, references);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::engine::{Profile, RuleCatalog, RuleOptions, UnitEvent};
    use crate::parsers::ecmascript::TYPESCRIPT;
    use crate::parsers::parse_source;
    use crate::parsers::python::PYTHON;
    use crate::parsers::rust::RUST;

    use super::*;

    fn collect_unused_private_fn_messages(
        language: &'static dyn LintLanguage,
        path: &str,
        source: &str,
    ) -> Vec<String> {
        let tree = parse_source(language, source).unwrap();
        let builtin: Vec<Box<dyn Rule>> = vec![Box::new(UnusedPrivateFnRule)];
        let catalog = RuleCatalog::from_rules(&builtin);
        let rules = catalog.default_rules(Profile::Strict);
        let options = RuleOptions::default();
        let context =
            RuleContext::for_test(Path::new(path), Some(language), &options, &rules, &catalog);
        let mut out = Vec::new();
        UnusedPrivateFnRule.on_event(
            LintEvent::UnitExit(UnitEvent {
                kind: crate::parsers::ParserKind::Rust,
                root: tree.root_node(),
                bytes: source.as_bytes(),
                line_offset: 0,
            }),
            &context,
            &mut out,
        );
        out.into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect()
    }

    #[test]
    fn flags_unreferenced_private_functions_across_ts_py_and_rust() {
        let ts_messages = collect_unused_private_fn_messages(
            &TYPESCRIPT,
            "app.ts",
            "function staleFn() {}\nexport function runFlow() { return 1; }\n",
        );
        assert_eq!(ts_messages.len(), 1);
        assert!(ts_messages[0].contains("staleFn"));

        let py_messages = collect_unused_private_fn_messages(
            &PYTHON,
            "app.py",
            "def _dead_helper():\n    return 1\ndef run():\n    return 2\n",
        );
        assert_eq!(py_messages.len(), 1);
        assert!(py_messages[0].contains("_dead_helper"));

        let rs_messages = collect_unused_private_fn_messages(
            &RUST,
            "lib.rs",
            "fn helper_called_in_test() -> i32 { 1 }\n#[cfg(test)]\nmod suite { #[test] fn runs() { assert_eq!(super::helper_called_in_test(), 1); } }\n",
        );
        assert!(rs_messages.is_empty(), "{rs_messages:?}");
    }
}
