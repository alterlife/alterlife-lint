use crate::lint::rule_registry::{LintEvent, Rule, RuleContext, RuleMeta, Subscriptions};
use crate::lint::{Diagnostic, LintSession, SourcePos};

const ASCII_IDS: &[&str] = &["text/ascii"];
const MAX_FILE_LINES_IDS: &[&str] = &["text/max-file-lines"];

pub static ASCII_RULE: AsciiRule = AsciiRule;
pub static MAX_FILE_LINES_RULE: MaxFileLinesRule = MaxFileLinesRule;

pub struct AsciiRule;

impl Rule for AsciiRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: ASCII_IDS,
            skip_in_test_scope: false,
        }
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            file: true,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::File(file_event) = event else {
            return;
        };
        let allow_doc_unicode = context.file_config.allow_doc_unicode;
        check_ascii(file_event.content, allow_doc_unicode, context, out);
    }
}

pub struct MaxFileLinesRule;

impl Rule for MaxFileLinesRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: MAX_FILE_LINES_IDS,
            skip_in_test_scope: true,
        }
    }

    fn subscriptions(&self) -> Subscriptions {
        Subscriptions {
            file: true,
            ..Subscriptions::none()
        }
    }

    fn on_event(&self, event: LintEvent<'_>, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let LintEvent::File(file_event) = event else {
            return;
        };
        if !context.file_config.check_max_file_lines {
            return;
        }
        let mut session =
            LintSession::with_resolved(context.config, file_event.path, context.file_config);
        check_file_line_limit(file_event.content, &mut session);
        out.extend(session.diagnostics);
    }
}

pub fn check_file_line_limit(content: &str, session: &mut LintSession<'_>) {
    let active = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    let max_lines = session.config.limits.max_file_lines;
    if active > max_lines {
        session.emit(
            SourcePos { line: 1, column: 1 },
            "text/max-file-lines",
            format!("File has {active} non-blank lines (max {max_lines})"),
        );
    }
}

fn is_base_emoji(character: char) -> bool {
    let codepoint = character as u32;
    matches!(
        codepoint,
        0x2600..=0x27BF
            | 0x1F300..=0x1F3FA
            | 0x1F400..=0x1F6FF
            | 0x1F780..=0x1F7FF
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
    )
}

fn is_skin_tone_modifier(character: char) -> bool {
    matches!(character as u32, 0x1F3FB..=0x1F3FF)
}

fn is_regional_indicator(character: char) -> bool {
    matches!(character as u32, 0x1F1E6..=0x1F1FF)
}

fn is_doc_symbol(character: char) -> bool {
    matches!(
        character as u32,
        0x2190..=0x21FF | 0x2500..=0x257F | 0x2580..=0x259F | 0x25A0..=0x25FF | 0x2800..=0x28FF
    )
}

fn emoji_atom_len(chars: &[(usize, char)], start: usize) -> usize {
    let Some(&(_, first)) = chars.get(start) else {
        return 0;
    };
    if is_base_emoji(first) {
        let mut len = 1;
        if chars
            .get(start + len)
            .is_some_and(|&(_, next)| is_skin_tone_modifier(next))
        {
            len += 1;
        }
        if chars
            .get(start + len)
            .is_some_and(|&(_, next)| next == '\u{FE0F}')
        {
            len += 1;
        }
        return len;
    }
    if is_regional_indicator(first)
        && chars
            .get(start + 1)
            .is_some_and(|&(_, next)| is_regional_indicator(next))
    {
        return 2;
    }
    keycap_len(chars, start, first)
}

fn keycap_len(chars: &[(usize, char)], start: usize, first: char) -> usize {
    if !matches!(first, '0'..='9' | '#' | '*') {
        return 0;
    }
    if chars
        .get(start + 1)
        .is_some_and(|&(_, next)| next == '\u{20E3}')
    {
        return 2;
    }
    let has_selector = chars
        .get(start + 1)
        .is_some_and(|&(_, next)| next == '\u{FE0F}');
    let has_keycap = chars
        .get(start + 2)
        .is_some_and(|&(_, next)| next == '\u{20E3}');
    if has_selector && has_keycap {
        3
    } else {
        0
    }
}

fn consume_emoji_sequence(chars: &[(usize, char)], start: usize) -> usize {
    let first_len = emoji_atom_len(chars, start);
    if first_len == 0 {
        return 0;
    }
    let mut consumed = first_len;
    while chars
        .get(start + consumed)
        .is_some_and(|&(_, next)| next == '\u{200D}')
    {
        let chained_len = emoji_atom_len(chars, start + consumed + 1);
        if chained_len == 0 {
            break;
        }
        consumed += 1 + chained_len;
    }
    consumed
}

fn find_disallowed_char(line: &str, allow_doc_unicode: bool) -> Option<(usize, char)> {
    if line.is_ascii() {
        return None;
    }
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut offset = 0;
    while let Some(&(column_index, character)) = chars.get(offset) {
        let emoji_len = consume_emoji_sequence(&chars, offset);
        if emoji_len > 0 {
            offset += emoji_len;
            continue;
        }
        if character.is_ascii() || (allow_doc_unicode && is_doc_symbol(character)) {
            offset += 1;
            continue;
        }
        return Some((column_index, character));
    }
    None
}

fn check_ascii(
    content: &str,
    allow_doc_unicode: bool,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    for (line_index, line) in content.lines().enumerate() {
        if let Some((column_index, bad_char)) = find_disallowed_char(line, allow_doc_unicode) {
            context.emit(
                line_index + 1,
                column_index + 1,
                "text/ascii",
                format!("Disallowed non-ASCII character U+{:04X}", bad_char as u32),
                out,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::{LintConfig, Severity};
    use crate::lint::rule_registry::FileEvent;

    use super::*;

    #[test]
    fn enforces_ascii_doc_unicode_via_config_blocks_without_hardcoded_extension() {
        let config = LintConfig::default();
        let md_resolved = config.resolve_for_path(Path::new("README.md"), "md");
        let md_context = RuleContext {
            config: &config,
            file_config: &md_resolved,
            path: Path::new("README.md"),
            analyzer: None,
            in_tests: false,
        };
        let mut md_out = Vec::new();
        ASCII_RULE.on_event(
            LintEvent::File(FileEvent {
                content: "ok \u{2192} done \u{2500}\u{2014}end",
                path: Path::new("README.md"),
            }),
            &md_context,
            &mut md_out,
        );
        assert_eq!(md_out.len(), 1);
        assert_eq!(md_out[0].rule, "text/ascii");
        assert!(md_out[0].message.contains("U+2014"));

        let rs_resolved = config.resolve_for_path(Path::new("demo.rs"), "rs");
        let rs_context = RuleContext {
            config: &config,
            file_config: &rs_resolved,
            path: Path::new("demo.rs"),
            analyzer: None,
            in_tests: false,
        };
        let mut rs_out = Vec::new();
        ASCII_RULE.on_event(
            LintEvent::File(FileEvent {
                content: "// \u{2192}\n",
                path: Path::new("demo.rs"),
            }),
            &rs_context,
            &mut rs_out,
        );
        assert_eq!(rs_out.len(), 1);
        assert!(rs_out[0].message.contains("U+2192"));

        let mut emoji_out = Vec::new();
        ASCII_RULE.on_event(
            LintEvent::File(FileEvent {
                content: "let badge = \"\u{1F680} \u{2705} \u{1F1EE}\u{1F1F3} \u{1F469}\u{200D}\u{1F4BB} 1\u{FE0F}\u{20E3} \u{2764}\u{FE0F} \u{1F44D}\u{1F3FD}\";\n",
                path: Path::new("demo.rs"),
            }),
            &rs_context,
            &mut emoji_out,
        );
        assert!(emoji_out.is_empty(), "{emoji_out:?}");

        for bad_sample in [
            "a\u{200D}b\n",
            "a\u{FE0F}b\n",
            "a\u{FE00}b\n",
            "a\u{20E3}b\n",
            "a\u{1F1EE}b\n",
            "\u{1F680}\u{200D}x\n",
            "\u{1F3FB}\n",
            "\u{1F700}\n",
            "\u{1F800}\n",
            "\u{1FA00}\n",
        ] {
            let mut rejected = Vec::new();
            ASCII_RULE.on_event(
                LintEvent::File(FileEvent {
                    content: bad_sample,
                    path: Path::new("demo.rs"),
                }),
                &rs_context,
                &mut rejected,
            );
            assert_eq!(rejected.len(), 1, "expected reject for {bad_sample:?}");
        }
    }

    #[test]
    fn errors_in_strict_and_warns_in_standard_when_active_lines_exceed_limit() {
        let mut config = LintConfig::default();
        config.limits.max_file_lines = 3;
        let resolved = config.resolve_for_path(Path::new("demo.rs"), "rs");
        let mut session = LintSession::with_resolved(&config, Path::new("demo.rs"), &resolved);
        check_file_line_limit("one\n\ntwo\nthree\nfour\n", &mut session);
        assert_eq!(session.diagnostics.len(), 1);
        assert_eq!(session.diagnostics[0].rule, "text/max-file-lines");
        assert_eq!(session.diagnostics[0].severity, Severity::Error);

        config
            .rules
            .insert("text/max-file-lines".to_string(), Severity::Warn);
        let warn_resolved = config.resolve_for_path(Path::new("demo.rs"), "rs");
        let mut standard_session =
            LintSession::with_resolved(&config, Path::new("demo.rs"), &warn_resolved);
        check_file_line_limit("one\n\ntwo\nthree\nfour\n", &mut standard_session);
        assert_eq!(standard_session.diagnostics[0].severity, Severity::Warn);
    }
}
