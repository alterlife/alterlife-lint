use std::path::Path;

use crate::lint::{LintSession, SourcePos};

pub fn check_text_gates(
    content: &str,
    extension: &str,
    path: &Path,
    session: &mut LintSession<'_>,
) {
    check_ascii(content, extension == "md", session);
    if path.file_name().and_then(|file_name| file_name.to_str()) == Some("SKILL.md") {
        check_skill_frontmatter(content, session);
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
            "max-file-lines",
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

fn check_ascii(content: &str, allow_doc_unicode: bool, session: &mut LintSession<'_>) {
    for (line_idx, line) in content.lines().enumerate() {
        let bad = line.char_indices().find(|&(_, character)| {
            if allow_doc_unicode {
                !is_allowed_doc_char(character)
            } else {
                !character.is_ascii()
            }
        });
        if let Some((col_idx, bad_char)) = bad {
            session.emit(
                SourcePos {
                    line: line_idx + 1,
                    column: col_idx + 1,
                },
                "ascii",
                format!("Disallowed non-ASCII character U+{:04X}", bad_char as u32),
            );
        }
    }
}

fn check_skill_frontmatter(content: &str, session: &mut LintSession<'_>) {
    let lines: Vec<&str> = content.lines().collect();
    let origin = SourcePos { line: 1, column: 1 };
    if lines.first().map(|line| line.trim()) != Some("---") {
        session.emit(
            origin,
            "skill-frontmatter",
            "Missing opening '---' YAML frontmatter",
        );
        return;
    }
    let Some(close_idx) = lines[1..].iter().position(|line| line.trim() == "---") else {
        session.emit(
            origin,
            "skill-frontmatter",
            "Missing closing '---' YAML frontmatter",
        );
        return;
    };
    let frontmatter = lines[1..=close_idx].join("\n");
    if !frontmatter.contains("name:") {
        session.emit(
            origin,
            "skill-frontmatter",
            "Frontmatter missing required 'name' field",
        );
    }
    if !frontmatter.contains("description:") {
        session.emit(
            origin,
            "skill-frontmatter",
            "Frontmatter missing required 'description' field",
        );
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::{LintConfig, Severity};

    use super::*;

    #[test]
    fn enforces_ascii_doc_unicode_and_skill_frontmatter() {
        let config = LintConfig::default();
        let mut md_session = LintSession::new(&config, Path::new("README.md"));
        check_text_gates(
            "ok \u{2192} done \u{2500}\u{2014}end",
            "md",
            Path::new("README.md"),
            &mut md_session,
        );
        assert_eq!(md_session.diagnostics.len(), 1);
        assert_eq!(md_session.diagnostics[0].rule, "ascii");
        assert!(md_session.diagnostics[0].message.contains("U+2014"));

        let mut skill_session = LintSession::new(&config, Path::new("SKILL.md"));
        check_text_gates(
            "---\nname: sample\n---\nBody\n",
            "md",
            Path::new("SKILL.md"),
            &mut skill_session,
        );
        assert!(skill_session
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.rule == "skill-frontmatter"
                && diagnostic.message.contains("description")));
    }

    #[test]
    fn errors_in_strict_and_warns_in_standard_when_active_lines_exceed_limit() {
        let mut config = LintConfig::default();
        config.limits.max_file_lines = 3;
        let mut session = LintSession::new(&config, Path::new("demo.rs"));
        check_file_line_limit("one\n\ntwo\nthree\nfour\n", &mut session);
        assert_eq!(session.diagnostics.len(), 1);
        assert_eq!(session.diagnostics[0].rule, "max-file-lines");
        assert_eq!(session.diagnostics[0].severity, Severity::Error);

        config
            .rules
            .insert("max-file-lines".to_string(), Severity::Warn);
        let mut std_session = LintSession::new(&config, Path::new("demo.rs"));
        check_file_line_limit("one\n\ntwo\nthree\nfour\n", &mut std_session);
        assert_eq!(std_session.diagnostics[0].severity, Severity::Warn);
    }
}
