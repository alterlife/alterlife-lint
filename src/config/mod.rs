pub mod code_presets;
pub mod custom_rules;
pub mod settings;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use globset::GlobSet;
use serde::{Deserialize, Serialize};

use crate::file_discovery::{compile_glob_set, normalize_match_key};
use crate::parsers::{parser_kind_from_name, ParserKind};

use code_presets::{
    default_preset_blocks, default_rules_for_profile, is_known_rule_id, preset_rules,
    DEFAULT_TEXT_EXTENSIONS,
};
use custom_rules::{compile_custom_rules, CompiledCustomRule, CustomRuleSpec};
use settings::{merge_limits_config, merge_naming_config, PartialLimitsConfig};
pub use settings::{LimitsConfig, NamingConfig};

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
pub struct ResolvedFileConfig {
    rules: HashMap<String, Severity>,
    pub allow_doc_unicode: bool,
    pub in_tests: bool,
    pub check_max_file_lines: bool,
    pub parser_override: Option<ParserKind>,
    pub should_lint_builtin: bool,
    pub match_key: String,
}

impl ResolvedFileConfig {
    pub fn severity(&self, rule_id: &str) -> Severity {
        self.rules.get(rule_id).copied().unwrap_or(Severity::Off)
    }
}

#[derive(Debug, Clone)]
pub struct LintConfig {
    pub profile: Profile,
    pub base_dir: Option<PathBuf>,
    pub excludes: GlobSet,
    pub rules: HashMap<String, Severity>,
    explicit_rule_ids: HashSet<String>,
    pub limits: LimitsConfig,
    pub naming: NamingConfig,
    preset_blocks: Vec<CompiledConfigBlock>,
    user_config_blocks: Vec<CompiledConfigBlock>,
    pub custom_rules: Vec<CompiledCustomRule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    extends: Option<Vec<String>>,
    profile: Option<Profile>,
    ignores: Option<Vec<String>>,
    rules: Option<HashMap<String, Severity>>,
    limits: Option<PartialLimitsConfig>,
    naming: Option<NamingConfig>,
    #[serde(default)]
    config: Vec<ConfigBlockSpec>,
    #[serde(default)]
    custom_rules: Vec<CustomRuleSpec>,
}

#[cfg(test)]
impl Default for LintConfig {
    fn default() -> Self {
        match Self::try_default() {
            Ok(config) => config,
            Err(error) => panic!("Default LintConfig failed to compile presets: {error}"),
        }
    }
}

impl LintConfig {
    pub fn try_default() -> io::Result<Self> {
        Ok(Self {
            profile: Profile::Strict,
            base_dir: None,
            excludes: GlobSet::empty(),
            rules: default_rules_for_profile(Profile::Strict),
            explicit_rule_ids: HashSet::new(),
            limits: LimitsConfig::default(),
            naming: NamingConfig {
                allow_identifiers: Vec::new(),
                allow_functions: vec!["main".to_string()],
            },
            preset_blocks: compile_default_blocks()?,
            user_config_blocks: Vec::new(),
            custom_rules: Vec::new(),
        })
    }

    pub fn load(
        explicit_path: Option<&Path>,
        cli_profile: Option<Profile>,
        roots: &[PathBuf],
    ) -> io::Result<Self> {
        let candidate = match explicit_path {
            Some(path) => Some(path.to_path_buf()),
            None => find_config_near(roots),
        };
        let mut config = Self::try_default()?;
        let mut explicit_rules = HashMap::new();
        if let Some(path) = candidate {
            let (ignores, custom_specs, root_base_dir) = {
                let mut loader = ConfigLoader::new(&mut config);
                loader.apply_file(&path)?;
                explicit_rules = loader.explicit_rules;
                (loader.ignores, loader.custom_specs, loader.root_base_dir)
            };
            config.base_dir = root_base_dir;
            config.excludes = compile_glob_set(&ignores)?;
            config.custom_rules = compile_custom_rules(custom_specs)?;
        }
        if let Some(profile) = cli_profile {
            apply_profile_defaults(&mut config, profile, &explicit_rules);
        }
        config.explicit_rule_ids = explicit_rules.into_keys().collect();
        Ok(config)
    }

    pub fn resolve_for_path(&self, path: &Path, extension: &str) -> ResolvedFileConfig {
        let match_key = normalize_match_key(path, self.base_dir.as_deref());
        let mut state = BlockEvalState {
            rules: self.rules.clone(),
            allow_doc_unicode: false,
            in_tests: false,
            code_file_lines: false,
            parser_override: None,
            matched_explicit_files: false,
        };
        apply_matching_blocks(&self.preset_blocks, &match_key, &mut state);
        for rule_id in &self.explicit_rule_ids {
            if let Some(severity) = self.rules.get(rule_id) {
                state.rules.insert(rule_id.clone(), *severity);
            }
        }
        state.matched_explicit_files = false;
        apply_matching_blocks(&self.user_config_blocks, &match_key, &mut state);
        let should_lint_builtin = DEFAULT_TEXT_EXTENSIONS.contains(&extension)
            || state.parser_override.is_some()
            || state.matched_explicit_files;
        let check_max_file_lines =
            !state.in_tests && (state.code_file_lines || state.parser_override.is_some());
        ResolvedFileConfig {
            rules: state.rules,
            allow_doc_unicode: state.allow_doc_unicode,
            in_tests: state.in_tests,
            check_max_file_lines,
            parser_override: state.parser_override,
            should_lint_builtin,
            match_key,
        }
    }

    pub fn has_matching_custom_rule(&self, match_key: &str) -> bool {
        self.custom_rules
            .iter()
            .any(|rule| rule.severity != Severity::Off && rule.matches_key(match_key))
    }

    pub fn effective_severity(&self, path: &Path, rule_id: &str) -> Severity {
        self.resolve_for_path(path, "").severity(rule_id)
    }
}

struct BlockEvalState {
    rules: HashMap<String, Severity>,
    allow_doc_unicode: bool,
    in_tests: bool,
    code_file_lines: bool,
    parser_override: Option<ParserKind>,
    matched_explicit_files: bool,
}

fn apply_matching_blocks(
    blocks: &[CompiledConfigBlock],
    match_key: &str,
    state: &mut BlockEvalState,
) {
    for block in blocks {
        if !matches_block_key(block, match_key) {
            continue;
        }
        if block.files.is_some() {
            state.matched_explicit_files = true;
        }
        state.rules.extend(
            block
                .rules
                .iter()
                .map(|(rule_id, severity)| (rule_id.clone(), *severity)),
        );
        if let Some(flag) = block.allow_doc_unicode {
            state.allow_doc_unicode = flag;
        }
        if let Some(flag) = block.test_scope {
            state.in_tests = flag;
        }
        if let Some(flag) = block.check_max_file_lines {
            state.code_file_lines = flag;
        }
        if block.parser.is_some() {
            state.parser_override = block.parser;
        }
    }
}

fn matches_block_key(block: &CompiledConfigBlock, match_key: &str) -> bool {
    match &block.files {
        Some(glob_set) => glob_set.is_match(match_key),
        None => true,
    }
}

fn compile_default_blocks() -> io::Result<Vec<CompiledConfigBlock>> {
    let mut blocks = Vec::new();
    for preset_block in default_preset_blocks() {
        let patterns: Vec<String> = preset_block
            .files
            .iter()
            .map(|glob| (*glob).to_string())
            .collect();
        let files = Some(compile_glob_set(&patterns)?);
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
    Ok(blocks)
}

struct ConfigLoader<'a> {
    config: &'a mut LintConfig,
    explicit_rules: HashMap<String, Severity>,
    ignores: Vec<String>,
    custom_specs: Vec<CustomRuleSpec>,
    active_stack: HashSet<PathBuf>,
    loaded_files: HashSet<PathBuf>,
    root_base_dir: Option<PathBuf>,
}

impl<'a> ConfigLoader<'a> {
    fn new(config: &'a mut LintConfig) -> Self {
        Self {
            config,
            explicit_rules: HashMap::new(),
            ignores: Vec::new(),
            custom_specs: Vec::new(),
            active_stack: HashSet::new(),
            loaded_files: HashSet::new(),
            root_base_dir: None,
        }
    }

    fn apply_file(&mut self, path: &Path) -> io::Result<()> {
        let canonical = fs::canonicalize(path)?;
        if self.loaded_files.contains(&canonical) {
            return Ok(());
        }
        if !self.active_stack.insert(canonical.clone()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Circular config extends detected at {}", path.display()),
            ));
        }
        if self.root_base_dir.is_none() {
            self.root_base_dir = canonical.parent().map(Path::to_path_buf);
        }
        let outcome = self.load_and_apply(&canonical, path);
        self.active_stack.remove(&canonical);
        if outcome.is_ok() {
            self.loaded_files.insert(canonical);
        }
        outcome
    }

    fn load_and_apply(&mut self, canonical: &Path, display_path: &Path) -> io::Result<()> {
        let raw = fs::read_to_string(canonical)?;
        let parsed: RawConfig = toml::from_str(&raw).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid config {}: {error}", display_path.display()),
            )
        })?;
        if let Some(ref extends_list) = parsed.extends {
            self.apply_extends(extends_list, canonical)?;
        }
        self.apply_parsed(parsed)
    }

    fn apply_extends(&mut self, extends_list: &[String], current_file: &Path) -> io::Result<()> {
        let base_dir = current_file.parent().unwrap_or_else(|| Path::new("."));
        for entry in extends_list {
            if let Some(preset_map) = preset_rules(entry) {
                for (rule_id, severity) in preset_map {
                    self.explicit_rules.remove(&rule_id);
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
        if let Some(partial_limits) = parsed.limits {
            merge_limits_config(&mut self.config.limits, partial_limits);
        }
        if let Some(naming) = parsed.naming {
            merge_naming_config(&mut self.config.naming, naming);
        }
        for block_spec in parsed.config {
            self.config
                .user_config_blocks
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
