use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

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
#[serde(default)]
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
#[serde(default)]
pub struct NamingConfig {
    pub allow_identifiers: Vec<String>,
    pub allow_functions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LintConfig {
    pub profile: Profile,
    pub exclude: Vec<String>,
    pub rules: HashMap<String, Severity>,
    pub limits: LimitsConfig,
    pub naming: NamingConfig,
}

const CORE_ERROR_RULES: &[&str] = &[
    "syntax",
    "ascii",
    "skill-frontmatter",
    "no-todo",
    "section-divider-comment",
    "no-unsafe",
    "no-unwrap",
    "no-suppression",
    "transition-identifier",
    "gof-pattern-name",
];

const STRICT_QUALITY_RULES: &[&str] = &[
    "max-file-lines",
    "max-comment-ratio",
    "max-function-lines",
    "max-statements",
    "max-complexity",
    "max-cognitive-complexity",
    "max-nesting",
    "max-params",
    "max-returns",
    "max-chain-depth",
    "no-else-after-return",
    "no-redundant-boolean",
    "no-commented-code",
    "no-narration-comment",
    "no-swallowed-error",
    "no-debug-print",
    "vague-identifier",
    "abbreviated-identifier",
    "vague-function-name",
    "boolean-predicate-name",
    "ticket-test-name",
    "single-letter-id",
    "unreachable-code",
    "unused-local",
    "unused-import",
    "unused-private-fn",
];

impl Default for LintConfig {
    fn default() -> Self {
        let rules = build_default_rules(Profile::Strict);
        Self {
            profile: Profile::Strict,
            exclude: Vec::new(),
            rules,
            limits: LimitsConfig::default(),
            naming: NamingConfig {
                allow_identifiers: Vec::new(),
                allow_functions: vec![
                    "main".to_string(),
                    "getStaticPaths".to_string(),
                    "load".to_string(),
                ],
            },
        }
    }
}

fn build_default_rules(profile: Profile) -> HashMap<String, Severity> {
    let mut rules = HashMap::new();
    for rule in CORE_ERROR_RULES {
        rules.insert((*rule).to_string(), Severity::Error);
    }
    let quality_sev = match profile {
        Profile::Strict => Severity::Error,
        Profile::Standard => Severity::Warn,
    };
    for rule in STRICT_QUALITY_RULES {
        rules.insert((*rule).to_string(), quality_sev);
    }
    rules
}

impl LintConfig {
    pub fn rule_severity(&self, rule: &str) -> Severity {
        self.rules.get(rule).copied().unwrap_or(Severity::Warn)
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
        let mut config = Self::default();
        let explicit_rules = match candidate {
            Some(path) => apply_toml_file(&path, &mut config)?,
            None => HashMap::new(),
        };
        if let Some(profile) = cli_profile {
            apply_profile_defaults(&mut config, profile, &explicit_rules);
        }
        Ok(config)
    }
}

fn apply_toml_file(path: &Path, config: &mut LintConfig) -> io::Result<HashMap<String, Severity>> {
    let raw = fs::read_to_string(path)?;
    let parsed: PartialConfig =
        toml::from_str(&raw).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let explicit_rules = parsed.rules.unwrap_or_default();

    if let Some(profile) = parsed.profile {
        apply_profile_defaults(config, profile, &explicit_rules);
    }
    for (key, severity) in &explicit_rules {
        config.rules.insert(key.clone(), *severity);
    }
    if let Some(exclude) = parsed.exclude {
        config.exclude = exclude;
    }
    if let Some(limits) = parsed.limits {
        config.limits = limits;
    }
    if let Some(naming) = parsed.naming {
        merge_naming_config(&mut config.naming, naming);
    }
    Ok(explicit_rules)
}

fn merge_naming_config(target: &mut NamingConfig, incoming: NamingConfig) {
    for ident in incoming.allow_identifiers {
        if !target.allow_identifiers.contains(&ident) {
            target.allow_identifiers.push(ident);
        }
    }
    for func in incoming.allow_functions {
        if !target.allow_functions.contains(&func) {
            target.allow_functions.push(func);
        }
    }
}

fn apply_profile_defaults(
    config: &mut LintConfig,
    profile: Profile,
    explicit_rules: &HashMap<String, Severity>,
) {
    config.profile = profile;
    for (key, severity) in build_default_rules(profile) {
        if !explicit_rules.contains_key(&key) {
            config.rules.insert(key, severity);
        }
    }
}

#[derive(Debug, Deserialize)]
struct PartialConfig {
    profile: Option<Profile>,
    exclude: Option<Vec<String>>,
    rules: Option<HashMap<String, Severity>>,
    limits: Option<LimitsConfig>,
    naming: Option<NamingConfig>,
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
    let abs = fs::canonicalize(root).or_else(|_| {
        std::env::current_dir().map(|cwd| {
            if root.is_absolute() {
                root.to_path_buf()
            } else {
                cwd.join(root)
            }
        })
    });
    let resolved = abs.ok()?;
    if resolved.is_file() {
        return resolved.parent().map(Path::to_path_buf);
    }
    Some(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_defaults_and_naming_merges_preserve_core_and_entrypoints() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-config");
        let nested = base.join("sub");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&nested).unwrap();

        let cfg_file = base.join("alterlife-lint.toml");
        fs::write(
            &cfg_file,
            "profile = \"standard\"\n[rules]\nmax-complexity = \"off\"\n[naming]\nallow_functions = [\"handler\"]\n",
        )
        .unwrap();

        let loaded = LintConfig::load(None, Some(Profile::Strict), &[nested]).unwrap();
        assert_eq!(loaded.profile, Profile::Strict);
        assert_eq!(loaded.rule_severity("max-complexity"), Severity::Off);
        assert_eq!(loaded.rule_severity("max-nesting"), Severity::Error);
        assert!(loaded.naming.allow_functions.contains(&"main".to_string()));
        assert!(loaded
            .naming
            .allow_functions
            .contains(&"handler".to_string()));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn malformed_toml_returns_invalid_data_error() {
        let base = std::env::temp_dir().join("alterlife-lint-unit-bad-toml");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let bad_cfg = base.join("bad.toml");
        fs::write(&bad_cfg, "profile = [unclosed\n").unwrap();

        let load_error = LintConfig::load(Some(&bad_cfg), None, &[]).unwrap_err();
        assert_eq!(load_error.kind(), io::ErrorKind::InvalidData);

        let _ = fs::remove_dir_all(&base);
    }
}
