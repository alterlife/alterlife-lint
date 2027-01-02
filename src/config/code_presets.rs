use crate::engine::Severity;
use crate::parsers::embedded_scripts::MARKUP_EXTENSIONS;
use crate::parsers::markdown::MARKDOWN_EXTENSIONS;
use crate::parsers::{code_extensions, is_code_extension};

const TEST_FILE_GLOBS: &[&str] = &[
    "**/tests/**",
    "**/__tests__/**",
    "**/tests.rs",
    "**/*_test.rs",
    "**/*_test.py",
    "**/*_test.go",
    "**/*.test.*",
    "**/*.spec.*",
    "**/test_*",
];

const NON_CODE_TEXT_EXTENSIONS: &[&str] = &["json", "md", "yml", "yaml", "toml", "css"];

pub struct PresetBlock {
    pub files: Vec<String>,
    pub rules: Vec<(&'static str, Severity)>,
    pub allow_doc_unicode: Option<bool>,
    pub test_scope: Option<bool>,
    pub check_max_file_lines: Option<bool>,
}

pub fn is_default_text_extension(extension: &str) -> bool {
    is_code_extension(extension) || NON_CODE_TEXT_EXTENSIONS.contains(&extension)
}

fn owned_globs(patterns: &[&str]) -> Vec<String> {
    patterns.iter().map(|glob| (*glob).to_string()).collect()
}

fn extension_globs(extensions: &[&str]) -> Vec<String> {
    extensions
        .iter()
        .map(|extension| format!("**/*.{extension}"))
        .collect()
}

fn code_file_globs() -> Vec<String> {
    extension_globs(&code_extensions())
}

pub fn default_preset_blocks() -> Vec<PresetBlock> {
    vec![
        PresetBlock {
            files: code_file_globs(),
            rules: Vec::new(),
            allow_doc_unicode: None,
            test_scope: None,
            check_max_file_lines: Some(true),
        },
        PresetBlock {
            files: extension_globs(MARKDOWN_EXTENSIONS),
            rules: Vec::new(),
            allow_doc_unicode: Some(true),
            test_scope: None,
            check_max_file_lines: None,
        },
        PresetBlock {
            files: extension_globs(MARKUP_EXTENSIONS),
            rules: vec![("hygiene/unused-private-fn", Severity::Off)],
            allow_doc_unicode: None,
            test_scope: None,
            check_max_file_lines: None,
        },
        PresetBlock {
            files: owned_globs(TEST_FILE_GLOBS),
            rules: Vec::new(),
            allow_doc_unicode: None,
            test_scope: Some(true),
            check_max_file_lines: None,
        },
    ]
}
