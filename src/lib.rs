//! Two-stage Hard + Soft dependency DAG analyzer and option-space pruner.
//!
//! `decision-dag` models architectural RFCs and multi-choice design specs as:
//! 1. **Stage 1 (Hard Dependency DAG):** Strict technical blockers, conditional applicability
//!    (`active_when`), Kahn topological waves, and cycle detection.
//! 2. **Stage 2 (Soft Dependency Layer):** Shared-infrastructure synergies, ROI coupling, and
//!    discouraged options overlaid onto the Hard DAG to classify decision independence and prune
//!    coherent option combinations.

mod dag;
pub mod error;
pub mod model;
mod prune;

pub use error::DecisionDagError;
pub use model::{
    ActiveWhen, AnalysisMetrics, AnalysisReport, DEFAULT_MAX_COMBINATIONS, DecisionManifest,
    DecisionReport, DecisionSpec, HardDep, HardEdgeTrigger, HardGraphEdge, IndependenceClass,
    SoftCluster, SoftDep, SoftDepKind, SoftEdgeDetail, SoftEdgeTrigger, SoftGraphEdge, SoftTarget,
    StartingDecisions,
};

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
