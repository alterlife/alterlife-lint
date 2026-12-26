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
    let (Some(first), Some(second)) = (lines.first(), lines.get(1)) else {
        return (None, None);
    };
    if first.text.trim_end() != "---" || !is_yaml_frontmatter_line(second.text) {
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

fn is_yaml_frontmatter_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty()
        || trimmed.starts_with('#')
        || trimmed.starts_with('>')
        || trimmed.starts_with("```")
        || trimmed.starts_with("~~~")
        || trimmed.starts_with("---")
        || trimmed.starts_with("...")
    {
        return false;
    }
    let Some((raw_key, _)) = trimmed.split_once(':') else {
        return false;
    };
    let key = raw_key.trim_end();
    is_valid_yaml_key(key)
}

fn is_valid_yaml_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphanumeric() || first == '_') {
        return false;
    }
    chars.all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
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
