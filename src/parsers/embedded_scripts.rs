use std::ops::Range;

use super::{ParserKind, SourceUnit};

const SCRIPT_OPEN_PREFIX: &str = "<script";
const SCRIPT_CLOSE_TAG: &str = "</script>";

pub const MARKUP_EXTENSIONS: &[&str] = &["astro", "svelte"];

pub fn is_markup_extension(extension: &str) -> bool {
    MARKUP_EXTENSIONS.contains(&extension)
}

/// Extracts Astro frontmatter and executable `<script>` spans from `.astro` / `.svelte` files.
pub fn extract_embedded_units(extension: &str, source: &str) -> Vec<SourceUnit> {
    extract_embedded_units_with_spans(extension, source)
        .into_iter()
        .map(|(unit, _span)| unit)
        .collect()
}

pub type EmbeddedUnitSpan = (SourceUnit, Range<usize>);

/// Extracts embedded units together with the byte range of each unit's code in `source`.
pub fn extract_embedded_units_with_spans(extension: &str, source: &str) -> Vec<EmbeddedUnitSpan> {
    let mut units = Vec::new();
    let mut scan_start = 0;
    if extension == "astro" {
        if let Some((frontmatter, span, end_offset)) = extract_astro_frontmatter(source) {
            units.push((frontmatter, span));
            scan_start = end_offset;
        }
    }
    if is_markup_extension(extension) {
        units.extend(extract_script_tags(
            source,
            scan_start,
            extension == "astro",
        ));
    }
    units
}

fn extract_astro_frontmatter(source: &str) -> Option<(SourceUnit, Range<usize>, usize)> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end_matches(['\r', '\n']) != "---" {
        return None;
    }
    let mut offset = first.len();
    for line in lines {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            let span = first.len()..offset;
            let unit = SourceUnit {
                kind: ParserKind::TypeScript,
                code: source[span.clone()].to_string(),
                line_offset: 1,
            };
            return Some((unit, span, offset + line.len()));
        }
        offset += line.len();
    }
    None
}

fn extract_script_tags(source: &str, scan_start: usize, default_ts: bool) -> Vec<EmbeddedUnitSpan> {
    let mut units = Vec::new();
    let lower = source.to_ascii_lowercase();
    let mut cursor = scan_start;

    while let Some((next_cursor, maybe_unit)) = next_script_unit(source, &lower, cursor, default_ts)
    {
        cursor = next_cursor;
        if let Some(unit) = maybe_unit {
            units.push(unit);
        }
    }
    units
}

fn next_script_unit(
    source: &str,
    lower: &str,
    search_from: usize,
    default_ts: bool,
) -> Option<(usize, Option<EmbeddedUnitSpan>)> {
    let open_start = search_from + lower[search_from..].find(SCRIPT_OPEN_PREFIX)?;
    let after_prefix = open_start + SCRIPT_OPEN_PREFIX.len();
    if !is_tag_boundary(source.as_bytes().get(after_prefix).copied()) {
        return Some((after_prefix, None));
    }
    let tag_end = open_start + source[open_start..].find('>')?;
    let body_start = tag_end + 1;
    let close_start = find_script_close(lower.as_bytes(), body_start)?;
    let next_cursor = close_start + SCRIPT_CLOSE_TAG.len();

    let Some(kind) = resolve_script_tag_kind(&lower[open_start..=tag_end], default_ts) else {
        return Some((next_cursor, None));
    };
    let line_offset = source[..body_start]
        .bytes()
        .filter(|&byte| byte == b'\n')
        .count();
    let span = body_start..close_start;
    let unit = SourceUnit {
        kind,
        code: source[span.clone()].to_string(),
        line_offset,
    };
    Some((next_cursor, Some((unit, span))))
}

fn is_tag_boundary(byte: Option<u8>) -> bool {
    byte.is_some_and(|character| character == b'>' || character.is_ascii_whitespace())
}

fn resolve_script_tag_kind(open_tag: &str, default_ts: bool) -> Option<ParserKind> {
    if has_html_attribute(open_tag, "src") {
        return None;
    }
    if let Some(type_val) = read_html_attribute(open_tag, "type") {
        if !is_executable_script_type(type_val) {
            return None;
        }
    }
    if default_ts || read_html_attribute(open_tag, "lang") == Some("ts") {
        return Some(ParserKind::TypeScript);
    }
    Some(ParserKind::JavaScript)
}

fn has_html_attribute(open_tag: &str, name: &str) -> bool {
    open_tag.match_indices(name).any(|(offset, _)| {
        let before_ok = offset > 0 && open_tag.as_bytes()[offset - 1].is_ascii_whitespace();
        let after = open_tag[offset + name.len()..].trim_start();
        before_ok && (after.is_empty() || after.starts_with('='))
    })
}

fn read_html_attribute<'a>(open_tag: &'a str, name: &str) -> Option<&'a str> {
    for (offset, _) in open_tag.match_indices(name) {
        if offset == 0 || !open_tag.as_bytes()[offset - 1].is_ascii_whitespace() {
            continue;
        }
        let after_name = open_tag[offset + name.len()..].trim_start();
        let Some(after_eq) = after_name.strip_prefix('=') else {
            continue;
        };
        if let Some(attr_value) = parse_attr_value(after_eq.trim_start()) {
            return Some(attr_value);
        }
    }
    None
}

fn parse_attr_value(raw: &str) -> Option<&str> {
    if let Some(quote) = raw
        .as_bytes()
        .first()
        .filter(|&&byte| byte == b'"' || byte == b'\'')
    {
        let rest = &raw[1..];
        let end = rest.find(*quote as char)?;
        return Some(rest[..end].trim());
    }
    raw.split(|character: char| character.is_ascii_whitespace() || character == '>')
        .next()
}

fn is_executable_script_type(type_val: &str) -> bool {
    matches!(
        type_val,
        "" | "text/javascript"
            | "application/javascript"
            | "module"
            | "text/typescript"
            | "application/typescript"
    )
}

fn find_script_close(lower_bytes: &[u8], start: usize) -> Option<usize> {
    let close_bytes = SCRIPT_CLOSE_TAG.as_bytes();
    let mut index = start;
    while index < lower_bytes.len() {
        if let Some(next_index) = skip_string_or_comment(lower_bytes, index) {
            index = next_index;
            continue;
        }
        if lower_bytes[index..].starts_with(close_bytes) {
            return Some(index);
        }
        index += 1;
    }
    let relative_offset = lower_bytes[start..]
        .windows(close_bytes.len())
        .position(|window| window == close_bytes)?;
    Some(start + relative_offset)
}

fn skip_string_or_comment(bytes: &[u8], index: usize) -> Option<usize> {
    let byte = bytes[index];
    if matches!(byte, b'\'' | b'"' | b'`') {
        return Some(scan_quoted(bytes, index + 1, byte, byte == b'`'));
    }
    if bytes[index..].starts_with(b"//") {
        return Some(scan_until(bytes, index + 2, b"\n"));
    }
    if bytes[index..].starts_with(b"/*") {
        return Some(scan_until(bytes, index + 2, b"*/"));
    }
    None
}

fn scan_quoted(bytes: &[u8], mut index: usize, quote: u8, allow_newline: bool) -> usize {
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'\\' {
            index += 2;
            continue;
        }
        if byte == quote || (!allow_newline && byte == b'\n') {
            return index + 1;
        }
        index += 1;
    }
    bytes.len()
}

fn scan_until(bytes: &[u8], mut index: usize, needle: &[u8]) -> usize {
    while index < bytes.len() {
        if bytes[index..].starts_with(needle) {
            return index + needle.len();
        }
        index += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_astro_frontmatter_and_executable_scripts_ignoring_non_code_tags() {
        let source = "\
---
const title = '<script>ignored</script>';
---
<scripts>skip me</scripts>
<script src=\"/external.js\"></script>
<script type=\"application/json\">{\"a\":1}</script>
<script>
const rx = /['\"]/;
const label = \"</script>\";
</script>
";
        let units = extract_embedded_units("astro", source);
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].kind, ParserKind::TypeScript);
        assert_eq!(units[0].line_offset, 1);
        assert!(units[0].code.contains("const title"));
        assert_eq!(units[1].kind, ParserKind::TypeScript);
        assert_eq!(units[1].line_offset, 6);
        assert!(units[1].code.contains("const rx"));
        assert!(units[1].code.contains("const label"));
    }

    #[test]
    fn selects_ts_or_js_dialect_for_svelte_scripts() {
        let source = "\
<script>
let count = 1;
</script>
<script lang=\"ts\">
const doubled: number = count * 2;
</script>
";
        let units = extract_embedded_units("svelte", source);
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].kind, ParserKind::JavaScript);
        assert_eq!(units[1].kind, ParserKind::TypeScript);
    }
}
