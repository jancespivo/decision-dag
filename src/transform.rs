//! Boundary DTOs, manifest loading traits, JSON Schema generation, and report transforms.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use decision_dag::model::{
    ActiveWhen, AnalysisMetrics, AnalysisReport, DecisionManifest, DecisionReport, DecisionSpec,
    HardDep, HardEdgeTrigger, IndependenceClass, SoftDep, SoftDepKind, SoftEdgeDetail,
    SoftEdgeTrigger, SoftTarget, StartingDecisions,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors produced when loading manifests, generating JSON Schema, or transforming reports.
#[derive(Debug, Error)]
pub enum TransformError {
    /// Failed to read a manifest file from disk.
    #[error("failed to read manifest `{path}`: {source}")]
    Io {
        /// File path that failed to read.
        path: String,
        /// Underlying OS I/O error.
        #[source]
        source: std::io::Error,
    },

    /// Failed to parse or serialize JSON.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Conditional activation rule tying a decision's applicability to an upstream option.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(rename = "ActiveWhen")]
pub struct ActiveWhenInput {
    /// Upstream decision ID that controls whether this decision is active.
    pub decision: String,
    /// Upstream option values under which this decision becomes active.
    #[serde(rename = "in")]
    pub in_options: Vec<String>,
}

impl From<ActiveWhenInput> for ActiveWhen {
    fn from(value: ActiveWhenInput) -> Self {
        Self {
            decision: value.decision,
            in_options: value.in_options,
        }
    }
}

/// Single discrete decision with named options and optional conditional applicability.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(rename = "DecisionSpec")]
pub struct DecisionSpecInput {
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
    pub active_when: Option<ActiveWhenInput>,
}

impl From<DecisionSpecInput> for DecisionSpec {
    fn from(value: DecisionSpecInput) -> Self {
        Self {
            id: value.id,
            rfc: value.rfc,
            label: value.label,
            options: value.options,
            discouraged: value.discouraged,
            active_when: value.active_when.map(Into::into),
        }
    }
}

/// Hard technical dependency stating that `from` depends on upstream `to`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(rename = "HardDep")]
pub struct HardDepInput {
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

impl From<HardDepInput> for HardDep {
    fn from(value: HardDepInput) -> Self {
        Self {
            from: value.from,
            to: value.to,
            when_option: value.when_option,
            requires_any_of: value.requires_any_of,
            reason: value.reason,
        }
    }
}

/// Target preference clause inside a soft dependency rule.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(rename = "SoftTarget")]
pub struct SoftTargetInput {
    /// Target decision ID.
    pub to: String,
    /// Preferred option values on `to`.
    pub prefers_any_of: Vec<String>,
}

impl From<SoftTargetInput> for SoftTarget {
    fn from(value: SoftTargetInput) -> Self {
        Self {
            to: value.to,
            prefers_any_of: value.prefers_any_of,
        }
    }
}

const fn default_true() -> bool {
    true
}

/// Soft dependency rule overlaid on top of the Hard DAG.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "kind")]
#[schemars(rename = "SoftDep")]
pub enum SoftDepInput {
    /// When `from == when_option`, `to` should select one of `prefers_any_of`.
    #[serde(rename = "soft_requires")]
    Requires {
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
    #[serde(rename = "soft_requires_any")]
    RequiresAny {
        /// Triggering decision ID.
        from: String,
        /// Triggering option on `from`.
        when_option: String,
        /// Candidate target clauses (`OR` across targets).
        targets: Vec<SoftTargetInput>,
        /// Rationale for this soft coupling.
        #[serde(default)]
        reason: String,
    },
    /// When `from == when_option`, sibling `targets` are expected in the Recommended Coherent set.
    #[serde(rename = "soft_synergy")]
    Synergy {
        /// Triggering decision ID.
        from: String,
        /// Triggering option on `from`.
        when_option: String,
        /// Synergistic sibling targets.
        targets: Vec<SoftTargetInput>,
        /// Require all targets (`true`, default) or at least one (`false`).
        #[serde(default = "default_true")]
        require_all: bool,
        /// Rationale for this synergy.
        #[serde(default)]
        reason: String,
    },
}

impl From<SoftDepInput> for SoftDep {
    fn from(value: SoftDepInput) -> Self {
        match value {
            SoftDepInput::Requires {
                from,
                when_option,
                to,
                prefers_any_of,
                reason,
            } => Self::SoftRequires {
                from,
                when_option,
                to,
                prefers_any_of,
                reason,
            },
            SoftDepInput::RequiresAny {
                from,
                when_option,
                targets,
                reason,
            } => Self::SoftRequiresAny {
                from,
                when_option,
                targets: targets.into_iter().map(Into::into).collect(),
                reason,
            },
            SoftDepInput::Synergy {
                from,
                when_option,
                targets,
                require_all,
                reason,
            } => Self::SoftSynergy {
                from,
                when_option,
                targets: targets.into_iter().map(Into::into).collect(),
                require_all,
                reason,
            },
        }
    }
}

/// Input decision manifest defining decisions, options, hard dependencies, and soft dependencies.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(rename = "DecisionManifest")]
pub struct ManifestInput {
    /// Human-readable title for the decision suite or RFC group.
    pub title: String,
    /// Ordered list of discrete decisions in the suite.
    pub decisions: Vec<DecisionSpecInput>,
    /// Hard technical dependencies forming a directed acyclic graph.
    #[serde(default)]
    pub hard_deps: Vec<HardDepInput>,
    /// Soft dependencies (ROI, shared infrastructure, synergies) layered over the Hard DAG.
    #[serde(default)]
    pub soft_deps: Vec<SoftDepInput>,
}

impl From<ManifestInput> for DecisionManifest {
    fn from(value: ManifestInput) -> Self {
        Self {
            title: value.title,
            decisions: value.decisions.into_iter().map(Into::into).collect(),
            hard_deps: value.hard_deps.into_iter().map(Into::into).collect(),
            soft_deps: value.soft_deps.into_iter().map(Into::into).collect(),
        }
    }
}

/// Source capable of loading a typed [`DecisionManifest`].
pub trait ManifestSource {
    /// Loads and parses a manifest into [`DecisionManifest`].
    fn load_manifest(&self) -> Result<DecisionManifest, TransformError>;
}

/// Loads a [`DecisionManifest`] from an inline JSON string.
pub struct JsonStrSource<'a>(pub &'a str);

impl ManifestSource for JsonStrSource<'_> {
    fn load_manifest(&self) -> Result<DecisionManifest, TransformError> {
        let input: ManifestInput = serde_json::from_str(self.0)?;
        Ok(input.into())
    }
}

/// Loads a [`DecisionManifest`] from a JSON file on disk.
pub struct FilePathSource<'a>(pub &'a Path);

impl ManifestSource for FilePathSource<'_> {
    fn load_manifest(&self) -> Result<DecisionManifest, TransformError> {
        let raw = std::fs::read_to_string(self.0).map_err(|source| TransformError::Io {
            path: self.0.display().to_string(),
            source,
        })?;
        JsonStrSource(&raw).load_manifest()
    }
}

/// Returns the JSON Schema for [`DecisionManifest`].
pub fn manifest_json_schema(pretty: bool) -> Result<String, TransformError> {
    let schema = schemars::schema_for!(ManifestInput);
    if pretty {
        Ok(serde_json::to_string_pretty(&schema)?)
    } else {
        Ok(serde_json::to_string(&schema)?)
    }
}

/// Minimal multi-RFC example manifest covering conditional, hard, and soft dependency rules.
pub const COMPACT_EXAMPLE_MANIFEST: &str = r#"{
  "title": "Auth and Storage RFC Suite",
  "decisions": [
    {
      "id": "A1",
      "rfc": "RFC-01",
      "label": "Identity Provider",
      "options": ["oidc", "saml", "local"],
      "discouraged": ["local"]
    },
    {
      "id": "A2",
      "rfc": "RFC-01",
      "label": "Session Token",
      "options": ["jwt", "opaque"],
      "active_when": { "decision": "A1", "in": ["oidc", "saml"] }
    },
    { "id": "S1", "rfc": "RFC-02", "label": "Primary DB", "options": ["postgres", "sqlite"] },
    { "id": "C1", "rfc": "RFC-02", "label": "Cache", "options": ["redis", "none"] },
    { "id": "O1", "rfc": "RFC-03", "label": "Log Format", "options": ["json", "text"] }
  ],
  "hard_deps": [
    { "from": "A2", "to": "A1", "when_option": "jwt", "requires_any_of": ["oidc"], "reason": "JWT requires OIDC" }
  ],
  "soft_deps": [
    { "kind": "soft_requires", "from": "A2", "when_option": "opaque", "to": "C1", "prefers_any_of": ["redis"], "reason": "Fast token lookup" },
    {
      "kind": "soft_requires_any",
      "from": "C1",
      "when_option": "redis",
      "targets": [{ "to": "S1", "prefers_any_of": ["postgres"] }, { "to": "A1", "prefers_any_of": ["oidc"] }]
    },
    { "kind": "soft_synergy", "from": "S1", "when_option": "postgres", "targets": [{ "to": "C1", "prefers_any_of": ["redis"] }], "reason": "Shared HA ops" }
  ]
}"#;

/// Maximum number of soft-coherent core profile rows included in Markdown and compact JSON output.
pub const MAX_SOFT_PROFILE_ROWS: usize = 32;

/// Level of detail emitted by JSON report transforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReportDetail {
    /// Compact representation: omits redundant fields (`waves`, `soft_graph_edges`), Cartesian-expanded assignment maps, and `> 32`-row `soft_coherent_core_profiles`, groups cluster edges, and encodes core profiles as rows aligned to `metrics.core_decision_ids`.
    #[default]
    Compact,
    /// Full representation including all fields and expanded `soft_coherent_assignments` and `recommended_coherent_assignments` key-value maps.
    Full,
}

/// Transforms a typed [`AnalysisReport`] into an external output representation.
pub trait ReportTransform {
    /// Output type produced by this transform.
    type Output;

    /// Transforms `report` into `Self::Output`.
    fn transform(&self, report: &AnalysisReport) -> Result<Self::Output, TransformError>;
}

/// Transforms an [`AnalysisReport`] into Markdown.
#[derive(Debug, Clone, Copy, Default)]
pub struct MarkdownTransform;

impl ReportTransform for MarkdownTransform {
    type Output = String;

    fn transform(&self, report: &AnalysisReport) -> Result<Self::Output, TransformError> {
        Ok(crate::render::render_markdown(report))
    }
}

/// Transforms an [`AnalysisReport`] into JSON.
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonTransform {
    /// Controls whether Cartesian-expanded assignments are omitted (`Compact`) or included (`Full`).
    pub detail: ReportDetail,
    /// Formats JSON with indentation when `true`, or single-line compact JSON when `false`.
    pub pretty: bool,
}

impl ReportTransform for JsonTransform {
    type Output = String;

    fn transform(&self, report: &AnalysisReport) -> Result<Self::Output, TransformError> {
        let json = match self.detail {
            ReportDetail::Compact => {
                let dto = CompactAnalysisReportDto::from_report(report);
                if self.pretty {
                    serde_json::to_string_pretty(&dto)?
                } else {
                    serde_json::to_string(&dto)?
                }
            }
            ReportDetail::Full => {
                let dto = AnalysisReportDto::from_report(report);
                if self.pretty {
                    serde_json::to_string_pretty(&dto)?
                } else {
                    serde_json::to_string(&dto)?
                }
            }
        };
        Ok(json)
    }
}

/// Output format supported by the CLI and MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    /// Human-readable Markdown report.
    #[serde(alias = "md")]
    Markdown,
    /// Structured JSON serialization of [`AnalysisReport`].
    Json,
}

impl ReportTransform for OutputFormat {
    type Output = String;

    fn transform(&self, report: &AnalysisReport) -> Result<Self::Output, TransformError> {
        match self {
            Self::Markdown => MarkdownTransform.transform(report),
            Self::Json => JsonTransform::default().transform(report),
        }
    }
}

/// Returns the canonical display label for an [`IndependenceClass`].
#[must_use]
pub const fn independence_display_name(class: IndependenceClass) -> &'static str {
    match class {
        IndependenceClass::StrictlyIndependent => "Strictly Independent",
        IndependenceClass::HardIndependentSoftCoupled => "Hard-Independent / Soft-Coupled",
        IndependenceClass::HardFoundational => "Hard-Foundational",
        IndependenceClass::HardIntermediate => "Hard-Intermediate (Foundational + Dependent)",
        IndependenceClass::HardDependent => "Hard-Dependent",
    }
}

/// Returns the canonical wire name for a [`SoftDepKind`].
#[must_use]
pub const fn soft_dep_kind_name(kind: SoftDepKind) -> &'static str {
    match kind {
        SoftDepKind::SoftRequires => "soft_requires",
        SoftDepKind::SoftRequiresAny => "soft_requires_any",
        SoftDepKind::SoftSynergy => "soft_synergy",
    }
}

/// Formats hard dependency edge triggers into a deduplicated, semicolon-separated label.
#[must_use]
pub fn format_hard_triggers(triggers: &[HardEdgeTrigger]) -> String {
    let mut dedup = BTreeSet::new();
    triggers
        .iter()
        .map(|trigger| match trigger {
            HardEdgeTrigger::Always => String::from("always"),
            HardEdgeTrigger::WhenOption(opt) => format!("when {opt}"),
            HardEdgeTrigger::ActiveWhen(opts) => format!("active if {}", opts.join("|")),
        })
        .filter(|label| dedup.insert(label.clone()))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Formats soft dependency edge triggers into a deduplicated, semicolon-separated label.
#[must_use]
pub fn format_soft_triggers(triggers: &[SoftEdgeTrigger]) -> String {
    let mut dedup = BTreeSet::new();
    triggers
        .iter()
        .map(|trigger| {
            format!(
                "{} ({})",
                soft_dep_kind_name(trigger.kind),
                trigger.when_option
            )
        })
        .filter(|label| dedup.insert(label.clone()))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Grouped soft cluster edge sharing `(kind, when_option, reason)`.
pub struct GroupedClusterEdge<'a> {
    /// Soft dependency rule kind.
    pub kind: SoftDepKind,
    /// Triggering option on source decisions.
    pub when_option: &'a str,
    /// Rationale for this rule.
    pub reason: &'a str,
    /// Distinct source decision IDs in first-seen order.
    pub froms: Vec<&'a str>,
    /// Distinct target decision IDs in first-seen order.
    pub tos: Vec<&'a str>,
}

/// Groups cluster edges sharing `(kind, when_option, reason)` in first-seen order.
#[must_use]
pub fn group_cluster_edges(edges: &[SoftEdgeDetail]) -> Vec<GroupedClusterEdge<'_>> {
    let mut group_indices: HashMap<(SoftDepKind, &str, &str), usize> = HashMap::new();
    let mut groups: Vec<GroupedClusterEdge<'_>> = Vec::new();
    for edge in edges {
        let key = (edge.kind, edge.when_option.as_str(), edge.reason.as_str());
        let idx = match group_indices.entry(key) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => {
                let idx = groups.len();
                entry.insert(idx);
                groups.push(GroupedClusterEdge {
                    kind: edge.kind,
                    when_option: edge.when_option.as_str(),
                    reason: edge.reason.as_str(),
                    froms: Vec::new(),
                    tos: Vec::new(),
                });
                idx
            }
        };
        if let Some(group) = groups.get_mut(idx) {
            if !group.froms.contains(&edge.from.as_str()) {
                group.froms.push(edge.from.as_str());
            }
            if !group.tos.contains(&edge.to.as_str()) {
                group.tos.push(edge.to.as_str());
            }
        }
    }
    groups
}

#[derive(Serialize)]
struct CompactAnalysisReportDto<'a> {
    title: &'a str,
    metrics: &'a AnalysisMetrics,
    starting_decisions: &'a StartingDecisions,
    decisions: Vec<DecisionReportDto<'a>>,
    hard_graph_edges: Vec<GraphEdgeDto<'a>>,
    soft_clusters: Vec<CompactSoftClusterDto<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    soft_coherent_core_profiles: Option<Vec<Vec<&'a str>>>,
    recommended_core_profiles: Vec<Vec<&'a str>>,
}

impl<'a> CompactAnalysisReportDto<'a> {
    fn from_report(report: &'a AnalysisReport) -> Self {
        let core_ids = &report.metrics.core_decision_ids;
        let soft_coherent_core_profiles = (report.soft_coherent_core_profiles.len()
            <= MAX_SOFT_PROFILE_ROWS)
            .then(|| map_profile_rows(core_ids, &report.soft_coherent_core_profiles));
        Self {
            title: &report.title,
            metrics: &report.metrics,
            starting_decisions: &report.starting_decisions,
            decisions: map_decisions(&report.decisions),
            hard_graph_edges: map_hard_edges(report),
            soft_clusters: map_compact_soft_clusters(report),
            soft_coherent_core_profiles,
            recommended_core_profiles: map_profile_rows(
                core_ids,
                &report.recommended_core_profiles,
            ),
        }
    }
}

#[derive(Serialize)]
struct AnalysisReportDto<'a> {
    title: &'a str,
    metrics: &'a AnalysisMetrics,
    waves: &'a [Vec<String>],
    starting_decisions: &'a StartingDecisions,
    decisions: Vec<DecisionReportDto<'a>>,
    hard_graph_edges: Vec<GraphEdgeDto<'a>>,
    soft_graph_edges: Vec<GraphEdgeDto<'a>>,
    soft_clusters: Vec<SoftClusterDto<'a>>,
    soft_coherent_core_profiles: Vec<BTreeMap<&'a str, &'a str>>,
    recommended_core_profiles: Vec<BTreeMap<&'a str, &'a str>>,
    soft_coherent_assignments: Vec<BTreeMap<&'a str, &'a str>>,
    recommended_coherent_assignments: Vec<BTreeMap<&'a str, &'a str>>,
}

impl<'a> AnalysisReportDto<'a> {
    fn from_report(report: &'a AnalysisReport) -> Self {
        Self {
            title: &report.title,
            metrics: &report.metrics,
            waves: &report.waves,
            starting_decisions: &report.starting_decisions,
            decisions: map_decisions(&report.decisions),
            hard_graph_edges: map_hard_edges(report),
            soft_graph_edges: map_soft_edges(report),
            soft_clusters: map_soft_clusters(report),
            soft_coherent_core_profiles: map_option_assignments(
                &report.soft_coherent_core_profiles,
            ),
            recommended_core_profiles: map_option_assignments(&report.recommended_core_profiles),
            soft_coherent_assignments: map_option_assignments(&report.soft_coherent_assignments),
            recommended_coherent_assignments: map_option_assignments(
                &report.recommended_coherent_assignments,
            ),
        }
    }
}

fn map_decisions(decisions: &[DecisionReport]) -> Vec<DecisionReportDto<'_>> {
    decisions
        .iter()
        .map(DecisionReportDto::from_report)
        .collect()
}

fn map_hard_edges(report: &AnalysisReport) -> Vec<GraphEdgeDto<'_>> {
    report
        .hard_graph_edges
        .iter()
        .map(|edge| GraphEdgeDto {
            from: &edge.from,
            to: &edge.to,
            label: format_hard_triggers(&edge.triggers),
        })
        .collect()
}

fn map_soft_edges(report: &AnalysisReport) -> Vec<GraphEdgeDto<'_>> {
    report
        .soft_graph_edges
        .iter()
        .map(|edge| GraphEdgeDto {
            from: &edge.from,
            to: &edge.to,
            label: format_soft_triggers(&edge.triggers),
        })
        .collect()
}

fn map_compact_soft_clusters(report: &AnalysisReport) -> Vec<CompactSoftClusterDto<'_>> {
    report
        .soft_clusters
        .iter()
        .map(|cluster| CompactSoftClusterDto {
            cluster_id: cluster.cluster_id,
            decisions: &cluster.decisions,
            edges: group_cluster_edges(&cluster.edges)
                .into_iter()
                .map(|group| CompactSoftEdgeDto {
                    froms: group.froms,
                    tos: group.tos,
                    kind: soft_dep_kind_name(group.kind),
                    when_option: group.when_option,
                    reason: group.reason,
                })
                .collect(),
        })
        .collect()
}

fn map_soft_clusters(report: &AnalysisReport) -> Vec<SoftClusterDto<'_>> {
    report
        .soft_clusters
        .iter()
        .map(|cluster| SoftClusterDto {
            cluster_id: cluster.cluster_id,
            decisions: &cluster.decisions,
            edges: cluster
                .edges
                .iter()
                .map(|edge| SoftEdgeDetailDto {
                    from: &edge.from,
                    to: &edge.to,
                    kind: soft_dep_kind_name(edge.kind),
                    when_option: &edge.when_option,
                    reason: &edge.reason,
                })
                .collect(),
        })
        .collect()
}

fn map_profile_rows<'a>(
    core_ids: &[String],
    profiles: &'a [BTreeMap<String, Option<String>>],
) -> Vec<Vec<&'a str>> {
    profiles
        .iter()
        .map(|profile| {
            core_ids
                .iter()
                .map(|id| profile.get(id).and_then(Option::as_deref).unwrap_or("N/A"))
                .collect()
        })
        .collect()
}

#[derive(Serialize)]
struct DecisionReportDto<'a> {
    id: &'a str,
    rfc: &'a str,
    label: &'a str,
    wave: usize,
    class: &'static str,
    hard_blockers: &'a [String],
    soft_blockers: &'a [String],
    hard_dependents: &'a [String],
    soft_dependents: &'a [String],
    soft_couplings: &'a [String],
    options: &'a [String],
    discouraged: &'a [String],
}

impl<'a> DecisionReportDto<'a> {
    fn from_report(dec: &'a DecisionReport) -> Self {
        Self {
            id: &dec.id,
            rfc: &dec.rfc,
            label: &dec.label,
            wave: dec.wave,
            class: independence_display_name(dec.class),
            hard_blockers: &dec.hard_blockers,
            soft_blockers: &dec.soft_blockers,
            hard_dependents: &dec.hard_dependents,
            soft_dependents: &dec.soft_dependents,
            soft_couplings: &dec.soft_couplings,
            options: &dec.options,
            discouraged: &dec.discouraged,
        }
    }
}

#[derive(Serialize)]
struct GraphEdgeDto<'a> {
    from: &'a str,
    to: &'a str,
    label: String,
}

#[derive(Serialize)]
struct CompactSoftClusterDto<'a> {
    cluster_id: usize,
    decisions: &'a [String],
    edges: Vec<CompactSoftEdgeDto<'a>>,
}

#[derive(Serialize)]
struct CompactSoftEdgeDto<'a> {
    froms: Vec<&'a str>,
    tos: Vec<&'a str>,
    kind: &'static str,
    when_option: &'a str,
    reason: &'a str,
}

#[derive(Serialize)]
struct SoftClusterDto<'a> {
    cluster_id: usize,
    decisions: &'a [String],
    edges: Vec<SoftEdgeDetailDto<'a>>,
}

#[derive(Serialize)]
struct SoftEdgeDetailDto<'a> {
    from: &'a str,
    to: &'a str,
    kind: &'static str,
    when_option: &'a str,
    reason: &'a str,
}

fn map_option_assignments(rows: &[BTreeMap<String, Option<String>>]) -> Vec<BTreeMap<&str, &str>> {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|(k, v)| (k.as_str(), v.as_deref().unwrap_or("N/A")))
                .collect()
        })
        .collect()
}
