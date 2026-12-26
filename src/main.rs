use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

use crate::config::LintConfig;
use crate::file_discovery::collect_target_files;
use crate::lint::rule_registry::{Profile, Rule, RuleCatalog, RuleRegistry};

mod config;
mod discover;
mod file_discovery;
mod lint;
mod parsers;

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

#[derive(Subcommand)]
enum Commands {
    Index {
        #[arg(long, value_enum, default_value_t = IndexFormat::Json)]
        format: IndexFormat,
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    Lint {
        #[arg(long, value_enum, default_value_t = LintFormat::Text)]
        format: LintFormat,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long, value_enum)]
        profile: Option<Profile>,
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
        Commands::Lint {
            format,
            config: config_path,
            profile,
            paths,
        } => run_lint_command(format, config_path.as_deref(), profile, &paths),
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
) -> std::io::Result<lint::LintReport> {
    let builtin_rules = lint::rules::builtin_rules();
    let catalog = RuleCatalog::from_rules(&builtin_rules);
    let mut config = LintConfig::load(config_path, profile, paths, &catalog)?;
    let files = collect_target_files(paths, &config.excludes, config.base_dir.as_deref())?;
    let custom_rules: Vec<Box<dyn Rule>> = config
        .take_custom_rules()
        .into_iter()
        .map(|rule| Box::new(rule) as Box<dyn Rule>)
        .collect();
    let registry = RuleRegistry::new(catalog, builtin_rules, custom_rules);
    lint::run_lint(&files, &registry, &config)
}

fn print_lint_report(format: LintFormat, report: &lint::LintReport) -> ExitCode {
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

fn print_json_report(report: &lint::LintReport) -> ExitCode {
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

fn print_text_report(report: &lint::LintReport) {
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
