mod text;

use std::ops::Range as ByteRange;

use tree_sitter::{Node, Parser, Range as TsRange, Tree};
use tree_sitter_md::{INLINE_LANGUAGE, LANGUAGE};

use text::{
    build_prose_lines, detect_fallback_frontmatter, extract_citations, is_inside_any_range,
    strip_angle_brackets, strip_frontmatter_delimiters,
};

pub const MARKDOWN_EXTENSIONS: &[&str] = &["md"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmatterBlock {
    pub raw: String,
    pub closed: bool,
    pub start_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSpan {
    pub line: usize,
    pub column: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitationSpan {
    pub target: String,
    pub start_line: usize,
    pub end_line: Option<usize>,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownDocument {
    pub frontmatter: Option<FrontmatterBlock>,
    pub prose_lines: Vec<TextSpan>,
    pub headings: Vec<TextSpan>,
    pub inline_code: Vec<TextSpan>,
    pub links: Vec<TextSpan>,
    pub citations: Vec<CitationSpan>,
}

struct InlineContentTarget {
    ranges: Vec<TsRange>,
    is_heading: bool,
}

struct BlockExtraction {
    frontmatter: Option<FrontmatterBlock>,
    excluded_byte_ranges: Vec<ByteRange<usize>>,
    heading_nodes: Vec<(usize, usize, Option<ByteRange<usize>>)>,
    inline_targets: Vec<InlineContentTarget>,
    links: Vec<TextSpan>,
}

struct InlineExtraction {
    code_span_ranges: Vec<ByteRange<usize>>,
    inline_code: Vec<TextSpan>,
    links: Vec<TextSpan>,
    heading_texts: Vec<(ByteRange<usize>, String)>,
}

pub fn is_markdown_extension(extension: &str) -> bool {
    MARKDOWN_EXTENSIONS.contains(&extension)
}

pub fn parse_markdown(source: &str) -> MarkdownDocument {
    let bytes = source.as_bytes();
    let Some(block_tree) = parse_block_tree(source) else {
        return MarkdownDocument::default();
    };
    let blocks = extract_blocks(&block_tree, source, bytes);
    let inline = extract_inlines(&blocks.inline_targets, source, bytes);
    let prose_lines = build_prose_lines(
        source,
        &blocks.excluded_byte_ranges,
        &inline.code_span_ranges,
    );
    let headings = assemble_headings(&blocks.heading_nodes, &inline.heading_texts, source);
    let mut links = blocks.links;
    links.extend(inline.links);
    links.sort_by_key(|span| (span.line, span.column));
    let citations = extract_citations(
        source,
        &blocks.excluded_byte_ranges,
        &inline.code_span_ranges,
        &inline.inline_code,
    );
    MarkdownDocument {
        frontmatter: blocks.frontmatter,
        prose_lines,
        headings,
        inline_code: inline.inline_code,
        links,
        citations,
    }
}

fn parse_block_tree(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&LANGUAGE.into()).ok()?;
    parser.parse(source, None)
}

fn extract_blocks(block_tree: &Tree, source: &str, bytes: &[u8]) -> BlockExtraction {
    let root = block_tree.root_node();
    let (frontmatter, excluded_frontmatter) = extract_frontmatter(root, source);
    let mut extraction = BlockExtraction {
        frontmatter,
        excluded_byte_ranges: excluded_frontmatter.into_iter().collect(),
        heading_nodes: Vec::new(),
        inline_targets: Vec::new(),
        links: Vec::new(),
    };
    walk_block_node(root, bytes, &mut extraction);
    extraction
}

fn extract_frontmatter(
    root: Node<'_>,
    source: &str,
) -> (Option<FrontmatterBlock>, Option<ByteRange<usize>>) {
    let mut cursor = root.walk();
    if let Some(first) = root.named_children(&mut cursor).next() {
        if first.kind() == "minus_metadata" {
            let slice = &source[first.start_byte()..first.end_byte()];
            return (
                Some(FrontmatterBlock {
                    raw: strip_frontmatter_delimiters(slice),
                    closed: true,
                    start_line: first.start_position().row + 1,
                }),
                Some(first.start_byte()..first.end_byte()),
            );
        }
    }
    detect_fallback_frontmatter(source)
}

fn walk_block_node(node: Node<'_>, bytes: &[u8], out: &mut BlockExtraction) {
    let range = node.start_byte()..node.end_byte();
    if is_inside_any_range(range.start, &out.excluded_byte_ranges) {
        return;
    }
    if is_consumed_block(node, bytes, out) {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_block_node(child, bytes, out);
    }
}

fn is_consumed_block(node: Node<'_>, bytes: &[u8], out: &mut BlockExtraction) -> bool {
    let range = node.start_byte()..node.end_byte();
    match node.kind() {
        "minus_metadata" | "fenced_code_block" | "indented_code_block" => {
            out.excluded_byte_ranges.push(range);
            true
        }
        "atx_heading" | "setext_heading" => {
            let content_range = node
                .child_by_field_name("heading_content")
                .map(|child| child.start_byte()..child.end_byte());
            out.heading_nodes.push((
                node.start_position().row + 1,
                node.start_position().column + 1,
                content_range,
            ));
            false
        }
        "link_destination" => {
            if let Ok(raw) = node.utf8_text(bytes) {
                out.links.push(TextSpan {
                    line: node.start_position().row + 1,
                    column: node.start_position().column + 1,
                    text: strip_angle_brackets(raw),
                });
            }
            true
        }
        "inline" | "pipe_table_cell" => {
            let ranges = inline_included_ranges(node);
            if !ranges.is_empty() {
                let is_heading = node.parent().is_some_and(|parent| {
                    matches!(parent.kind(), "atx_heading" | "setext_heading")
                });
                out.inline_targets
                    .push(InlineContentTarget { ranges, is_heading });
            }
            true
        }
        _ => false,
    }
}

fn inline_included_ranges(node: Node<'_>) -> Vec<TsRange> {
    let mut ranges = Vec::new();
    let mut current_start_byte = node.start_byte();
    let mut current_start_point = node.start_position();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() != "block_continuation" {
            continue;
        }
        if child.start_byte() > current_start_byte {
            ranges.push(TsRange {
                start_byte: current_start_byte,
                end_byte: child.start_byte(),
                start_point: current_start_point,
                end_point: child.start_position(),
            });
        }
        current_start_byte = child.end_byte();
        current_start_point = child.end_position();
    }
    if node.end_byte() > current_start_byte {
        ranges.push(TsRange {
            start_byte: current_start_byte,
            end_byte: node.end_byte(),
            start_point: current_start_point,
            end_point: node.end_position(),
        });
    }
    ranges
}

fn extract_inlines(
    targets: &[InlineContentTarget],
    source: &str,
    bytes: &[u8],
) -> InlineExtraction {
    let mut extraction = InlineExtraction {
        code_span_ranges: Vec::new(),
        inline_code: Vec::new(),
        links: Vec::new(),
        heading_texts: Vec::new(),
    };
    let mut parser = Parser::new();
    if parser.set_language(&INLINE_LANGUAGE.into()).is_err() {
        return extraction;
    }
    for target in targets {
        if parser.set_included_ranges(&target.ranges).is_err() {
            continue;
        }
        let Some(tree) = parser.parse(source, None) else {
            continue;
        };
        let root = tree.root_node();
        walk_inline_node(root, bytes, &mut extraction);
        if target.is_heading {
            if let (Some(first), Some(last)) = (target.ranges.first(), target.ranges.last()) {
                let range = first.start_byte..last.end_byte;
                let plain = collect_plain_inline_text(root, source, range.clone());
                extraction
                    .heading_texts
                    .push((range, plain.trim().to_string()));
            }
        }
    }
    extraction
        .code_span_ranges
        .sort_by_key(|range| (range.start, range.end));
    extraction
}

fn walk_inline_node(node: Node<'_>, bytes: &[u8], out: &mut InlineExtraction) {
    match node.kind() {
        "code_span" => {
            out.code_span_ranges
                .push(node.start_byte()..node.end_byte());
            out.inline_code.push(TextSpan {
                line: node.start_position().row + 1,
                column: node.start_position().column + 1,
                text: extract_code_span_text(node, bytes),
            });
            return;
        }
        "link_destination" => {
            if let Ok(raw) = node.utf8_text(bytes) {
                out.links.push(TextSpan {
                    line: node.start_position().row + 1,
                    column: node.start_position().column + 1,
                    text: strip_angle_brackets(raw),
                });
            }
            return;
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_inline_node(child, bytes, out);
    }
}

fn extract_code_span_text(node: Node<'_>, bytes: &[u8]) -> String {
    let mut delimiters = Vec::new();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "code_span_delimiter" {
            delimiters.push((child.start_byte(), child.end_byte()));
        }
    }
    let (inner_start, inner_end) = match (delimiters.first(), delimiters.last()) {
        (Some(&(_, first_end)), Some(&(last_start, _))) if first_end <= last_start => {
            (first_end, last_start)
        }
        _ => (node.start_byte(), node.end_byte()),
    };
    let slice = bytes
        .get(inner_start..inner_end)
        .and_then(|raw| std::str::from_utf8(raw).ok())
        .unwrap_or("");
    let normalized = slice.replace(['\r', '\n'], " ");
    if normalized.len() >= 2
        && normalized.starts_with(' ')
        && normalized.ends_with(' ')
        && normalized.bytes().any(|byte| byte != b' ')
    {
        normalized[1..normalized.len() - 1].to_string()
    } else {
        normalized
    }
}

fn collect_plain_inline_text(root: Node<'_>, source: &str, full_range: ByteRange<usize>) -> String {
    let mut skipped = Vec::new();
    collect_heading_skipped_ranges(root, &mut skipped);
    skipped.sort_by_key(|range| (range.start, range.end));
    let mut output = String::new();
    let mut cursor = full_range.start;
    for skip in skipped {
        if skip.end <= cursor || skip.start >= full_range.end {
            continue;
        }
        let slice_end = skip.start.min(full_range.end);
        if slice_end > cursor {
            output.push_str(&source[cursor..slice_end]);
        }
        cursor = cursor.max(skip.end);
    }
    if cursor < full_range.end {
        output.push_str(&source[cursor..full_range.end]);
    }
    output
}

fn collect_heading_skipped_ranges(node: Node<'_>, skipped: &mut Vec<ByteRange<usize>>) {
    if matches!(
        node.kind(),
        "code_span_delimiter"
            | "emphasis_delimiter"
            | "strikethrough_delimiter"
            | "block_continuation"
    ) {
        skipped.push(node.start_byte()..node.end_byte());
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_heading_skipped_ranges(child, skipped);
    }
}

fn assemble_headings(
    heading_nodes: &[(usize, usize, Option<ByteRange<usize>>)],
    heading_texts: &[(ByteRange<usize>, String)],
    source: &str,
) -> Vec<TextSpan> {
    heading_nodes
        .iter()
        .map(|&(line, column, ref maybe_range)| {
            let content = match maybe_range {
                Some(content_range) => heading_texts
                    .iter()
                    .find(|(range, _)| {
                        range.start >= content_range.start && range.end <= content_range.end
                    })
                    .map(|(_, plain)| plain.clone())
                    .unwrap_or_else(|| {
                        source[content_range.start..content_range.end]
                            .trim()
                            .to_string()
                    }),
                None => String::new(),
            };
            TextSpan {
                line,
                column,
                text: content,
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
