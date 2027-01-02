pub mod ast_query_rule;
mod bool_return;
pub mod code_hygiene;
mod cognitive_complexity;
pub mod complexity_limits;
pub mod custom_rule;
pub mod graph_checks;
pub mod identifier_naming;
pub mod markdown_frontmatter;
pub mod markdown_line_refs;
mod naming_terms;
pub mod pattern_rules;
pub(crate) mod ref_scan;
pub mod text_encoding;
pub mod unused_code;

use crate::engine::Rule;

pub fn builtin_rules() -> Vec<Box<dyn Rule>> {
    vec![
        Box::new(text_encoding::AllowedCharsRule),
        Box::new(text_encoding::MaxFileLinesRule),
        Box::new(markdown_frontmatter::RequireFrontmatterRule),
        Box::new(markdown_line_refs::ValidLineRefsRule),
        Box::new(graph_checks::GraphChecksRule),
        Box::new(code_hygiene::SyntaxRule),
        Box::new(code_hygiene::CommentHygieneRule),
        Box::new(code_hygiene::SuppressionAttrRule),
        Box::new(complexity_limits::FunctionLimitsRule),
        Box::new(identifier_naming::FunctionNamingRule),
        Box::new(identifier_naming::BindingNamingRule),
        Box::new(unused_code::UnusedPrivateFnRule),
    ]
}
