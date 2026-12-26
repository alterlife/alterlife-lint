pub mod code_hygiene;
mod cognitive_complexity;
pub mod complexity_limits;
pub mod identifier_naming;
mod naming_terms;
pub mod text_encoding;
pub mod unused_code;

use crate::lint::rule_registry::Rule;

pub fn builtin_rules() -> Vec<Box<dyn Rule>> {
    vec![
        Box::new(text_encoding::AsciiRule),
        Box::new(text_encoding::MaxFileLinesRule),
        Box::new(code_hygiene::SyntaxRule),
        Box::new(code_hygiene::CommentHygieneRule),
        Box::new(code_hygiene::SuppressionAttrRule),
        Box::new(complexity_limits::FunctionLimitsRule),
        Box::new(identifier_naming::FunctionNamingRule),
        Box::new(identifier_naming::BindingNamingRule),
        Box::new(unused_code::UnusedPrivateFnRule),
    ]
}
