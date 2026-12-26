use std::io;

use crate::engine::{AsciiOptions, GraphOptions, MarkdownOptions};

const VALID_UNICODE_CATEGORIES: &[&str] = &[
    "Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No", "Pc", "Pd", "Ps", "Pe", "Pi",
    "Pf", "Po", "Sm", "Sc", "Sk", "So", "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co", "Cn",
];

const MAX_UNICODE_SCALAR: u32 = 0x10_FFFF;

#[derive(Debug, Clone, Default)]
pub(super) struct CompiledBlockOptions {
    pub ascii_allow_ranges: Option<Vec<(u32, u32)>>,
    pub ascii_allow_categories: Option<Vec<String>>,
    pub frontmatter_keys: Option<Vec<String>>,
    pub citations_message: Option<String>,
    pub citation_skip_extensions: Option<Vec<String>>,
    pub citation_skip_names: Option<Vec<String>>,
    pub uncited_importers_message: Option<String>,
    pub unresolved_refs_message: Option<String>,
    pub glossary: Option<Vec<String>>,
    pub allow_refs: Option<Vec<String>>,
}

pub(super) struct RawBlockOptions {
    pub ascii_allow_ranges: Option<Vec<[u32; 2]>>,
    pub ascii_allow_categories: Option<Vec<String>>,
    pub frontmatter_keys: Option<Vec<String>>,
    pub citations_message: Option<String>,
    pub citation_skip_extensions: Option<Vec<String>>,
    pub citation_skip_names: Option<Vec<String>>,
    pub uncited_importers_message: Option<String>,
    pub unresolved_refs_message: Option<String>,
    pub glossary: Option<Vec<String>>,
    pub allow_refs: Option<Vec<String>>,
}

pub(super) fn compile_block_options(raw: RawBlockOptions) -> io::Result<CompiledBlockOptions> {
    let ascii_allow_ranges = match raw.ascii_allow_ranges {
        Some(ranges) => Some(validate_ranges(ranges)?),
        None => None,
    };
    let ascii_allow_categories = match raw.ascii_allow_categories {
        Some(categories) => Some(validate_categories(categories)?),
        None => None,
    };
    Ok(CompiledBlockOptions {
        ascii_allow_ranges,
        ascii_allow_categories,
        frontmatter_keys: raw.frontmatter_keys,
        citations_message: raw.citations_message,
        citation_skip_extensions: raw.citation_skip_extensions,
        citation_skip_names: raw.citation_skip_names,
        uncited_importers_message: raw.uncited_importers_message,
        unresolved_refs_message: raw.unresolved_refs_message,
        glossary: raw.glossary,
        allow_refs: raw.allow_refs,
    })
}

pub(super) fn merge_block_options(
    source: &CompiledBlockOptions,
    ascii: &mut AsciiOptions,
    markdown: &mut MarkdownOptions,
    graph: &mut GraphOptions,
) {
    if let Some(ref ranges) = source.ascii_allow_ranges {
        ascii.allow_ranges = ranges.clone();
    }
    if let Some(ref categories) = source.ascii_allow_categories {
        ascii.allow_categories = categories.clone();
    }
    merge_markdown_options(source, markdown);
    merge_graph_options(source, graph);
}

fn merge_markdown_options(source: &CompiledBlockOptions, markdown: &mut MarkdownOptions) {
    if let Some(ref keys) = source.frontmatter_keys {
        markdown.frontmatter_keys = keys.clone();
    }
    if let Some(ref message) = source.citations_message {
        markdown.citations_message = Some(message.clone());
    }
    if let Some(ref extensions) = source.citation_skip_extensions {
        markdown.skip_extensions = extensions.clone();
    }
    if let Some(ref names) = source.citation_skip_names {
        markdown.skip_names = names.clone();
    }
}

fn merge_graph_options(source: &CompiledBlockOptions, graph: &mut GraphOptions) {
    if let Some(ref message) = source.uncited_importers_message {
        graph.uncited_importers_message = Some(message.clone());
    }
    if let Some(ref message) = source.unresolved_refs_message {
        graph.unresolved_refs_message = Some(message.clone());
    }
    if let Some(ref glossary) = source.glossary {
        graph.glossary = glossary.clone();
    }
    if let Some(ref allow) = source.allow_refs {
        graph.allow = allow.clone();
    }
}

fn validate_ranges(ranges: Vec<[u32; 2]>) -> io::Result<Vec<(u32, u32)>> {
    let mut validated = Vec::with_capacity(ranges.len());
    for [start, end] in ranges {
        if start > end || end > MAX_UNICODE_SCALAR {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid ascii_allow_ranges entry [{start}, {end}]"),
            ));
        }
        validated.push((start, end));
    }
    Ok(validated)
}

fn validate_categories(categories: Vec<String>) -> io::Result<Vec<String>> {
    for category in &categories {
        if !VALID_UNICODE_CATEGORIES.contains(&category.as_str()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid Unicode general category '{category}' in ascii_allow_categories"),
            ));
        }
    }
    Ok(categories)
}
