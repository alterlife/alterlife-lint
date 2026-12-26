use std::ops::Range as ByteRange;
use std::sync::OnceLock;

use regex::Regex;

use super::{CitationSpan, FrontmatterBlock, TextSpan};

const CITATION_PATTERN: &str = r"([a-zA-Z0-9_\-./]+\.[a-zA-Z0-9_]+):(\d+)(?:-(\d+))?";

struct LineSlice<'a> {
    number: usize,
    start: usize,
    end: usize,
    text: &'a str,
}

pub(super) fn detect_fallback_frontmatter(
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

pub(super) fn strip_frontmatter_delimiters(slice: &str) -> String {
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

pub(super) fn build_prose_lines(
    source: &str,
    excluded_byte_ranges: &[ByteRange<usize>],
    code_span_ranges: &[ByteRange<usize>],
) -> Vec<TextSpan> {
    let mut lines = Vec::new();
    for line in split_lines_with_offsets(source) {
        let overlaps = has_overlapping_range(
            line.start..line.end.max(line.start + 1),
            excluded_byte_ranges,
        );
        if is_inside_any_range(line.start, excluded_byte_ranges)
            || (overlaps && !line.text.is_empty())
        {
            continue;
        }
        let text = strip_ranges_from_slice(line.text, line.start, code_span_ranges);
        lines.push(TextSpan {
            line: line.number,
            column: 1,
            text,
        });
    }
    lines
}

pub(super) fn extract_citations(
    source: &str,
    excluded_byte_ranges: &[ByteRange<usize>],
    code_span_ranges: &[ByteRange<usize>],
    inline_code: &[TextSpan],
) -> Vec<CitationSpan> {
    let regex = citation_regex();
    let mut citations = Vec::new();
    for line in split_lines_with_offsets(source) {
        if !is_inside_any_range(line.start, excluded_byte_ranges) {
            collect_line_citations(&line, regex, code_span_ranges, &mut citations);
        }
    }
    for span in inline_code {
        collect_inline_citations(span, regex, &mut citations);
    }
    citations.sort_by_key(|citation| (citation.line, citation.column));
    citations
}

fn collect_line_citations(
    line: &LineSlice<'_>,
    regex: &Regex,
    code_span_ranges: &[ByteRange<usize>],
    out: &mut Vec<CitationSpan>,
) {
    for found in regex.captures_iter(line.text) {
        let Some(full) = found.get(0) else {
            continue;
        };
        if is_inside_any_range(line.start + full.start(), code_span_ranges)
            || !has_valid_citation_prefix(line.text, full.start())
        {
            continue;
        }
        if let Some(citation) = build_citation(&found, line.number, full.start() + 1) {
            out.push(citation);
        }
    }
}

fn collect_inline_citations(span: &TextSpan, regex: &Regex, out: &mut Vec<CitationSpan>) {
    for found in regex.captures_iter(&span.text) {
        let Some(full) = found.get(0) else {
            continue;
        };
        if !has_valid_citation_prefix(&span.text, full.start()) {
            continue;
        }
        if let Some(citation) = build_citation(&found, span.line, span.column + full.start()) {
            out.push(citation);
        }
    }
}

pub(super) fn strip_angle_brackets(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or(trimmed)
        .to_string()
}

pub(super) fn is_inside_any_range(offset: usize, ranges: &[ByteRange<usize>]) -> bool {
    ranges
        .iter()
        .any(|range| offset >= range.start && offset < range.end)
}

fn has_overlapping_range(target: ByteRange<usize>, ranges: &[ByteRange<usize>]) -> bool {
    ranges
        .iter()
        .any(|range| target.start < range.end && range.start < target.end)
}

fn strip_ranges_from_slice(
    slice: &str,
    slice_start: usize,
    removed_ranges: &[ByteRange<usize>],
) -> String {
    let slice_end = slice_start + slice.len();
    let mut output = String::with_capacity(slice.len());
    let mut cursor = slice_start;
    for range in removed_ranges {
        if range.end <= cursor || range.start >= slice_end {
            continue;
        }
        let keep_end = range.start.min(slice_end);
        if keep_end > cursor {
            output.push_str(&slice[(cursor - slice_start)..(keep_end - slice_start)]);
        }
        cursor = cursor.max(range.end);
    }
    if cursor < slice_end {
        output.push_str(&slice[(cursor - slice_start)..]);
    }
    output
}

fn build_citation(
    captures: &regex::Captures<'_>,
    line: usize,
    column: usize,
) -> Option<CitationSpan> {
    let target = captures.get(1)?.as_str().to_string();
    let start_line = captures.get(2)?.as_str().parse::<usize>().ok()?;
    let end_line = match captures.get(3) {
        Some(end_match) => Some(end_match.as_str().parse::<usize>().ok()?),
        None => None,
    };
    Some(CitationSpan {
        target,
        start_line,
        end_line,
        line,
        column,
    })
}

fn has_valid_citation_prefix(text: &str, match_start: usize) -> bool {
    if match_start > 0 {
        let previous_byte = text.as_bytes()[match_start - 1];
        if previous_byte.is_ascii_alphanumeric() || previous_byte == b'_' || previous_byte == b'/' {
            return false;
        }
    }
    let prefix = &text[..match_start];
    let token_start = prefix
        .rfind(|character: char| {
            character.is_whitespace() || character == '(' || character == '[' || character == '<'
        })
        .map_or(0, |index| index + 1);
    !prefix[token_start..].contains("://")
        && !(prefix.ends_with(':') && text[match_start..].starts_with("//"))
}

fn citation_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| match Regex::new(CITATION_PATTERN) {
        Ok(compiled) => compiled,
        Err(error) => panic!("Invalid built-in citation regex: {error}"),
    })
}

fn split_lines_with_offsets(source: &str) -> Vec<LineSlice<'_>> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut number = 1usize;
    let bytes = source.as_bytes();
    while start < source.len() {
        let rel_newline = bytes[start..].iter().position(|&byte| byte == b'\n');
        let raw_end = rel_newline.map_or(source.len(), |offset| start + offset);
        let text_end = if raw_end > start && bytes[raw_end - 1] == b'\r' {
            raw_end - 1
        } else {
            raw_end
        };
        lines.push(LineSlice {
            number,
            start,
            end: text_end,
            text: &source[start..text_end],
        });
        match rel_newline {
            Some(_) => {
                start = raw_end + 1;
                number += 1;
            }
            None => break,
        }
    }
    lines
}

fn advance_past_newline(source: &str, index: usize) -> usize {
    let bytes = source.as_bytes();
    if bytes.get(index) == Some(&b'\r') && bytes.get(index + 1) == Some(&b'\n') {
        index + 2
    } else if bytes.get(index) == Some(&b'\n') {
        index + 1
    } else {
        index
    }
}
