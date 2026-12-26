mod block_options;
pub mod code_presets;
pub mod settings;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use globset::GlobSet;
use serde::Deserialize;

use crate::engine::{
    AsciiOptions, FilePlan, FilePolicy, GraphOptions, LimitsConfig, MarkdownOptions, NamingConfig,
    Profile, RuleCatalog, RuleOptions, Severity,
};
use crate::file_discovery::{compile_glob_set, normalize_match_key};
use crate::parsers::{parser_kind_from_name, ParserKind};

use block_options::{
    compile_block_options, merge_block_options, CompiledBlockOptions, RawBlockOptions,
};
use code_presets::{default_preset_blocks, is_default_text_extension};
use settings::{merge_limits_config, merge_naming_config, PartialLimitsConfig, RawNamingConfig};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomRuleConfig {
    pub id: String,
    #[serde(rename = "match")]
    pub match_kind: String,
    pub severity: Severity,
    pub message: String,
    #[serde(default)]
    pub files: Vec<String>,
    pub pattern: Option<String>,
    pub selector: Option<String>,
    #[serde(default)]
    pub languages: Vec<String>,
    pub query: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigBlockSpec {
    #[serde(default)]
    files: Vec<String>,
    parser: Option<String>,
    #[serde(default)]
    rules: HashMap<String, Severity>,
    allow_doc_unicode: Option<bool>,
    test_scope: Option<bool>,
    ascii_allow_ranges: Option<Vec<[u32; 2]>>,
    ascii_allow_categories: Option<Vec<String>>,
    frontmatter_keys: Option<Vec<String>>,
    citations_message: Option<String>,
    citation_skip_extensions: Option<Vec<String>>,
    citation_skip_names: Option<Vec<String>>,
    uncited_importers_message: Option<String>,
    unresolved_refs_message: Option<String>,
    glossary: Option<Vec<String>>,
    allow_refs: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
struct CompiledConfigBlock {
    files: Option<GlobSet>,
    parser: Option<ParserKind>,
    rules: HashMap<String, Severity>,
    allow_doc_unicode: Option<bool>,
    test_scope: Option<bool>,
    check_max_file_lines: Option<bool>,
    options: CompiledBlockOptions,
}

#[derive(Debug, Clone)]
pub struct LintConfig {
    pub profile: Profile,
    pub base_dir: Option<PathBuf>,
    pub excludes: GlobSet,
    rules: HashMap<String, Severity>,
    explicit_rule_ids: HashSet<String>,
    limits: LimitsConfig,
    naming: NamingConfig,
    preset_blocks: Vec<CompiledConfigBlock>,
    user_config_blocks: Vec<CompiledConfigBlock>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    extends: Option<Vec<String>>,
    profile: Option<Profile>,
    ignores: Option<Vec<String>>,
    rules: Option<HashMap<String, Severity>>,
    limits: Option<PartialLimitsConfig>,
    naming: Option<RawNamingConfig>,
    #[serde(default)]
    config: Vec<ConfigBlockSpec>,
    #[serde(default)]
    custom_rules: Vec<CustomRuleConfig>,
}

impl LintConfig {
    pub fn try_default(catalog: &RuleCatalog) -> io::Result<Self> {
        Ok(Self {
            profile: Profile::Strict,
            base_dir: None,
            excludes: GlobSet::empty(),
            rules: catalog.default_rules(Profile::Strict),
            explicit_rule_ids: HashSet::new(),
            limits: LimitsConfig::default(),
            naming: NamingConfig {
                allow_identifiers: Vec::new(),
                allow_functions: vec!["main".to_string()],
            },
            preset_blocks: compile_default_blocks(catalog)?,
            user_config_blocks: Vec::new(),
        })
    }

    pub fn load(
        explicit_path: Option<&Path>,
        cli_profile: Option<Profile>,
        roots: &[PathBuf],
        catalog: &RuleCatalog,
    ) -> io::Result<(Self, Vec<CustomRuleConfig>)> {
        let candidate = match explicit_path {
            Some(path) => Some(path.to_path_buf()),
            None => find_config_near(roots),
        };
        let mut config = Self::try_default(catalog)?;
        let mut explicit_rules = HashMap::new();
        let mut custom_rules = Vec::new();
        if let Some(path) = candidate {
            let (ignores, custom_specs, root_base_dir) = {
                let mut loader = ConfigLoader::new(&mut config, catalog);
                loader.apply_file(&path)?;
                explicit_rules = loader.explicit_rules;
                (loader.ignores, loader.custom_specs, loader.root_base_dir)
            };
            config.base_dir = root_base_dir;
            config.excludes = compile_glob_set(&ignores)?;
            custom_rules = custom_specs;
        }
        if let Some(profile) = cli_profile {
            apply_profile_defaults(&mut config, catalog, profile, &explicit_rules);
        }
        config.explicit_rule_ids = explicit_rules.into_keys().collect();
        Ok((config, custom_rules))
    }
}

impl FilePolicy for LintConfig {
    fn resolve_file(&self, path: &Path, extension: &str) -> FilePlan {
        let match_key = normalize_match_key(path, self.base_dir.as_deref());
        let mut state = BlockEvalState {
            rules: self.rules.clone(),
            ascii: AsciiOptions::default(),
            markdown: MarkdownOptions::default(),
            graph: GraphOptions::default(),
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
        let builtin_enabled = is_default_text_extension(extension)
            || state.parser_override.is_some()
            || state.matched_explicit_files;
        let check_max_file_lines =
            !state.in_tests && (state.code_file_lines || state.parser_override.is_some());
        FilePlan {
            match_key,
            rules: state.rules,
            parser_override: state.parser_override,
            builtin_enabled,
            in_tests: state.in_tests,
            options: RuleOptions {
                limits: self.limits.clone(),
                naming: self.naming.clone(),
                ascii: state.ascii,
                markdown: state.markdown,
                graph: state.graph,
                check_max_file_lines,
            },
        }
    }
}

struct BlockEvalState {
    rules: HashMap<String, Severity>,
    ascii: AsciiOptions,
    markdown: MarkdownOptions,
    graph: GraphOptions,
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
            state.ascii.allow_doc_unicode = flag;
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
        merge_block_options(
            &block.options,
            &mut state.ascii,
            &mut state.markdown,
            &mut state.graph,
        );
    }
}

fn matches_block_key(block: &CompiledConfigBlock, match_key: &str) -> bool {
    match &block.files {
        Some(glob_set) => glob_set.is_match(match_key),
        None => true,
    }
}

fn compile_default_blocks(catalog: &RuleCatalog) -> io::Result<Vec<CompiledConfigBlock>> {
    let mut blocks = Vec::new();
    for preset_block in default_preset_blocks() {
        let files = Some(compile_glob_set(&preset_block.files)?);
        let rules: HashMap<String, Severity> = preset_block
            .rules
            .into_iter()
            .map(|(rule_id, severity)| (rule_id.to_string(), severity))
            .collect();
        validate_rule_ids(&rules, catalog)?;
        blocks.push(CompiledConfigBlock {
            files,
            parser: None,
            rules,
            allow_doc_unicode: preset_block.allow_doc_unicode,
            test_scope: preset_block.test_scope,
            check_max_file_lines: preset_block.check_max_file_lines,
            options: CompiledBlockOptions::default(),
        });
    }
    Ok(blocks)
}

struct ConfigLoader<'a> {
    config: &'a mut LintConfig,
    catalog: &'a RuleCatalog,
    explicit_rules: HashMap<String, Severity>,
    ignores: Vec<String>,
    custom_specs: Vec<CustomRuleConfig>,
    active_stack: HashSet<PathBuf>,
    loaded_files: HashSet<PathBuf>,
    root_base_dir: Option<PathBuf>,
}

impl<'a> ConfigLoader<'a> {
    fn new(config: &'a mut LintConfig, catalog: &'a RuleCatalog) -> Self {
        Self {
            config,
            catalog,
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
            let preset_profile = match entry.as_str() {
                "preset:core" => Some(Profile::Standard),
                "preset:strict" => Some(Profile::Strict),
                _ => None,
            };
            if let Some(profile) = preset_profile {
                for (rule_id, severity) in self.catalog.default_rules(profile) {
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
        validate_rule_ids(&file_rules, self.catalog)?;
        if let Some(profile) = parsed.profile {
            apply_profile_defaults(self.config, self.catalog, profile, &self.explicit_rules);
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
                .push(compile_config_block(block_spec, self.catalog)?);
        }
        self.custom_specs.extend(parsed.custom_rules);
        Ok(())
    }
}

fn compile_config_block(
    spec: ConfigBlockSpec,
    catalog: &RuleCatalog,
) -> io::Result<CompiledConfigBlock> {
    validate_rule_ids(&spec.rules, catalog)?;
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
    let options = compile_block_options(RawBlockOptions {
        ascii_allow_ranges: spec.ascii_allow_ranges,
        ascii_allow_categories: spec.ascii_allow_categories,
        frontmatter_keys: spec.frontmatter_keys,
        citations_message: spec.citations_message,
        citation_skip_extensions: spec.citation_skip_extensions,
        citation_skip_names: spec.citation_skip_names,
        uncited_importers_message: spec.uncited_importers_message,
        unresolved_refs_message: spec.unresolved_refs_message,
        glossary: spec.glossary,
        allow_refs: spec.allow_refs,
    })?;
    Ok(CompiledConfigBlock {
        files,
        parser,
        rules: spec.rules,
        allow_doc_unicode: spec.allow_doc_unicode,
        test_scope: spec.test_scope,
        check_max_file_lines: None,
        options,
    })
}

fn validate_rule_ids(rules: &HashMap<String, Severity>, catalog: &RuleCatalog) -> io::Result<()> {
    for rule_id in rules.keys() {
        if !catalog.contains(rule_id) {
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
    catalog: &RuleCatalog,
    profile: Profile,
    explicit_rules: &HashMap<String, Severity>,
) {
    config.profile = profile;
    for (rule_id, severity) in catalog.default_rules(profile) {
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
