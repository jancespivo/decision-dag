//! Serializable manifest schema and output report structures for `decision-dag`.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Default upper limit on raw Cartesian combinations enumerated during pruning.
pub const DEFAULT_MAX_COMBINATIONS: usize = 200_000;

/// Maximum core-profile rows rendered directly in Markdown before omitting the full table.
pub const MAX_MARKDOWN_SOFT_PROFILE_ROWS: usize = 32;

/// Input decision manifest defining decisions, options, hard dependencies, and soft dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DecisionManifest {
    /// Human-readable title for the decision suite or RFC group.
    pub title: String,
    /// Ordered list of discrete decisions in the suite.
    pub decisions: Vec<DecisionSpec>,
    /// Hard technical dependencies forming a directed acyclic graph.
    #[serde(default)]
    pub hard_deps: Vec<HardDep>,
    /// Soft dependencies (ROI, shared infrastructure, synergies) layered over the Hard DAG.
    #[serde(default)]
    pub soft_deps: Vec<SoftDep>,
}

/// Conditional activation rule tying a decision's applicability to an upstream option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActiveWhen {
    /// Upstream decision ID that controls whether this decision is active.
    pub decision: String,
    /// Upstream option values under which this decision becomes active.
    #[serde(rename = "in")]
    pub in_options: Vec<String>,
}

/// Single discrete decision with named options and optional conditional applicability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DecisionSpec {
    /// Unique identifier for the decision (for example `O1`, `G-Choice`).
    pub id: String,
    /// Owning RFC, ADR, or specification document identifier.
    #[serde(default)]
    pub rfc: String,
    /// Short human-readable label for diagrams and tables.
    #[serde(default)]
    pub label: String,
    /// Candidate options for this decision (must contain at least one unique option).
    pub options: Vec<String>,
    /// Options excluded from the Recommended Coherent set.
    #[serde(default)]
    pub discouraged: Vec<String>,
    /// Optional upstream activation predicate; inactive decisions normalize to `"N/A"`.
    #[serde(default)]
    pub active_when: Option<ActiveWhen>,
}

/// Hard technical dependency stating that `from` depends on upstream `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HardDep {
    /// Downstream decision ID.
    pub from: String,
    /// Upstream decision ID that must be decided first.
    pub to: String,
    /// Optional option of `from` that triggers this hard dependency; applies unconditionally if omitted.
    #[serde(default)]
    pub when_option: Option<String>,
    /// Allowed upstream options of `to`; `None` represents an ordering-only dependency.
    #[serde(default)]
    pub requires_any_of: Option<Vec<String>>,
    /// Rationale for this dependency edge.
    #[serde(default)]
    pub reason: String,
}

/// Target preference clause inside a soft dependency rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SoftTarget {
    /// Target decision ID.
    pub to: String,
    /// Preferred option values on `to`.
    pub prefers_any_of: Vec<String>,
}

/// Soft dependency rule overlaid on top of the Hard DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SoftDep {
    /// When `from == when_option`, `to` should select one of `prefers_any_of`.
    SoftRequires {
        /// Triggering decision ID.
        from: String,
        /// Triggering option on `from`.
        when_option: String,
        /// Preferred upstream/sibling decision ID.
        to: String,
        /// Preferred option values on `to`.
        prefers_any_of: Vec<String>,
        /// Rationale for this soft coupling.
        #[serde(default)]
        reason: String,
    },
    /// When `from == when_option`, at least one target in `targets` should be satisfied.
    SoftRequiresAny {
        /// Triggering decision ID.
        from: String,
        /// Triggering option on `from`.
        when_option: String,
        /// Candidate target clauses (`OR` across targets).
        targets: Vec<SoftTarget>,
        /// Rationale for this soft coupling.
        #[serde(default)]
        reason: String,
    },
    /// When `from == when_option`, sibling `targets` are expected in the Recommended Coherent set.
    SoftSynergy {
        /// Triggering decision ID.
        from: String,
        /// Triggering option on `from`.
        when_option: String,
        /// Synergistic sibling targets.
        targets: Vec<SoftTarget>,
        /// Require all targets (`true`, default) or at least one (`false`).
        #[serde(default = "default_true")]
        require_all: bool,
        /// Rationale for this synergy.
        #[serde(default)]
        reason: String,
    },
}

const fn default_true() -> bool {
    true
}

impl SoftDep {
    /// Returns the triggering `(from, when_option)` pair for this soft dependency.
    #[must_use]
    pub fn trigger(&self) -> (&str, &str) {
        match self {
            Self::SoftRequires {
                from, when_option, ..
            }
            | Self::SoftRequiresAny {
                from, when_option, ..
            }
            | Self::SoftSynergy {
                from, when_option, ..
            } => (from.as_str(), when_option.as_str()),
        }
    }

    /// Returns the human-readable reason string for this soft dependency.
    #[must_use]
    pub fn reason(&self) -> &str {
        match self {
            Self::SoftRequires { reason, .. }
            | Self::SoftRequiresAny { reason, .. }
            | Self::SoftSynergy { reason, .. } => reason.as_str(),
        }
    }

    /// Returns the variant name (`soft_requires`, `soft_requires_any`, or `soft_synergy`).
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::SoftRequires { .. } => "soft_requires",
            Self::SoftRequiresAny { .. } => "soft_requires_any",
            Self::SoftSynergy { .. } => "soft_synergy",
        }
    }
}

/// Four-class independence classification derived from the Hard DAG and Soft Overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum IndependenceClass {
    /// Zero hard edges and zero soft edges; safe to decide freely in any order.
    StrictlyIndependent,
    /// Zero hard blockers or dependents, but participates in soft synergies or shared clusters.
    HardIndependentSoftCoupled,
    /// Upstream hard blocker with zero upstream hard dependencies of its own.
    HardFoundational,
    /// Has both upstream hard blockers and downstream hard dependents.
    HardIntermediate,
    /// Downstream hard consumer with zero downstream hard dependents.
    HardDependent,
}

impl IndependenceClass {
    /// Returns the canonical display label matching the architectural specification.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::StrictlyIndependent => "Strictly Independent",
            Self::HardIndependentSoftCoupled => "Hard-Independent / Soft-Coupled",
            Self::HardFoundational => "Hard-Foundational",
            Self::HardIntermediate => "Hard-Intermediate (Foundational + Dependent)",
            Self::HardDependent => "Hard-Dependent",
        }
    }
}

/// Directed edge used for graph visualization and soft cluster explanation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEdge {
    /// Upstream or source node ID.
    pub from: String,
    /// Downstream or target node ID.
    pub to: String,
    /// Human-readable edge annotation.
    pub label: String,
}

/// Soft-coupled edge detail inside a cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftEdgeDetail {
    /// Triggering decision ID.
    pub from: String,
    /// Target decision ID.
    pub to: String,
    /// Soft rule kind (`soft_requires`, `soft_requires_any`, `soft_synergy`).
    pub kind: String,
    /// Triggering option on `from`.
    pub when_option: String,
    /// Rationale for the edge.
    pub reason: String,
}

/// Connected component of decisions linked by soft dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftCluster {
    /// 1-based cluster index.
    pub cluster_id: usize,
    /// Decisions participating in this cluster.
    pub decisions: Vec<String>,
    /// Soft dependency edges within this cluster.
    pub edges: Vec<SoftEdgeDetail>,
}

/// Per-decision analysis summary ordered by independence and topological wave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionReport {
    /// Decision ID.
    pub id: String,
    /// Owning RFC or ADR reference.
    pub rfc: String,
    /// Short label.
    pub label: String,
    /// Zero-based topological wave index from Stage 1 Hard DAG.
    pub wave: usize,
    /// Independence classification across Stage 1 + Stage 2.
    pub class: IndependenceClass,
    /// Upstream hard blockers.
    pub hard_blockers: Vec<String>,
    /// Directed upstream soft blockers (`soft_requires` / `soft_requires_any` targets).
    pub soft_blockers: Vec<String>,
    /// Downstream hard dependents.
    pub hard_dependents: Vec<String>,
    /// Downstream soft dependents and synergy targets.
    pub soft_dependents: Vec<String>,
    /// Distinct soft-coupled neighbor decision IDs (undirected).
    pub soft_couplings: Vec<String>,
    /// Declared options for this decision.
    pub options: Vec<String>,
    /// Declared discouraged options.
    pub discouraged: Vec<String>,
}

/// Recommended starting decisions ranked by absence of hard and soft blockers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartingDecisions {
    /// Strictly independent decisions (`0` hard blockers, `0` soft blockers, `0` downstream impact).
    pub free_starts: Vec<String>,
    /// Wave-0 decisions with `0` hard blockers and `0` directed soft blockers (excluding `free_starts`).
    pub unblocked_anchors: Vec<String>,
    /// All decisions ordered from least constrained (`hard_blockers`, `soft_blockers`, `wave`) to most dependent.
    pub least_dependent_order: Vec<String>,
}

/// Summary metrics for combination pruning and independence projection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisMetrics {
    /// Product of option counts across all decisions.
    pub raw_cartesian_count: usize,
    /// Unique assignments after collapsing inactive `active_when` decisions to `"N/A"`.
    pub unique_normalized_count: usize,
    /// Assignments satisfying all Stage 1 Hard DAG constraints.
    pub hard_valid_count: usize,
    /// Assignments satisfying Stage 1 + `soft_requires` / `soft_requires_any`.
    pub soft_coherent_count: usize,
    /// Assignments satisfying Stage 2 Soft-Coherent + `soft_synergy` without discouraged options.
    pub recommended_coherent_count: usize,
    /// Distinct core profiles projected across non-strictly-independent decisions (Soft-Coherent).
    pub soft_core_profile_count: usize,
    /// Distinct core profiles projected across non-strictly-independent decisions (Recommended).
    pub recommended_core_profile_count: usize,
    /// Decision IDs classified as `StrictlyIndependent`.
    pub strictly_independent_ids: Vec<String>,
    /// Decision IDs retained in core profile projections.
    pub core_decision_ids: Vec<String>,
    /// Product multiplier contributed by strictly independent decisions in the soft-coherent set.
    pub strictly_independent_soft_multiplier: usize,
    /// Product multiplier contributed by strictly independent decisions in the recommended set.
    pub strictly_independent_recommended_multiplier: usize,
}

/// Complete two-stage analysis output produced by [`crate::analyze_manifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisReport {
    /// Manifest title.
    pub title: String,
    /// Pruning and independence summary metrics.
    pub metrics: AnalysisMetrics,
    /// Decision IDs grouped by Stage 1 Hard DAG wave.
    pub waves: Vec<Vec<String>>,
    /// Starting-decision recommendations and least-dependent ordering.
    pub starting_decisions: StartingDecisions,
    /// Per-decision reports sorted by recommended decision order.
    pub decisions: Vec<DecisionReport>,
    /// Hard DAG edges (`upstream -> downstream`) for diagramming.
    pub hard_graph_edges: Vec<GraphEdge>,
    /// Collapsed soft edges between distinct decisions for diagramming.
    pub soft_graph_edges: Vec<GraphEdge>,
    /// Soft-coupled clusters of size >= 2.
    pub soft_clusters: Vec<SoftCluster>,
    /// Distinct Soft-Coherent core profiles (projected onto `core_decision_ids`).
    pub soft_coherent_core_profiles: Vec<BTreeMap<String, String>>,
    /// Distinct Recommended Coherent core profiles (projected onto `core_decision_ids`).
    pub recommended_core_profiles: Vec<BTreeMap<String, String>>,
    /// Full Soft-Coherent assignments.
    pub soft_coherent_assignments: Vec<BTreeMap<String, String>>,
    /// Full Recommended Coherent assignments.
    pub recommended_coherent_assignments: Vec<BTreeMap<String, String>>,
    /// Unique decision ID ordering used internally.
    #[serde(skip)]
    pub(crate) ordered_ids: BTreeSet<String>,
}
