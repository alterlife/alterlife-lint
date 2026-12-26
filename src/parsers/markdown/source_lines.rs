use std::ops::Range as ByteRange;

pub(super) struct LineSlice<'a> {
    pub number: usize,
    pub start: usize,
    pub end: usize,
    pub text: &'a str,
}

pub(super) fn split_lines_with_offsets(source: &str) -> Vec<LineSlice<'_>> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut number = 1usize;
    let bytes = source.as_bytes();
    while start < source.len() {
        let newline_offset = bytes[start..].iter().position(|&byte| byte == b'\n');
        let raw_end = newline_offset.map_or(source.len(), |offset| start + offset);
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
        match newline_offset {
            Some(_) => {
                start = raw_end + 1;
                number += 1;
            }
            None => break,
        }
    }
    lines
}

pub(super) fn advance_past_newline(source: &str, index: usize) -> usize {
    let bytes = source.as_bytes();
    if bytes.get(index) == Some(&b'\r') && bytes.get(index + 1) == Some(&b'\n') {
        index + 2
    } else if bytes.get(index) == Some(&b'\n') {
        index + 1
    } else {
        index
    }
}

pub(super) fn is_inside_any_range(offset: usize, ranges: &[ByteRange<usize>]) -> bool {
    ranges
        .iter()
        .any(|range| offset >= range.start && offset < range.end)
}

pub(super) fn is_range_covered(target: &ByteRange<usize>, ranges: &[ByteRange<usize>]) -> bool {
    ranges
        .iter()
        .any(|range| target.start >= range.start && target.end <= range.end)
}

pub(super) fn has_overlapping_range(target: ByteRange<usize>, ranges: &[ByteRange<usize>]) -> bool {
    ranges
        .iter()
        .any(|range| target.start < range.end && range.start < target.end)
}

pub(super) fn strip_ranges_from_slice(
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

pub(super) fn strip_angle_brackets(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or(trimmed)
        .to_string()
}

pub(super) fn byte_offset_to_line_column(source: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = byte_offset.min(source.len());
    let prefix = &source[..clamped];
    let line = prefix.bytes().filter(|&byte| byte == b'\n').count() + 1;
    let column = match prefix.rfind('\n') {
        Some(newline_index) => clamped - newline_index,
        None => clamped + 1,
    };
    (line, column)
}
