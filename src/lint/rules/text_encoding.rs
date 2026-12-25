use crate::lint::rule_registry::{
    LintEvent, Rule, RuleContext, RuleMeta, Subscriptions, TargetScope,
};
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
            applies_to: TargetScope::AnyFile,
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
        let allow_doc_unicode = context.config.allows_doc_unicode(file_event.path);
        check_ascii(file_event.content, allow_doc_unicode, context, out);
    }
}

pub struct MaxFileLinesRule;

impl Rule for MaxFileLinesRule {
    fn meta(&self) -> RuleMeta {
        RuleMeta {
            rule_ids: MAX_FILE_LINES_IDS,
            applies_to: TargetScope::AnyFile,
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
        if !context.config.should_check_max_file_lines(file_event.path) {
            return;
        }
        let mut session = LintSession::new(context.config, file_event.path);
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

fn is_allowed_doc_char(character: char) -> bool {
    let codepoint = character as u32;
    if codepoint <= 127 {
        return true;
    }
    matches!(
        codepoint,
        0x2190..=0x21FF
            | 0x2500..=0x257F
            | 0x2580..=0x259F
            | 0x25A0..=0x25FF
            | 0x2600..=0x27BF
            | 0x2800..=0x28FF
            | 0x1F300..=0x1FAFF
            | 0xFE00..=0xFE0F
    )
}

fn check_ascii(
    content: &str,
    allow_doc_unicode: bool,
    context: &RuleContext<'_>,
    out: &mut Vec<Diagnostic>,
) {
    for (line_index, line) in content.lines().enumerate() {
        let bad = line.char_indices().find(|&(_, character)| {
            if allow_doc_unicode {
                !is_allowed_doc_char(character)
            } else {
                !character.is_ascii()
            }
        });
        if let Some((column_index, bad_char)) = bad {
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
        let md_context = RuleContext {
            config: &config,
            path: Path::new("README.md"),
            parser: None,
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

        let rs_context = RuleContext {
            config: &config,
            path: Path::new("demo.rs"),
            parser: None,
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
    }

    #[test]
    fn errors_in_strict_and_warns_in_standard_when_active_lines_exceed_limit() {
        let mut config = LintConfig::default();
        config.limits.max_file_lines = 3;
        let mut session = LintSession::new(&config, Path::new("demo.rs"));
        check_file_line_limit("one\n\ntwo\nthree\nfour\n", &mut session);
        assert_eq!(session.diagnostics.len(), 1);
        assert_eq!(session.diagnostics[0].rule, "text/max-file-lines");
        assert_eq!(session.diagnostics[0].severity, Severity::Error);

        config
            .rules
            .insert("text/max-file-lines".to_string(), Severity::Warn);
        let mut standard_session = LintSession::new(&config, Path::new("demo.rs"));
        check_file_line_limit("one\n\ntwo\nthree\nfour\n", &mut standard_session);
        assert_eq!(standard_session.diagnostics[0].severity, Severity::Warn);
    }
}
