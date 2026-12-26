use crate::lint::rule_registry::Severity;

pub const TEST_FILE_GLOBS: &[&str] = &[
    "**/tests/**",
    "**/tests.rs",
    "**/*_test.rs",
    "**/*_test.py",
    "**/*.test.*",
    "**/*.spec.*",
    "**/test_*",
];

pub const CODE_FILE_GLOBS: &[&str] = &[
    "**/*.rs",
    "**/*.ts",
    "**/*.mts",
    "**/*.cts",
    "**/*.tsx",
    "**/*.js",
    "**/*.mjs",
    "**/*.cjs",
    "**/*.jsx",
    "**/*.py",
    "**/*.astro",
    "**/*.svelte",
];

pub const EMBEDDED_SCRIPT_GLOBS: &[&str] = &["**/*.astro", "**/*.svelte"];

pub const MARKDOWN_GLOBS: &[&str] = &["**/*.md"];

pub const DEFAULT_TEXT_EXTENSIONS: &[&str] = &[
    "rs", "ts", "mts", "cts", "tsx", "js", "mjs", "cjs", "jsx", "py", "json", "md", "yml", "yaml",
    "toml", "css", "astro", "svelte",
];

pub struct PresetBlock {
    pub files: &'static [&'static str],
    pub rules: Vec<(&'static str, Severity)>,
    pub allow_doc_unicode: Option<bool>,
    pub test_scope: Option<bool>,
    pub check_max_file_lines: Option<bool>,
}

pub fn default_preset_blocks() -> Vec<PresetBlock> {
    vec![
        PresetBlock {
            files: CODE_FILE_GLOBS,
            rules: Vec::new(),
            allow_doc_unicode: None,
            test_scope: None,
            check_max_file_lines: Some(true),
        },
        PresetBlock {
            files: MARKDOWN_GLOBS,
            rules: Vec::new(),
            allow_doc_unicode: Some(true),
            test_scope: None,
            check_max_file_lines: None,
        },
        PresetBlock {
            files: EMBEDDED_SCRIPT_GLOBS,
            rules: vec![("hygiene/unused-private-fn", Severity::Off)],
            allow_doc_unicode: None,
            test_scope: None,
            check_max_file_lines: None,
        },
        PresetBlock {
            files: TEST_FILE_GLOBS,
            rules: Vec::new(),
            allow_doc_unicode: None,
            test_scope: Some(true),
            check_max_file_lines: None,
        },
    ]
}
