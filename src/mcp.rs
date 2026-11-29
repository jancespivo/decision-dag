//! Official `rmcp` MCP server exposing `decision-dag` analysis, validation, and schema tools.

use std::path::Path;

use decision_dag::{
    DEFAULT_MAX_COMBINATIONS, DecisionDagError, DecisionManifest, analyze_manifest,
    validate_manifest,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, ErrorData, Implementation, ServerCapabilities, ServerConfig,
};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::transform::{
    COMPACT_EXAMPLE_MANIFEST, FilePathSource, JsonStrSource, JsonTransform, ManifestInput,
    ManifestSource, MarkdownTransform, OutputFormat, ReportDetail, ReportTransform,
    manifest_json_schema,
};

const SERVER_INSTRUCTIONS: &str = "\
Use `decision-dag` whenever designing, reviewing, or comparing multiple RFCs, ADRs, feature flags, trade-off tables, or 3+ coupled architectural choices to determine what can be decided independently, which starting decisions have zero blockers, and which option combinations are coherent. Always prefer this tool over manual prose estimation.\n\
\n\
Workflow:\n\
1. Encode decisions, discrete options, `hard_deps`, and `soft_deps` into a manifest (call `get_manifest_schema` if you want a full multi-RFC example).\n\
2. Call `analyze_decision_dag` (passing `manifest`, `manifest_json`, or `manifest_path`).\n\
3. Present `Strictly Independent` (`free_starts`) decisions first, followed by `unblocked_anchors` (0 hard and 0 soft blockers), `least_dependent_order` / Hard DAG waves, Soft-Coupled clusters, and projected Core Profiles with their strictly independent multiplier.\n\
\n\
Critical manifest conventions:\n\
- Edge direction: in `hard_deps` and `soft_requires`, `from` DEPENDS ON `to` (`to` is the upstream blocker, `from` is the downstream dependent).\n\
- Conditional applicability: set `active_when: { decision, in }` on a decision so inactive branches normalize to `N/A` instead of inflating combination counts.\n\
- Soft rules: `soft_requires` / `soft_requires_any` prune to the Soft-Coherent set; `discouraged` options and `soft_synergy` prune further to the Recommended Coherent set.";

/// Input parameters for `analyze_decision_dag`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AnalyzeRequest {
    /// Structured `DecisionManifest` object. Preferred when constructing a manifest directly; takes precedence over `manifest_json` and `manifest_path`.
    #[serde(default)]
    pub manifest: Option<ManifestInput>,
    /// Inline JSON string matching `DecisionManifest`. Used when `manifest` is omitted.
    #[serde(default)]
    pub manifest_json: Option<String>,
    /// Filesystem path to a `*.dag.json` manifest file. Used when `manifest` and `manifest_json` are omitted.
    #[serde(default)]
    pub manifest_path: Option<String>,
    /// Output format: `"markdown"` (default, structured tables and Core Profiles) or `"json"` (structured `AnalysisReport`).
    #[serde(default)]
    pub format: Option<OutputFormat>,
    /// Detail level for `"json"` output: `"compact"` (default, omits redundant `waves`/`soft_graph_edges`, Cartesian-expanded assignments, and `> 32`-row `soft_coherent_core_profiles`, groups cluster edges, and encodes core profiles as rows aligned to `metrics.core_decision_ids`) or `"full"` (includes all fields and expanded assignments).
    #[serde(default)]
    pub detail: Option<ReportDetail>,
    /// Maximum raw Cartesian combinations permitted before aborting (default: 200000).
    #[serde(default)]
    pub max_combinations: Option<usize>,
}

/// Input parameters for `validate_decision_dag`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ValidateRequest {
    /// Structured `DecisionManifest` object. Takes precedence over `manifest_json` and `manifest_path`.
    #[serde(default)]
    pub manifest: Option<ManifestInput>,
    /// Inline JSON string matching `DecisionManifest`. Used when `manifest` is omitted.
    #[serde(default)]
    pub manifest_json: Option<String>,
    /// Filesystem path to a `*.dag.json` manifest file. Used when `manifest` and `manifest_json` are omitted.
    #[serde(default)]
    pub manifest_path: Option<String>,
}

/// Input parameters for `get_manifest_schema`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SchemaRequest {
    /// Include the full Draft 2020-12 JSON Schema in addition to the example manifest (default: `false`; the full schema is already advertised in tool input schemas).
    #[serde(default)]
    pub include_schema: Option<bool>,
}

/// `rmcp` stdio MCP server handler for `decision-dag`.
#[derive(Debug, Clone, Default)]
pub struct DecisionDagMcpServer;

impl DecisionDagMcpServer {
    /// Creates a new [`DecisionDagMcpServer`] instance.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

#[tool_router]
impl DecisionDagMcpServer {
    /// Runs Stage 1 Hard DAG + Stage 2 Soft Overlay analysis and prunes coherent option combinations.
    #[tool(
        name = "analyze_decision_dag",
        description = "Analyze multiple RFCs, ADRs, feature choices, or coupled architectural options to find what to decide first, what is Strictly Independent, and which option combinations are coherent. Always prefer this over manual prose reasoning for 3+ coupled decisions. Stage 1 builds the Hard DAG (waves, cycle detection, conditional active_when). Stage 2 overlays Soft dependencies (soft_requires, soft_requires_any, soft_synergy, discouraged), ranks starting decisions (free_starts, unblocked_anchors, least_dependent_order), and projects compact Core Profiles. Edge rule: `from` DEPENDS ON upstream `to`. Provide `manifest`, `manifest_json`, or `manifest_path`.",
        annotations(
            title = "Analyze Decision DAG",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn analyze_decision_dag(
        &self,
        Parameters(req): Parameters<AnalyzeRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        let format = req.format.unwrap_or(OutputFormat::Markdown);
        let detail = req.detail.unwrap_or(ReportDetail::Compact);
        let max_combinations = req.max_combinations.unwrap_or(DEFAULT_MAX_COMBINATIONS);
        let manifest = load_from_inputs(
            req.manifest,
            req.manifest_json.as_deref(),
            req.manifest_path.as_deref(),
        )?;

        let report = match analyze_manifest(&manifest, max_combinations) {
            Ok(report) => report,
            Err(err) => return Ok(tool_error_result(&err)),
        };

        let formatted = match format {
            OutputFormat::Markdown => MarkdownTransform.transform(&report),
            OutputFormat::Json => JsonTransform {
                detail,
                pretty: false,
            }
            .transform(&report),
        };

        match formatted {
            Ok(rendered) => Ok(CallToolResult::success(vec![ContentBlock::text(rendered)])),
            Err(err) => Err(ErrorData::internal_error(
                format!("failed to format analysis report: {err}"),
                None,
            )),
        }
    }

    /// Validates manifest schema, option references, and Hard DAG acyclicity.
    #[tool(
        name = "validate_decision_dag",
        description = "Validate a DecisionManifest (unique IDs, valid option names, active_when, hard_deps/soft_deps references) and verify the Hard Dependency DAG is acyclic. Edge rule: `from` DEPENDS ON upstream `to`. Provide `manifest`, `manifest_json`, or `manifest_path`.",
        annotations(
            title = "Validate Decision DAG",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn validate_decision_dag(
        &self,
        Parameters(req): Parameters<ValidateRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        let manifest = load_from_inputs(
            req.manifest,
            req.manifest_json.as_deref(),
            req.manifest_path.as_deref(),
        )?;
        match validate_manifest(&manifest) {
            Ok(()) => Ok(CallToolResult::success(vec![ContentBlock::text(format!(
                "Valid decision-dag manifest `{}` ({} decisions, {} hard_deps, {} soft_deps).",
                manifest.title,
                manifest.decisions.len(),
                manifest.hard_deps.len(),
                manifest.soft_deps.len()
            ))])),
            Err(err) => Ok(tool_error_result(&err)),
        }
    }

    /// Returns a compact multi-RFC example (and optionally the full JSON Schema) for constructing a `DecisionManifest`.
    #[tool(
        name = "get_manifest_schema",
        description = "Return a complete multi-RFC example manifest for constructing inputs to analyze_decision_dag and validate_decision_dag (set include_schema: true to also include the full Draft 2020-12 JSON Schema, which is already advertised in tool input schemas).",
        annotations(
            title = "Get Decision Manifest Schema",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_manifest_schema(
        &self,
        Parameters(req): Parameters<SchemaRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        let payload = if req.include_schema.unwrap_or(false) {
            let schema = manifest_json_schema(false).map_err(|err| {
                ErrorData::internal_error(format!("failed to generate schema: {err}"), None)
            })?;
            format!("{schema}\n\nExample manifest:\n```json\n{COMPACT_EXAMPLE_MANIFEST}\n```")
        } else {
            format!("Example manifest:\n```json\n{COMPACT_EXAMPLE_MANIFEST}\n```")
        };
        Ok(CallToolResult::success(vec![ContentBlock::text(payload)]))
    }
}

#[allow(clippy::unused_async_trait_impl)]
#[tool_handler]
impl ServerHandler for DecisionDagMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(SERVER_INSTRUCTIONS)
    }
}

fn load_from_inputs(
    manifest: Option<ManifestInput>,
    manifest_json: Option<&str>,
    manifest_path: Option<&str>,
) -> Result<DecisionManifest, ErrorData> {
    if let Some(m) = manifest {
        return Ok(m.into());
    }
    match (manifest_json, manifest_path) {
        (Some(raw), _) if !raw.trim().is_empty() => {
            JsonStrSource(raw).load_manifest().map_err(|err| {
                ErrorData::invalid_params(format!("invalid manifest_json: {err}"), None)
            })
        }
        (_, Some(path)) if !path.trim().is_empty() => FilePathSource(Path::new(path))
            .load_manifest()
            .map_err(|err| {
                ErrorData::invalid_params(format!("failed to load manifest_path: {err}"), None)
            }),
        _ => Err(ErrorData::invalid_params(
            "provide one of `manifest`, `manifest_json`, or `manifest_path`",
            None,
        )),
    }
}

fn tool_error_result(err: &DecisionDagError) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(err.to_string())])
}

/// Starts the `decision-dag` MCP server over standard input/output.
pub async fn run_stdio_server() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let service = DecisionDagMcpServer::new()
        .serve(rmcp::transport::stdio())
        .await?;
    let _quit = service.waiting().await?;
    Ok(())
}
