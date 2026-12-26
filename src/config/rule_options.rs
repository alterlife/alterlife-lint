use std::io;

use serde::Deserialize;

use crate::engine::{AllowedCharsOptions, GraphOptions, MarkdownOptions, RuleOptions};

const VALID_UNICODE_CATEGORIES: &[&str] = &[
    "Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No", "Pc", "Pd", "Ps", "Pe", "Pi",
    "Pf", "Po", "Sm", "Sc", "Sk", "So", "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co", "Cn",
];

const MAX_UNICODE_SCALAR: u32 = 0x10_FFFF;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AllowedCharsBlockSpec {
    pub allow_doc_unicode: Option<bool>,
    pub allow_ranges: Option<Vec<[u32; 2]>>,
    pub allow_categories: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct AllowedCharsOverrides {
    pub allow_doc_unicode: Option<bool>,
    pub allow_ranges: Option<Vec<(u32, u32)>>,
    pub allow_categories: Option<Vec<String>>,
}

impl AllowedCharsOverrides {
    pub(super) fn compile(spec: AllowedCharsBlockSpec) -> io::Result<Self> {
        let validated_ranges = match spec.allow_ranges {
            Some(ranges) => Some(validate_unicode_codepoint_ranges(ranges)?),
            None => None,
        };
        let validated_categories = match spec.allow_categories {
            Some(categories) => Some(validate_unicode_categories(categories)?),
            None => None,
        };
        Ok(Self {
            allow_doc_unicode: spec.allow_doc_unicode,
            allow_ranges: validated_ranges,
            allow_categories: validated_categories,
        })
    }

    fn apply_to(&self, target: &mut AllowedCharsOptions) {
        if let Some(flag) = self.allow_doc_unicode {
            target.allow_doc_unicode = flag;
        }
        if let Some(ref ranges) = self.allow_ranges {
            target.allow_ranges = ranges.clone();
        }
        if let Some(ref categories) = self.allow_categories {
            target.allow_categories = categories.clone();
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MarkdownRuleOverrides {
    pub frontmatter_keys: Option<Vec<String>>,
    pub line_refs_message: Option<String>,
    pub line_refs_skip_extensions: Option<Vec<String>>,
    pub line_refs_skip_names: Option<Vec<String>>,
}

impl MarkdownRuleOverrides {
    fn apply_to(&self, target: &mut MarkdownOptions) {
        if let Some(ref keys) = self.frontmatter_keys {
            target.frontmatter_keys = keys.clone();
        }
        if let Some(ref message) = self.line_refs_message {
            target.line_refs_message = Some(message.clone());
        }
        if let Some(ref extensions) = self.line_refs_skip_extensions {
            target.line_refs_skip_extensions = extensions.clone();
        }
        if let Some(ref names) = self.line_refs_skip_names {
            target.line_refs_skip_names = names.clone();
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GraphRuleOverrides {
    pub uncited_importers_message: Option<String>,
    pub unresolved_refs_message: Option<String>,
    pub unresolved_refs_glossary: Option<Vec<String>>,
    pub unresolved_refs_allow: Option<Vec<String>>,
}

impl GraphRuleOverrides {
    fn apply_to(&self, target: &mut GraphOptions) {
        if let Some(ref message) = self.uncited_importers_message {
            target.uncited_importers_message = Some(message.clone());
        }
        if let Some(ref message) = self.unresolved_refs_message {
            target.unresolved_refs_message = Some(message.clone());
        }
        if let Some(ref glossary) = self.unresolved_refs_glossary {
            target.unresolved_refs_glossary = glossary.clone();
        }
        if let Some(ref allow) = self.unresolved_refs_allow {
            target.unresolved_refs_allow = allow.clone();
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct RuleOptionOverrides {
    pub allowed_chars: AllowedCharsOverrides,
    pub markdown: MarkdownRuleOverrides,
    pub graph: GraphRuleOverrides,
}

impl RuleOptionOverrides {
    pub(super) fn apply_to(&self, target: &mut RuleOptions) {
        self.allowed_chars.apply_to(&mut target.allowed_chars);
        self.markdown.apply_to(&mut target.markdown);
        self.graph.apply_to(&mut target.graph);
    }
}

fn validate_unicode_codepoint_ranges(ranges: Vec<[u32; 2]>) -> io::Result<Vec<(u32, u32)>> {
    let mut validated = Vec::with_capacity(ranges.len());
    for [start, end] in ranges {
        if start > end || end > MAX_UNICODE_SCALAR {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid allowed_chars.allow_ranges entry [{start}, {end}]"),
            ));
        }
        validated.push((start, end));
    }
    Ok(validated)
}

fn validate_unicode_categories(categories: Vec<String>) -> io::Result<Vec<String>> {
    for category in &categories {
        if !VALID_UNICODE_CATEGORIES.contains(&category.as_str()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Invalid Unicode general category '{category}' in allowed_chars.allow_categories"
                ),
            ));
        }
    }
    Ok(categories)
}
