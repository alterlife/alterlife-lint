use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tree_sitter::Node;

use crate::parsers::ParserKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Strict,
    Standard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warn,
    Review,
    Off,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warn => "warn",
            Severity::Review => "review",
            Severity::Off => "off",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub rule: String,
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    pub max_file_lines: usize,
    pub max_function_lines: usize,
    pub max_statements: usize,
    pub max_complexity: usize,
    pub max_cognitive_complexity: usize,
    pub max_nesting: usize,
    pub max_params: usize,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_file_lines: 500,
            max_function_lines: 75,
            max_statements: 30,
            max_complexity: 10,
            max_cognitive_complexity: 15,
            max_nesting: 3,
            max_params: 5,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NamingConfig {
    pub allow_identifiers: Vec<String>,
    pub allow_functions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestScope {
    Enforced,
    Skipped,
    Only,
}

impl TestScope {
    pub fn allows(self, in_tests: bool) -> bool {
        match self {
            TestScope::Enforced => true,
            TestScope::Skipped => !in_tests,
            TestScope::Only => in_tests,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleDescriptor {
    pub id: Cow<'static, str>,
    pub default_strict: Severity,
    pub default_standard: Severity,
    pub test_scope: TestScope,
}

impl RuleDescriptor {
    pub const fn builtin(
        id: &'static str,
        default_strict: Severity,
        default_standard: Severity,
        test_scope: TestScope,
    ) -> Self {
        Self {
            id: Cow::Borrowed(id),
            default_strict,
            default_standard,
            test_scope,
        }
    }

    pub fn custom(id: String, severity: Severity) -> Self {
        Self {
            id: Cow::Owned(id),
            default_strict: severity,
            default_standard: severity,
            test_scope: TestScope::Enforced,
        }
    }

    pub fn default_severity(&self, profile: Profile) -> Severity {
        match profile {
            Profile::Strict => self.default_strict,
            Profile::Standard => self.default_standard,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CustomRuleDef {
    pub id: String,
    pub match_kind: String,
    pub severity: Severity,
    pub message: String,
    pub files: Vec<String>,
    pub pattern: String,
}

#[derive(Debug, Clone, Default)]
pub struct RuleOptions {
    pub limits: LimitsConfig,
    pub naming: NamingConfig,
    pub allow_doc_unicode: bool,
    pub check_max_file_lines: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct FileTarget<'a> {
    pub match_key: &'a str,
    pub builtin_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct FilePlan {
    pub match_key: String,
    pub rules: HashMap<String, Severity>,
    pub parser_override: Option<ParserKind>,
    pub builtin_enabled: bool,
    pub in_tests: bool,
    pub options: RuleOptions,
}

impl FilePlan {
    pub fn target(&self) -> FileTarget<'_> {
        FileTarget {
            match_key: &self.match_key,
            builtin_enabled: self.builtin_enabled,
        }
    }
}

pub trait FilePolicy {
    fn resolve_file(&self, path: &Path, extension: &str) -> FilePlan;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeSelector {
    Comment,
    Function,
    BindingIdentifier,
    AnyNode,
}

#[derive(Debug, Clone, Copy)]
pub struct Subscriptions {
    pub file: bool,
    pub unit_exit: bool,
    pub node_enter: &'static [NodeSelector],
}

impl Subscriptions {
    pub const fn none() -> Self {
        Self {
            file: false,
            unit_exit: false,
            node_enter: &[],
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FileEvent<'a> {
    pub content: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct UnitEvent<'a> {
    pub root: Node<'a>,
    pub bytes: &'a [u8],
    pub line_offset: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct NodeEvent<'a> {
    pub selector: NodeSelector,
    pub node: Node<'a>,
    pub bytes: &'a [u8],
    pub line_offset: usize,
}

#[derive(Debug, Clone, Copy)]
pub enum LintEvent<'a> {
    File(FileEvent<'a>),
    UnitExit(UnitEvent<'a>),
    NodeEnter(NodeEvent<'a>),
}
