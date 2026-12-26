use std::ops::Range as ByteRange;
use std::sync::OnceLock;

use regex::Regex;

use super::source_lines::{is_inside_any_range, split_lines_with_offsets, LineSlice};
use super::{CitationSpan, TextSpan};

const LINE_REF_PATTERN: &str = r"([a-zA-Z0-9_\-./@+]+):(\d+)(?:-(\d+))?";
const LINK_ANCHOR_PATTERN: &str = r"^([^#\s]+)#L(\d+)(?:-L?(\d+))?$";
const KNOWN_EXTENSIONLESS_FILES: &[&str] = &[
    "Makefile",
    "Dockerfile",
    "Containerfile",
    "Justfile",
    "Jenkinsfile",
    "Procfile",
    "Rakefile",
    "Gemfile",
    "LICENSE",
    "NOTICE",
];

pub(super) fn extract_citations(
    source: &str,
    excluded_byte_ranges: &[ByteRange<usize>],
    code_span_ranges: &[ByteRange<usize>],
    inline_code: &[TextSpan],
    links: &[TextSpan],
) -> Vec<CitationSpan> {
    let line_regex = line_ref_regex();
    let mut citations = Vec::new();
    for line in split_lines_with_offsets(source) {
        if !is_inside_any_range(line.start, excluded_byte_ranges) {
            collect_line_citations(
                &line,
                line_regex,
                excluded_byte_ranges,
                code_span_ranges,
                &mut citations,
            );
        }
    }
    for span in inline_code {
        collect_inline_citations(span, line_regex, &mut citations);
    }
    collect_link_anchor_citations(links, &mut citations);
    citations.sort_by_key(|citation| (citation.line, citation.column));
    citations.dedup();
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

fn collect_link_anchor_citations(links: &[TextSpan], out: &mut Vec<CitationSpan>) {
    let anchor_regex = link_anchor_regex();
    for link in links {
        if link.text.contains("://") {
            continue;
        }
        let Some(captures) = anchor_regex.captures(&link.text) else {
            continue;
        };
        if let Some(citation) = build_citation(&captures, link.line, link.column) {
            out.push(citation);
        }
    }
}

fn build_citation(
    captures: &regex::Captures<'_>,
    line: usize,
    column: usize,
) -> Option<CitationSpan> {
    let target = captures.get(1)?.as_str();
    if !is_supported_target(target) {
        return None;
    }
    let start_line = captures.get(2)?.as_str().parse::<usize>().ok()?;
    let end_line = match captures.get(3) {
        Some(end_match) => Some(end_match.as_str().parse::<usize>().ok()?),
        None => None,
    };
    Some(CitationSpan {
        target: target.to_string(),
        start_line,
        end_line,
        line,
        column,
    })
}

fn is_supported_target(target: &str) -> bool {
    if target.contains('/') {
        return target
            .rsplit('/')
            .next()
            .is_some_and(|segment| !segment.is_empty());
    }
    if KNOWN_EXTENSIONLESS_FILES.contains(&target) {
        return true;
    }
    target
        .rsplit_once('.')
        .is_some_and(|(stem, extension)| !stem.is_empty() && !extension.is_empty())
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

fn line_ref_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| match Regex::new(LINE_REF_PATTERN) {
        Ok(compiled) => compiled,
        Err(error) => panic!("Invalid built-in line reference regex: {error}"),
    })
}

fn link_anchor_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| match Regex::new(LINK_ANCHOR_PATTERN) {
        Ok(compiled) => compiled,
        Err(error) => panic!("Invalid built-in link anchor regex: {error}"),
    })
}
