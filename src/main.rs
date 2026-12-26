use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

use crate::config::{CustomRuleConfig, LintConfig};
use crate::engine::{LintReport, Profile, RuleCatalog, RuleRegistry};
use crate::file_discovery::collect_target_files;
use crate::rules::regex_rule::{compile_custom_rules, RegexRuleSpec};

mod config;
mod discover;
mod engine;
mod file_discovery;
mod import_resolve;
mod parsers;
mod reference_graph;
mod rules;

#[derive(Parser)]
#[command(
    name = "alterlife-lint",
    version,
    about = "Native Tree-sitter AST indexer and deterministic polyglot linter"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum IndexFormat {
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum LintFormat {
    Text,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum CliProfile {
    Strict,
    Standard,
}

impl From<CliProfile> for Profile {
    fn from(profile: CliProfile) -> Self {
        match profile {
            CliProfile::Strict => Profile::Strict,
            CliProfile::Standard => Profile::Standard,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    Index {
        #[arg(long, value_enum, default_value_t = IndexFormat::Json)]
        format: IndexFormat,
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    FindImporters {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(required = true)]
        targets: Vec<PathBuf>,
    },
    Lint {
        #[arg(long, value_enum, default_value_t = LintFormat::Text)]
        format: LintFormat,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long, value_enum)]
        profile: Option<CliProfile>,
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Index {
            format: IndexFormat::Json,
            paths,
        } => run_index_command(&paths),
        Commands::FindImporters { root, targets } => run_find_importers_command(&root, &targets),
        Commands::Lint {
            format,
            config: config_path,
            profile,
            paths,
        } => run_lint_command(
            format,
            config_path.as_deref(),
            profile.map(Profile::from),
            &paths,
        ),
    }
}

fn run_index_command(paths: &[PathBuf]) -> ExitCode {
    match discover::file_index::run_index(paths) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Error indexing paths: {error}");
            ExitCode::from(2)
        }
    }
}

fn run_find_importers_command(root: &Path, targets: &[PathBuf]) -> ExitCode {
    match discover::importer_lookup::run_find_importers(root, targets) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Error finding importers: {error}");
            ExitCode::from(2)
        }
    }
}

fn run_lint_command(
    format: LintFormat,
    config_path: Option<&Path>,
    profile: Option<Profile>,
    paths: &[PathBuf],
) -> ExitCode {
    match execute_lint(paths, config_path, profile) {
        Ok(report) => print_lint_report(format, &report),
        Err(error) => {
            eprintln!("Error running lint: {error}");
            ExitCode::from(2)
        }
    }
}

fn execute_lint(
    paths: &[PathBuf],
    config_path: Option<&Path>,
    profile: Option<Profile>,
) -> std::io::Result<LintReport> {
    let builtin_rules = rules::builtin_rules();
    let catalog = RuleCatalog::from_rules(&builtin_rules);
    let (config, custom_configs) = LintConfig::load(config_path, profile, paths, &catalog)?;
    let custom_specs = custom_configs.into_iter().map(to_regex_rule_spec).collect();
    let custom_rules = compile_custom_rules(custom_specs)?;
    let files = collect_target_files(paths, &config.excludes, config.base_dir.as_deref())?;
    let registry = RuleRegistry::new(catalog, builtin_rules, custom_rules);
    engine::run_lint(&files, &registry, &config)
}

fn to_regex_rule_spec(config: CustomRuleConfig) -> RegexRuleSpec {
    RegexRuleSpec {
        id: config.id,
        match_kind: config.match_kind,
        severity: config.severity,
        message: config.message,
        files: config.files,
        pattern: config.pattern,
    }
}

fn print_lint_report(format: LintFormat, report: &LintReport) -> ExitCode {
    if format == LintFormat::Json {
        return print_json_report(report);
    }
    print_text_report(report);
    if report.has_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn print_json_report(report: &LintReport) -> ExitCode {
    match serde_json::to_string_pretty(&report.diagnostics) {
        Ok(json) => {
            println!("{json}");
            if report.has_errors() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            eprintln!("Error serializing lint report: {error}");
            ExitCode::from(2)
        }
    }
}

fn print_text_report(report: &LintReport) {
    for diagnostic in &report.diagnostics {
        eprintln!(
            "{}:{}:{}: [{}] {} ({})",
            diagnostic.path,
            diagnostic.line,
            diagnostic.column,
            diagnostic.rule,
            diagnostic.message,
            diagnostic.severity.as_str()
        );
    }
}
