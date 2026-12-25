use std::collections::HashMap;

use super::{Profile, Severity};

pub const CORE_ERROR_RULES: &[&str] = &[
    "hygiene/syntax",
    "text/ascii",
    "hygiene/no-todo",
    "hygiene/section-divider",
    "rust/no-unsafe",
    "rust/no-unwrap",
    "hygiene/no-suppression",
    "naming/transition-id",
    "naming/gof-pattern",
];

pub const STRICT_QUALITY_RULES: &[&str] = &[
    "text/max-file-lines",
    "hygiene/max-comment-ratio",
    "complexity/max-function-lines",
    "complexity/max-statements",
    "complexity/max-cyclomatic",
    "complexity/max-cognitive",
    "complexity/max-nesting",
    "complexity/max-params",
    "complexity/max-returns",
    "complexity/max-chain-depth",
    "hygiene/no-else-after-return",
    "hygiene/no-redundant-boolean",
    "hygiene/no-commented-code",
    "hygiene/no-narration-comment",
    "hygiene/no-swallowed-error",
    "hygiene/no-debug-print",
    "naming/vague-id",
    "naming/abbreviated-id",
    "naming/vague-function",
    "naming/boolean-predicate",
    "naming/ticket-test",
    "naming/single-letter-id",
    "hygiene/unreachable-code",
    "hygiene/unused-local",
    "hygiene/unused-import",
    "hygiene/unused-private-fn",
];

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

pub const PYTHON_PACKAGE_INIT_GLOBS: &[&str] = &["**/__init__.py"];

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

pub fn is_known_rule_id(rule_id: &str) -> bool {
    CORE_ERROR_RULES.contains(&rule_id) || STRICT_QUALITY_RULES.contains(&rule_id)
}

pub fn default_rules_for_profile(profile: Profile) -> HashMap<String, Severity> {
    let mut rules = HashMap::new();
    for rule in CORE_ERROR_RULES {
        rules.insert((*rule).to_string(), Severity::Error);
    }
    let quality_severity = match profile {
        Profile::Strict => Severity::Error,
        Profile::Standard => Severity::Warn,
    };
    for rule in STRICT_QUALITY_RULES {
        rules.insert((*rule).to_string(), quality_severity);
    }
    rules
}

pub fn preset_rules(name: &str) -> Option<HashMap<String, Severity>> {
    match name {
        "preset:core" => Some(default_rules_for_profile(Profile::Standard)),
        "preset:strict" => Some(default_rules_for_profile(Profile::Strict)),
        _ => None,
    }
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
            rules: vec![
                ("hygiene/unused-import", Severity::Off),
                ("hygiene/unused-private-fn", Severity::Off),
            ],
            allow_doc_unicode: None,
            test_scope: None,
            check_max_file_lines: None,
        },
        PresetBlock {
            files: PYTHON_PACKAGE_INIT_GLOBS,
            rules: vec![("hygiene/unused-import", Severity::Off)],
            allow_doc_unicode: None,
            test_scope: None,
            check_max_file_lines: None,
        },
        PresetBlock {
            files: TEST_FILE_GLOBS,
            rules: Vec::new(),
            allow_doc_unicode: None,
            test_scope: Some(true),
            check_max_file_lines: Some(false),
        },
    ]
}
