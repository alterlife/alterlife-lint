use std::ops::Range as ByteRange;

use tree_sitter::Node;

use super::source_lines::{advance_past_newline, split_lines_with_offsets};
use super::FrontmatterBlock;

pub(super) fn extract_frontmatter(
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

fn detect_fallback_frontmatter(
    source: &str,
) -> (Option<FrontmatterBlock>, Option<ByteRange<usize>>) {
    let lines = split_lines_with_offsets(source);
    let Some(first) = lines.first() else {
        return (None, None);
    };
    if first.text.trim_end() != "---" {
        return (None, None);
    }
    let body_start = advance_past_newline(source, first.end);
    for line in lines.iter().skip(1) {
        let trimmed = line.text.trim_end();
        if trimmed == "---" || trimmed == "..." {
            let raw = source[body_start..line.start].to_string();
            let block_end = advance_past_newline(source, line.end);
            return (
                Some(FrontmatterBlock {
                    raw,
                    closed: true,
                    start_line: 1,
                }),
                Some(0..block_end),
            );
        }
    }
    (
        Some(FrontmatterBlock {
            raw: source[body_start..].to_string(),
            closed: false,
            start_line: 1,
        }),
        Some(0..source.len()),
    )
}

fn strip_frontmatter_delimiters(slice: &str) -> String {
    let lines = split_lines_with_offsets(slice);
    if lines.is_empty() {
        return String::new();
    }
    let start_index = usize::from(lines[0].text.trim_end() == "---");
    let end_index = if lines.len() > start_index {
        let last_trimmed = lines[lines.len() - 1].text.trim_end();
        if last_trimmed == "---" || last_trimmed == "..." {
            lines.len() - 1
        } else {
            lines.len()
        }
    } else {
        start_index
    };
    if start_index >= end_index {
        return String::new();
    }
    slice[lines[start_index].start..lines[end_index - 1].end].to_string()
}
