pub mod code_presets;
pub mod custom_rules;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use globset::GlobSet;
use serde::{Deserialize, Serialize};

use crate::file_discovery::{compile_glob_set, matches_glob_set_in_base};
use crate::parsers::{parser_kind_from_name, ParserKind};

use code_presets::{
    default_preset_blocks, default_rules_for_profile, is_known_rule_id, preset_rules,
    DEFAULT_TEXT_EXTENSIONS,
};
use custom_rules::{compile_custom_rules, CompiledCustomRule, CustomRuleSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ValueEnum)]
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
    Off,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warn => "warn",
            Severity::Off => "off",
        }
    }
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
    pub max_returns: usize,
    pub max_chain_depth: usize,
    pub max_comment_pct: usize,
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
            max_returns: 4,
            max_chain_depth: 5,
            max_comment_pct: 15,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NamingConfig {
    pub allow_identifiers: Vec<String>,
    pub allow_functions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigBlockSpec {
    #[serde(default)]
    pub files: Vec<String>,
    pub parser: Option<String>,
    #[serde(default)]
    pub rules: HashMap<String, Severity>,
    pub allow_doc_unicode: Option<bool>,
    pub test_scope: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CompiledConfigBlock {
    files: Option<GlobSet>,
    parser: Option<ParserKind>,
    rules: HashMap<String, Severity>,
    allow_doc_unicode: Option<bool>,
    test_scope: Option<bool>,
    check_max_file_lines: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct LintConfig {
    pub profile: Profile,
    pub base_dir: Option<PathBuf>,
    pub excludes: GlobSet,
    pub rules: HashMap<String, Severity>,
    pub limits: LimitsConfig,
    pub naming: NamingConfig,
    pub config_blocks: Vec<CompiledConfigBlock>,
    pub custom_rules: Vec<CompiledCustomRule>,
    pub has_explicit_config: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    extends: Option<Vec<String>>,
    profile: Option<Profile>,
    ignores: Option<Vec<String>>,
    rules: Option<HashMap<String, Severity>>,
    limits: Option<LimitsConfig>,
    naming: Option<NamingConfig>,
    #[serde(default)]
    config: Vec<ConfigBlockSpec>,
    #[serde(default)]
    custom_rules: Vec<CustomRuleSpec>,
}

impl Default for LintConfig {
    fn default() -> Self {
        let excludes = compile_glob_set(&[]).unwrap_or_else(|_| GlobSet::empty());
        Self {
            profile: Profile::Strict,
            base_dir: None,
            excludes,
            rules: default_rules_for_profile(Profile::Strict),
            limits: LimitsConfig::default(),
            naming: NamingConfig {
                allow_identifiers: Vec::new(),
                allow_functions: vec!["main".to_string()],
            },
            config_blocks: compile_default_blocks(),
            custom_rules: Vec::new(),
            has_explicit_config: false,
        }
    }
}

fn compile_default_blocks() -> Vec<CompiledConfigBlock> {
    let mut blocks = Vec::new();
    for preset_block in default_preset_blocks() {
        let patterns: Vec<String> = preset_block
            .files
            .iter()
            .map(|glob| (*glob).to_string())
            .collect();
        let files = compile_glob_set(&patterns).ok();
        let rules = preset_block
            .rules
            .into_iter()
            .map(|(rule_id, severity)| (rule_id.to_string(), severity))
            .collect();
        blocks.push(CompiledConfigBlock {
            files,
            parser: None,
            rules,
            allow_doc_unicode: preset_block.allow_doc_unicode,
            test_scope: preset_block.test_scope,
            check_max_file_lines: preset_block.check_max_file_lines,
        });
    }
    blocks
}

impl LintConfig {
    pub fn load(
        explicit_path: Option<&Path>,
        cli_profile: Option<Profile>,
        roots: &[PathBuf],
    ) -> io::Result<Self> {
        let candidate = match explicit_path {
            Some(path) => Some(path.to_path_buf()),
            None => find_config_near(roots),
        };
        let mut config = Self::default();
        let mut explicit_rules = HashMap::new();
        if let Some(path) = candidate {
            let (ignores, custom_specs) = {
                let mut loader = ConfigLoader::new(&mut config);
                loader.apply_file(&path)?;
                explicit_rules = loader.explicit_rules;
                (loader.ignores, loader.custom_specs)
            };
            config.base_dir = fs::canonicalize(&path)
                .ok()
                .and_then(|resolved| resolved.parent().map(Path::to_path_buf));
            config.excludes = compile_glob_set(&ignores)?;
            config.custom_rules = compile_custom_rules(custom_specs)?;
            config.has_explicit_config = true;
        }
        if let Some(profile) = cli_profile {
            apply_profile_defaults(&mut config, profile, &explicit_rules);
        }
        Ok(config)
    }

    pub fn should_lint_text_path(&self, path: &Path, extension: &str) -> bool {
        if DEFAULT_TEXT_EXTENSIONS.contains(&extension) {
            return true;
        }
        self.has_explicit_config
            && (self.parser_override(path).is_some()
                || self
                    .custom_rules
                    .iter()
                    .any(|rule| rule.matches_path(path, self.base_dir.as_deref())))
    }

    pub fn rule_severity(&self, rule_id: &str) -> Severity {
        self.rules.get(rule_id).copied().unwrap_or(Severity::Off)
    }

    pub fn effective_severity(&self, path: &Path, rule_id: &str) -> Severity {
        let mut severity = self.rule_severity(rule_id);
        for block in &self.config_blocks {
            if matches_config_block_path(block, path, self.base_dir.as_deref()) {
                if let Some(override_severity) = block.rules.get(rule_id) {
                    severity = *override_severity;
                }
            }
        }
        severity
    }

    pub fn allows_doc_unicode(&self, path: &Path) -> bool {
        let mut allowed = false;
        for block in &self.config_blocks {
            if matches_config_block_path(block, path, self.base_dir.as_deref()) {
                if let Some(flag) = block.allow_doc_unicode {
                    allowed = flag;
                }
            }
        }
        allowed
    }

    pub fn is_test_path(&self, path: &Path) -> bool {
        let mut in_tests = false;
        for block in &self.config_blocks {
            if matches_config_block_path(block, path, self.base_dir.as_deref()) {
                if let Some(flag) = block.test_scope {
                    in_tests = flag;
                }
            }
        }
        in_tests
    }

    pub fn should_check_max_file_lines(&self, path: &Path) -> bool {
        let mut enabled = false;
        for block in &self.config_blocks {
            if matches_config_block_path(block, path, self.base_dir.as_deref()) {
                if let Some(flag) = block.check_max_file_lines {
                    enabled = flag;
                }
            }
        }
        enabled
    }

    pub fn parser_override(&self, path: &Path) -> Option<ParserKind> {
        let mut selected = None;
        for block in &self.config_blocks {
            if matches_config_block_path(block, path, self.base_dir.as_deref())
                && block.parser.is_some()
            {
                selected = block.parser;
            }
        }
        selected
    }
}

fn matches_config_block_path(
    block: &CompiledConfigBlock,
    path: &Path,
    base_dir: Option<&Path>,
) -> bool {
    match &block.files {
        Some(glob_set) => matches_glob_set_in_base(glob_set, path, base_dir),
        None => true,
    }
}

struct ConfigLoader<'a> {
    config: &'a mut LintConfig,
    explicit_rules: HashMap<String, Severity>,
    ignores: Vec<String>,
    custom_specs: Vec<CustomRuleSpec>,
    visited: HashSet<PathBuf>,
}

impl<'a> ConfigLoader<'a> {
    fn new(config: &'a mut LintConfig) -> Self {
        Self {
            config,
            explicit_rules: HashMap::new(),
            ignores: Vec::new(),
            custom_specs: Vec::new(),
            visited: HashSet::new(),
        }
    }

    fn apply_file(&mut self, path: &Path) -> io::Result<()> {
        let canonical = fs::canonicalize(path)?;
        if !self.visited.insert(canonical.clone()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Circular config extends detected at {}", path.display()),
            ));
        }
        let raw = fs::read_to_string(&canonical)?;
        let parsed: RawConfig = toml::from_str(&raw).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid config {}: {error}", path.display()),
            )
        })?;
        if let Some(ref extends_list) = parsed.extends {
            self.apply_extends(extends_list, &canonical)?;
        }
        self.apply_parsed(parsed)
    }

    fn apply_extends(&mut self, extends_list: &[String], current_file: &Path) -> io::Result<()> {
        let base_dir = current_file.parent().unwrap_or_else(|| Path::new("."));
        for entry in extends_list {
            if let Some(preset_map) = preset_rules(entry) {
                for (rule_id, severity) in preset_map {
                    self.config.rules.insert(rule_id, severity);
                }
                continue;
            }
            if entry.starts_with("preset:") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Unknown preset '{entry}'"),
                ));
            }
            self.apply_file(&base_dir.join(entry))?;
        }
        Ok(())
    }

    fn apply_parsed(&mut self, parsed: RawConfig) -> io::Result<()> {
        let file_rules = parsed.rules.unwrap_or_default();
        validate_rule_ids(&file_rules)?;
        if let Some(profile) = parsed.profile {
            apply_profile_defaults(self.config, profile, &self.explicit_rules);
        }
        for (rule_id, severity) in file_rules {
            self.config.rules.insert(rule_id.clone(), severity);
            self.explicit_rules.insert(rule_id, severity);
        }
        if let Some(new_ignores) = parsed.ignores {
            self.ignores.extend(new_ignores);
        }
        if let Some(limits) = parsed.limits {
            self.config.limits = limits;
        }
        if let Some(naming) = parsed.naming {
            merge_naming_config(&mut self.config.naming, naming);
        }
        for block_spec in parsed.config {
            self.config
                .config_blocks
                .push(compile_config_block(block_spec)?);
        }
        self.custom_specs.extend(parsed.custom_rules);
        Ok(())
    }
}

fn compile_config_block(spec: ConfigBlockSpec) -> io::Result<CompiledConfigBlock> {
    validate_rule_ids(&spec.rules)?;
    let files = if spec.files.is_empty() {
        None
    } else {
        Some(compile_glob_set(&spec.files)?)
    };
    let parser = match spec.parser {
        Some(name) => Some(parser_kind_from_name(&name).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Unknown parser '{name}' in [[config]] block"),
            )
        })?),
        None => None,
    };
    Ok(CompiledConfigBlock {
        files,
        parser,
        rules: spec.rules,
        allow_doc_unicode: spec.allow_doc_unicode,
        test_scope: spec.test_scope,
        check_max_file_lines: None,
    })
}

fn validate_rule_ids(rules: &HashMap<String, Severity>) -> io::Result<()> {
    for rule_id in rules.keys() {
        if !is_known_rule_id(rule_id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Unknown rule ID '{rule_id}'"),
            ));
        }
    }
    Ok(())
}

fn merge_naming_config(target: &mut NamingConfig, incoming: NamingConfig) {
    for identifier in incoming.allow_identifiers {
        if !target.allow_identifiers.contains(&identifier) {
            target.allow_identifiers.push(identifier);
        }
    }
    for function_name in incoming.allow_functions {
        if !target.allow_functions.contains(&function_name) {
            target.allow_functions.push(function_name);
        }
    }
}

fn apply_profile_defaults(
    config: &mut LintConfig,
    profile: Profile,
    explicit_rules: &HashMap<String, Severity>,
) {
    config.profile = profile;
    for (rule_id, severity) in default_rules_for_profile(profile) {
        if !explicit_rules.contains_key(&rule_id) {
            config.rules.insert(rule_id, severity);
        }
    }
}

fn find_config_near(roots: &[PathBuf]) -> Option<PathBuf> {
    let mut visited = Vec::new();
    for root in roots {
        let Some(mut directory) = starting_dir(root) else {
            continue;
        };
        while !visited.contains(&directory) {
            visited.push(directory.clone());
            let candidate = directory.join("alterlife-lint.toml");
            if candidate.is_file() {
                return Some(candidate);
            }
            if !directory.pop() {
                break;
            }
        }
    }
    None
}

fn starting_dir(root: &Path) -> Option<PathBuf> {
    let absolute = fs::canonicalize(root).or_else(|_| {
        std::env::current_dir().map(|cwd| {
            if root.is_absolute() {
                root.to_path_buf()
            } else {
                cwd.join(root)
            }
        })
    });
    let resolved = absolute.ok()?;
    if resolved.is_file() {
        return resolved.parent().map(Path::to_path_buf);
    }
    Some(resolved)
}
