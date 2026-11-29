//! Error types returned by `decision-dag` validation, graph analysis, and pruning.

use thiserror::Error;

/// Errors produced when validating or analyzing a decision manifest.
#[derive(Debug, Error)]
pub enum DecisionDagError {
    /// Manifest violated structural or referential integrity rules.
    #[error("invalid decision manifest: {0}")]
    Validation(String),

    /// Hard dependency graph contains a directed cycle.
    #[error(
        "hard dependency cycle detected: {} (nodes: {})",
        cycle_path.join(" -> "),
        nodes.join(", ")
    )]
    CycleDetected {
        /// Ordered cycle path (`["A", "B", "A"]`).
        cycle_path: Vec<String>,
        /// Participating node IDs in the cycle component.
        nodes: Vec<String>,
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
