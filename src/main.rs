use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::OnceLock;

use clap::{Parser, Subcommand, ValueEnum};
use globset::GlobSet;

use crate::config::{CustomRuleConfig, LintConfig};
use crate::engine::{LintReport, Profile, RuleCatalog, RuleRegistry, WorkspaceIndex};
use crate::file_discovery::collect_target_files;
use crate::reference_graph::{canonicalize_root, collect_tracked_files, ReferenceGraph};
use crate::rules::custom_rule::{compile_custom_rules, CustomRuleSpec};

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
    FindSymbols {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long = "name", required = true)]
        names: Vec<String>,
    },
    CheckCitations {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    Impact {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        base: String,
        #[arg(long, conflicts_with = "uncommitted")]
        head: Option<String>,
        #[arg(long, conflicts_with = "head")]
        uncommitted: bool,
        #[arg(long)]
        config: Option<PathBuf>,
    },
    Lint {
        #[arg(long, value_enum, default_value_t = LintFormat::Text)]
        format: LintFormat,
        #[arg(long)]
        root: Option<PathBuf>,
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
        Commands::FindSymbols { root, names } => run_find_symbols_command(&root, &names),
        Commands::CheckCitations { root, paths } => run_check_citations_command(&root, &paths),
        Commands::Impact {
            root,
            base,
            head,
            uncommitted,
            config,
        } => run_impact_command(
            &root,
            &base,
            head.as_deref(),
            uncommitted,
            config.as_deref(),
        ),
        Commands::Lint {
            format,
            root,
            config: config_path,
            profile,
            paths,
        } => run_lint_command(
            format,
            root.as_deref(),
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

fn run_find_symbols_command(root: &Path, names: &[String]) -> ExitCode {
    match discover::symbol_lookup::run_find_symbols(root, names) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Error finding symbols: {error}");
            ExitCode::from(2)
        }
    }
}

fn run_check_citations_command(root: &Path, paths: &[PathBuf]) -> ExitCode {
    match discover::doc_citations::run_check_citations(root, paths) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Error checking citations: {error}");
            ExitCode::from(2)
        }
    }
}

fn run_impact_command(
    root: &Path,
    base: &str,
    head: Option<&str>,
    uncommitted: bool,
    config_path: Option<&Path>,
) -> ExitCode {
    let options = discover::impact::ImpactOptions {
        root,
        base,
        head,
        uncommitted,
        config_path,
    };
    match discover::impact::run_impact(&options) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Error running impact analysis: {error}");
            ExitCode::from(2)
        }
    }
}

fn run_lint_command(
    format: LintFormat,
    root: Option<&Path>,
    config_path: Option<&Path>,
    profile: Option<Profile>,
    paths: &[PathBuf],
) -> ExitCode {
    match execute_lint(paths, root, config_path, profile) {
        Ok(report) => print_lint_report(format, &report),
        Err(error) => {
            eprintln!("Error running lint: {error}");
            ExitCode::from(2)
        }
    }
}

struct LazyWorkspaceIndex {
    root: PathBuf,
    excludes: GlobSet,
    tracked_files: OnceLock<HashSet<PathBuf>>,
    graph: OnceLock<ReferenceGraph>,
}

impl LazyWorkspaceIndex {
    fn new(root: PathBuf, excludes: GlobSet) -> Self {
        Self {
            root,
            excludes,
            tracked_files: OnceLock::new(),
            graph: OnceLock::new(),
        }
    }
}

impl WorkspaceIndex for LazyWorkspaceIndex {
    fn root(&self) -> &Path {
        &self.root
    }

    fn ensure_graph_indexed(&self) -> io::Result<()> {
        if self.graph.get().is_some() {
            return Ok(());
        }
        let built = ReferenceGraph::build(&self.root, &self.excludes)?;
        let _ = self.graph.set(built);
        Ok(())
    }

    fn ensure_files_indexed(&self) -> io::Result<()> {
        if self.graph.get().is_some() || self.tracked_files.get().is_some() {
            return Ok(());
        }
        let canonical_root = canonicalize_root(&self.root)?;
        let tracked = collect_tracked_files(&canonical_root, &self.excludes)?;
        let _ = self.tracked_files.set(tracked);
        Ok(())
    }

    fn has_tracked_file(&self, relative_path: &Path) -> Option<bool> {
        if let Some(graph) = self.graph.get() {
            return Some(graph.has_tracked_file(relative_path));
        }
        self.tracked_files
            .get()
            .map(|tracked| tracked.contains(relative_path))
    }

    fn reference_graph(&self) -> Option<&ReferenceGraph> {
        self.graph.get()
    }
}

fn execute_lint(
    paths: &[PathBuf],
    root: Option<&Path>,
    config_path: Option<&Path>,
    profile: Option<Profile>,
) -> io::Result<LintReport> {
    let builtin_rules = rules::builtin_rules();
    let catalog = RuleCatalog::from_rules(&builtin_rules);
    let (mut config, custom_configs) = LintConfig::load(config_path, profile, paths, &catalog)?;
    if let Some(root_path) = root {
        config.base_dir = Some(canonicalize_root(root_path)?);
    }
    let custom_specs = custom_configs
        .into_iter()
        .map(to_custom_rule_spec)
        .collect();
    let custom_rules = compile_custom_rules(custom_specs)?;
    let files = collect_target_files(paths, &config.excludes, config.base_dir.as_deref())?;
    let registry = RuleRegistry::new(catalog, builtin_rules, custom_rules);
    let workspace_root = config
        .base_dir
        .clone()
        .unwrap_or_else(|| infer_workspace_root(paths));
    let workspace = LazyWorkspaceIndex::new(workspace_root, config.excludes.clone());
    engine::run_lint(&files, &registry, &config, Some(&workspace))
}

fn infer_workspace_root(paths: &[PathBuf]) -> PathBuf {
    let mut iter = paths.iter().map(|path| {
        if path.is_file() {
            path.parent()
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf()
        } else {
            path.clone()
        }
    });
    let Some(mut common) = iter.next() else {
        return std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    };
    for next in iter {
        while !next.starts_with(&common) {
            if !common.pop() {
                return std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            }
        }
    }
    if common.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        common
    }
}

fn to_custom_rule_spec(config: CustomRuleConfig) -> CustomRuleSpec {
    CustomRuleSpec {
        id: config.id,
        match_kind: config.match_kind,
        severity: config.severity,
        message: config.message,
        files: config.files,
        pattern: config.pattern,
        selector: config.selector,
        languages: config.languages,
        query: config.query,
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
