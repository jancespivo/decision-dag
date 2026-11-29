//! Serializable manifest schema and output report structures for `decision-dag`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Default upper limit on raw Cartesian combinations enumerated during pruning.
pub const DEFAULT_MAX_COMBINATIONS: usize = 200_000;

/// Input decision manifest defining decisions, options, hard dependencies, and soft dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveWhen {
    /// Upstream decision ID that controls whether this decision is active.
    pub decision: String,
    /// Upstream option values under which this decision becomes active.
    #[serde(rename = "in")]
    pub in_options: Vec<String>,
}

/// Single discrete decision with named options and optional conditional applicability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Optional upstream activation predicate; inactive decisions normalize to `None`.
    #[serde(default)]
    pub active_when: Option<ActiveWhen>,
}

/// Hard technical dependency stating that `from` depends on upstream `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftTarget {
    /// Target decision ID.
    pub to: String,
    /// Preferred option values on `to`.
    pub prefers_any_of: Vec<String>,
}

/// Rule variant for a soft dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoftDepKind {
    /// Triggering option prefers a single target decision option set.
    SoftRequires,
    /// Triggering option prefers at least one target in a candidate list.
    SoftRequiresAny,
    /// Triggering option expects sibling targets in the recommended coherent set.
    SoftSynergy,
}

/// Soft dependency rule overlaid on top of the Hard DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

    /// Returns the soft dependency rule variant.
    #[must_use]
    pub const fn kind(&self) -> SoftDepKind {
        match self {
            Self::SoftRequires { .. } => SoftDepKind::SoftRequires,
            Self::SoftRequiresAny { .. } => SoftDepKind::SoftRequiresAny,
            Self::SoftSynergy { .. } => SoftDepKind::SoftSynergy,
        }
    }
}

/// Five-class independence classification derived from the Hard DAG and Soft Overlay.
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

/// Trigger condition for a directed hard dependency edge.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HardEdgeTrigger {
    /// Unconditional hard dependency.
    Always,
    /// Triggered when downstream selects a specific option.
    WhenOption(String),
    /// Conditional applicability (`active_when`) on upstream options.
    ActiveWhen(Vec<String>),
}

/// Directed hard dependency edge (`upstream -> downstream`) with deduplicated triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardGraphEdge {
    /// Upstream decision ID.
    pub from: String,
    /// Downstream decision ID.
    pub to: String,
    /// Deduplicated triggers for this edge.
    pub triggers: Vec<HardEdgeTrigger>,
}

/// Trigger condition for a directed soft dependency edge.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SoftEdgeTrigger {
    /// Soft rule variant.
    pub kind: SoftDepKind,
    /// Triggering option on `from`.
    pub when_option: String,
}

/// Directed soft dependency edge with deduplicated triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftGraphEdge {
    /// Source decision ID in graph direction.
    pub from: String,
    /// Target decision ID in graph direction.
    pub to: String,
    /// Deduplicated soft triggers for this edge.
    pub triggers: Vec<SoftEdgeTrigger>,
}

/// Soft-coupled edge detail inside a cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftEdgeDetail {
    /// Triggering decision ID.
    pub from: String,
    /// Target decision ID.
    pub to: String,
    /// Soft rule kind (`SoftRequires`, `SoftRequiresAny`, `SoftSynergy`).
    pub kind: SoftDepKind,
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
    /// Unique assignments after collapsing inactive `active_when` decisions to `None`.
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
    /// Hard DAG edges (`upstream -> downstream`) for graph inspection.
    pub hard_graph_edges: Vec<HardGraphEdge>,
    /// Collapsed soft edges between distinct decisions for graph inspection.
    pub soft_graph_edges: Vec<SoftGraphEdge>,
    /// Soft-coupled clusters of size >= 2.
    pub soft_clusters: Vec<SoftCluster>,
    /// Distinct Soft-Coherent core profiles (projected onto `core_decision_ids`).
    pub soft_coherent_core_profiles: Vec<BTreeMap<String, Option<String>>>,
    /// Distinct Recommended Coherent core profiles (projected onto `core_decision_ids`).
    pub recommended_core_profiles: Vec<BTreeMap<String, Option<String>>>,
    /// Full Soft-Coherent assignments.
    pub soft_coherent_assignments: Vec<BTreeMap<String, Option<String>>>,
    /// Full Recommended Coherent assignments.
    pub recommended_coherent_assignments: Vec<BTreeMap<String, Option<String>>>,
    /// Unique decision ID ordering used internally.
    #[serde(skip)]
    pub(crate) ordered_ids: BTreeSet<String>,
}
