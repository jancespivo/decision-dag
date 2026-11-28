//! Error types returned by `decision-dag` validation, graph analysis, and pruning.

use thiserror::Error;

/// Errors produced when loading, validating, or analyzing a decision manifest.
#[derive(Debug, Error)]
pub enum DecisionDagError {
    /// Failed to read a manifest file from disk.
    #[error("failed to read manifest `{path}`: {source}")]
    Io {
        /// File path that failed to read.
        path: String,
        /// Underlying OS I/O error.
        #[source]
        source: std::io::Error,
    },

    /// Failed to parse manifest JSON.
    #[error("invalid manifest JSON: {0}")]
    Json(#[from] serde_json::Error),

    /// Manifest violated structural or referential integrity rules.
    #[error("invalid decision manifest: {0}")]
    Validation(String),

    /// Hard dependency graph contains a directed cycle.
    #[error("hard dependency cycle detected: {cycle_path} (nodes: {nodes})")]
    CycleDetected {
        /// Human-readable cycle path (`A -> B -> A`).
        cycle_path: String,
        /// Comma-separated cycle participant IDs.
        nodes: String,
    },

    /// Raw Cartesian combination space exceeded the configured safety ceiling.
    #[error(
        "raw Cartesian space ({raw_count}) exceeds max_combinations limit ({max_combinations})"
    )]
    CombinationLimitExceeded {
        /// Total raw Cartesian combinations.
        raw_count: usize,
        /// Configured upper bound.
        max_combinations: usize,
    },
}
