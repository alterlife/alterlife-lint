use std::ops::Range as ByteRange;
use std::sync::OnceLock;

use regex::Regex;

use super::source_lines::{is_inside_any_range, split_lines_with_offsets, LineSlice};
use super::{CitationSpan, TextSpan};

const CITATION_PATTERN: &str = r"([a-zA-Z0-9_\-./]+\.[a-zA-Z0-9_]+):(\d+)(?:-(\d+))?";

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
            collect_line_citations(
                &line,
                regex,
                excluded_byte_ranges,
                code_span_ranges,
                &mut citations,
            );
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
    excluded_byte_ranges: &[ByteRange<usize>],
    code_span_ranges: &[ByteRange<usize>],
    out: &mut Vec<CitationSpan>,
) {
    for found in regex.captures_iter(line.text) {
        let Some(full) = found.get(0) else {
            continue;
        };
        let match_offset = line.start + full.start();
        if is_inside_any_range(match_offset, excluded_byte_ranges)
            || is_inside_any_range(match_offset, code_span_ranges)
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
        .char_indices()
        .rev()
        .find(|&(_, character)| character.is_whitespace() || matches!(character, '(' | '[' | '<'))
        .map_or(0, |(index, character)| index + character.len_utf8());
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
