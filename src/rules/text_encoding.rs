use unicode_general_category::get_general_category;

use crate::engine::{
    AsciiOptions, Diagnostic, LintEvent, Rule, RuleContext, RuleDescriptor, Severity,
    Subscriptions, TestScope,
};

const ASCII_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "text/ascii",
    Severity::Error,
    Severity::Error,
    TestScope::Enforced,
)];

const MAX_FILE_LINES_DESCRIPTORS: &[RuleDescriptor] = &[RuleDescriptor::builtin(
    "text/max-file-lines",
    Severity::Error,
    Severity::Warn,
    TestScope::Skipped,
)];

pub struct AsciiRule;

impl Rule for AsciiRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        ASCII_DESCRIPTORS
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
        check_ascii(file_event.content, &context.options.ascii, context, out);
    }
}

pub struct MaxFileLinesRule;

impl Rule for MaxFileLinesRule {
    fn descriptors(&self) -> &[RuleDescriptor] {
        MAX_FILE_LINES_DESCRIPTORS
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
        if !context.options.check_max_file_lines {
            return;
        }
        check_file_line_limit(file_event.content, context, out);
    }
}

fn check_file_line_limit(content: &str, context: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
    let active = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    let max_lines = context.options.limits.max_file_lines;
    if active > max_lines {
        context.emit(
            1,
            1,
            "text/max-file-lines",
            format!("File has {active} non-blank lines (max {max_lines})"),
            out,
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

fn is_allowed_by_ascii_options(character: char, options: &AsciiOptions) -> bool {
    if character.is_ascii() || (options.allow_doc_unicode && is_doc_symbol(character)) {
        return true;
    }
    let codepoint = character as u32;
    if options
        .allow_ranges
        .iter()
        .any(|&(start, end)| codepoint >= start && codepoint <= end)
    {
        return true;
    }
    if !options.allow_categories.is_empty() {
        let abbreviation = get_general_category(character).abbreviation();
        if options
            .allow_categories
            .iter()
            .any(|allowed| allowed == abbreviation)
        {
            return true;
        }
    }
    false
}

fn find_disallowed_char(line: &str, options: &AsciiOptions) -> Option<(usize, char)> {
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
        if is_allowed_by_ascii_options(character, options) {
            offset += 1;
            continue;
        }
        return Some((column_index, character));
    }
    None
}

fn check_ascii(
    content: &str,
    options: &AsciiOptions,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    for (line_index, line) in content.lines().enumerate() {
        if let Some((column_index, bad_char)) = find_disallowed_char(line, options) {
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

    use crate::engine::{FileEvent, Profile, RuleCatalog, RuleOptions};

    use super::*;

    fn test_catalog() -> RuleCatalog {
        let rules: Vec<Box<dyn Rule>> = vec![Box::new(AsciiRule), Box::new(MaxFileLinesRule)];
        RuleCatalog::from_rules(&rules)
    }

    #[test]
    fn allows_doc_unicode_symbols_only_when_enabled() {
        let catalog = test_catalog();
        let rules = catalog.default_rules(Profile::Strict);
        let mut md_options = RuleOptions::default();
        md_options.ascii.allow_doc_unicode = true;
        let md_context =
            RuleContext::for_test(Path::new("README.md"), None, &md_options, &rules, &catalog);
        let mut md_out = Vec::new();
        AsciiRule.on_event(
            LintEvent::File(FileEvent {
                content: "ok \u{2192} done \u{2500}\u{2014}end",
            }),
            &md_context,
            &mut md_out,
        );
        assert_eq!(md_out.len(), 1);
        assert_eq!(md_out[0].rule, "text/ascii");
        assert!(md_out[0].message.contains("U+2014"));

        let rs_options = RuleOptions::default();
        let rs_context =
            RuleContext::for_test(Path::new("demo.rs"), None, &rs_options, &rules, &catalog);
        let mut rs_out = Vec::new();
        AsciiRule.on_event(
            LintEvent::File(FileEvent {
                content: "// \u{2192}\n",
            }),
            &rs_context,
            &mut rs_out,
        );
        assert_eq!(rs_out.len(), 1);
        assert!(rs_out[0].message.contains("U+2192"));
    }

    #[test]
    fn honors_ascii_allow_ranges_and_categories() {
        let catalog = test_catalog();
        let rules = catalog.default_rules(Profile::Strict);
        let mut options = RuleOptions::default();
        options.ascii.allow_ranges = vec![(0x2013, 0x2013)];
        options.ascii.allow_categories = vec!["So".to_string(), "Sk".to_string()];
        let context =
            RuleContext::for_test(Path::new("guide.md"), None, &options, &rules, &catalog);
        let mut allowed_out = Vec::new();
        AsciiRule.on_event(
            LintEvent::File(FileEvent {
                content: "range \u{2013} symbol \u{00A9} caret \u{005E}\n",
            }),
            &context,
            &mut allowed_out,
        );
        assert!(allowed_out.is_empty(), "{allowed_out:?}");

        let mut rejected_out = Vec::new();
        AsciiRule.on_event(
            LintEvent::File(FileEvent {
                content: "dash \u{2014} end\n",
            }),
            &context,
            &mut rejected_out,
        );
        assert_eq!(rejected_out.len(), 1);
        assert!(rejected_out[0].message.contains("U+2014"));
    }

    #[test]
    fn accepts_valid_emoji_sequences_and_rejects_lone_modifiers() {
        let catalog = test_catalog();
        let rules = catalog.default_rules(Profile::Strict);
        let rs_options = RuleOptions::default();
        let rs_context =
            RuleContext::for_test(Path::new("demo.rs"), None, &rs_options, &rules, &catalog);
        let mut emoji_out = Vec::new();
        AsciiRule.on_event(
            LintEvent::File(FileEvent {
                content: "let badge = \"\u{1F680} \u{2705} \u{1F1EE}\u{1F1F3} \u{1F469}\u{200D}\u{1F4BB} 1\u{FE0F}\u{20E3} \u{2764}\u{FE0F} \u{1F44D}\u{1F3FD}\";\n",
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
            AsciiRule.on_event(
                LintEvent::File(FileEvent {
                    content: bad_sample,
                }),
                &rs_context,
                &mut rejected,
            );
            assert_eq!(rejected.len(), 1, "expected reject for {bad_sample:?}");
        }
    }

    #[test]
    fn errors_in_strict_and_warns_in_standard_when_active_lines_exceed_limit() {
        let catalog = test_catalog();
        let mut options = RuleOptions {
            check_max_file_lines: true,
            ..RuleOptions::default()
        };
        options.limits.max_file_lines = 3;
        let strict_rules = catalog.default_rules(Profile::Strict);
        let strict_context = RuleContext::for_test(
            Path::new("demo.rs"),
            None,
            &options,
            &strict_rules,
            &catalog,
        );
        let mut strict_out = Vec::new();
        MaxFileLinesRule.on_event(
            LintEvent::File(FileEvent {
                content: "one\n\ntwo\nthree\nfour\n",
            }),
            &strict_context,
            &mut strict_out,
        );
        assert_eq!(strict_out.len(), 1);
        assert_eq!(strict_out[0].rule, "text/max-file-lines");
        assert_eq!(strict_out[0].severity, Severity::Error);

        let standard_rules = catalog.default_rules(Profile::Standard);
        let standard_context = RuleContext::for_test(
            Path::new("demo.rs"),
            None,
            &options,
            &standard_rules,
            &catalog,
        );
        let mut standard_out = Vec::new();
        MaxFileLinesRule.on_event(
            LintEvent::File(FileEvent {
                content: "one\n\ntwo\nthree\nfour\n",
            }),
            &standard_context,
            &mut standard_out,
        );
        assert_eq!(standard_out[0].severity, Severity::Warn);
    }
}
