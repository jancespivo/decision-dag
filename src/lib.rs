//! Two-stage Hard + Soft dependency DAG analyzer and option-space pruner.
//!
//! `decision-dag` models architectural RFCs and multi-choice design specs as:
//! 1. **Stage 1 (Hard Dependency DAG):** Strict technical blockers, conditional applicability
//!    (`active_when`), Kahn topological waves, and cycle detection.
//! 2. **Stage 2 (Soft Dependency Layer):** Shared-infrastructure synergies, ROI coupling, and
//!    discouraged options overlaid onto the Hard DAG to classify decision independence and prune
//!    coherent option combinations.

pub mod dag;
pub mod error;
pub mod model;
pub mod prune;
pub mod render;

#[cfg(feature = "mcp")]
pub mod mcp;

use std::path::Path;

pub use error::DecisionDagError;
pub use model::{
    ActiveWhen, AnalysisMetrics, AnalysisReport, DEFAULT_MAX_COMBINATIONS, DecisionManifest,
    DecisionReport, DecisionSpec, GraphEdge, HardDep, IndependenceClass, SoftCluster, SoftDep,
    SoftEdgeDetail, SoftTarget, StartingDecisions,
};
pub use render::render_markdown;

/// Output format supported by [`analyze_manifest_to_string`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Human-readable Markdown report with embedded Mermaid dependency graph.
    Markdown,
    /// Structured JSON serialization of [`AnalysisReport`].
    Json,
}

/// Parses a JSON string into a [`DecisionManifest`] without validating graph edges.
pub fn parse_manifest_json(json_str: &str) -> Result<DecisionManifest, DecisionDagError> {
    Ok(serde_json::from_str(json_str)?)
}

/// Reads and parses a [`DecisionManifest`] JSON file from disk.
pub fn load_manifest_file(path: &Path) -> Result<DecisionManifest, DecisionDagError> {
    let raw = std::fs::read_to_string(path).map_err(|source| DecisionDagError::Io {
        path: path.display().to_string(),
        source,
    })?;
    parse_manifest_json(&raw)
}

/// Validates a [`DecisionManifest`] schema and verifies its Hard DAG is acyclic.
pub fn validate_manifest(manifest: &DecisionManifest) -> Result<(), DecisionDagError> {
    dag::validate_manifest(manifest)
}

/// Runs Stage 1 Hard DAG analysis, Stage 2 Soft Overlay, and combination pruning.
pub fn analyze_manifest(
    manifest: &DecisionManifest,
    max_combinations: usize,
) -> Result<AnalysisReport, DecisionDagError> {
    let validated = dag::validate_internal(manifest)?;
    let hard = dag::build_hard_dag(manifest, &validated)?;
    let soft = dag::analyze_soft_layer(manifest, &validated, &hard);
    prune::prune_combination_space(manifest, &validated, &hard, &soft, max_combinations)
}

/// Analyzes a manifest and formats the result as Markdown or JSON.
pub fn analyze_manifest_to_string(
    manifest: &DecisionManifest,
    format: OutputFormat,
    max_combinations: usize,
) -> Result<String, DecisionDagError> {
    let report = analyze_manifest(manifest, max_combinations)?;
    match format {
        OutputFormat::Markdown => Ok(render_markdown(&report)),
        OutputFormat::Json => Ok(serde_json::to_string_pretty(&report)?),
    }
}

/// Returns the JSON Schema for [`DecisionManifest`] as a pretty-printed JSON string.
pub fn manifest_json_schema() -> Result<String, DecisionDagError> {
    let schema = schemars::schema_for!(DecisionManifest);
    Ok(serde_json::to_string_pretty(&schema)?)
}
