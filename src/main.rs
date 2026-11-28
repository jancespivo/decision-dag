//! CLI and MCP server entrypoint for `decision-dag`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use decision_dag::{
    DEFAULT_MAX_COMBINATIONS, OutputFormat, analyze_manifest_to_string, load_manifest_file,
    manifest_json_schema, validate_manifest,
};

/// Two-stage Hard + Soft dependency DAG analyzer for RFCs and architectural decisions.
#[derive(Debug, Parser)]
#[command(name = "decision-dag", version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Analyze a decision manifest and print the Hard+Soft DAG, independence classes, and pruned profiles.
    Analyze {
        /// Path to the `*.dag.json` manifest file.
        manifest: PathBuf,
        /// Output format (`md` or `json`).
        #[arg(long, value_enum, default_value_t = CliFormat::Md)]
        format: CliFormat,
        /// Maximum raw Cartesian combinations permitted before aborting.
        #[arg(long, default_value_t = DEFAULT_MAX_COMBINATIONS)]
        max_combinations: usize,
    },
    /// Validate a decision manifest and check the Hard DAG for cycles.
    Validate {
        /// Path to the `*.dag.json` manifest file.
        manifest: PathBuf,
    },
    /// Print the manifest JSON Schema.
    Schema,
    /// Run as an MCP (Model Context Protocol) server over stdio.
    #[cfg(feature = "mcp")]
    Mcp,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliFormat {
    Md,
    Json,
}

impl From<CliFormat> for OutputFormat {
    fn from(value: CliFormat) -> Self {
        match value {
            CliFormat::Md => Self::Markdown,
            CliFormat::Json => Self::Json,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match cli.command {
        Commands::Analyze {
            manifest,
            format,
            max_combinations,
        } => {
            let loaded = load_manifest_file(&manifest)?;
            let out = analyze_manifest_to_string(&loaded, format.into(), max_combinations)?;
            println!("{out}");
            Ok(())
        }
        Commands::Validate { manifest } => {
            let loaded = load_manifest_file(&manifest)?;
            validate_manifest(&loaded)?;
            println!(
                "Valid manifest `{}` ({} decisions, {} hard_deps, {} soft_deps).",
                loaded.title,
                loaded.decisions.len(),
                loaded.hard_deps.len(),
                loaded.soft_deps.len()
            );
            Ok(())
        }
        Commands::Schema => {
            let schema = manifest_json_schema()?;
            println!("{schema}");
            Ok(())
        }
        #[cfg(feature = "mcp")]
        Commands::Mcp => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(decision_dag::mcp::run_stdio_server())
        }
    }
}
