//! Integration tests for `decision-dag` library, CLI, and `rmcp` MCP server.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use decision_dag::model::{DecisionManifest, DecisionSpec, HardDep, HardEdgeTrigger, SoftDepKind};
use decision_dag::{DEFAULT_MAX_COMBINATIONS, DecisionDagError, analyze_manifest};

fn load_modular_ray_tracing_manifest() -> DecisionManifest {
    let raw = include_str!("../examples/modular-ray-tracing.dag.json");
    let Ok(manifest) = serde_json::from_str(raw) else {
        panic!("modular-ray-tracing.dag.json should parse cleanly");
    };
    manifest
}

#[test]
fn modular_ray_tracing_exact_pruning() {
    let manifest = load_modular_ray_tracing_manifest();
    let Ok(report) = analyze_manifest(&manifest, DEFAULT_MAX_COMBINATIONS) else {
        panic!("modular-ray-tracing manifest analysis should succeed");
    };

    assert_eq!(report.metrics.raw_cartesian_count, 1944);
    assert_eq!(report.metrics.unique_normalized_count, 1296);
    assert_eq!(report.metrics.hard_valid_count, 1296);
    assert_eq!(report.metrics.soft_coherent_count, 688);
    assert_eq!(report.metrics.recommended_coherent_count, 24);
    assert_eq!(report.metrics.soft_core_profile_count, 172);
    assert_eq!(report.metrics.recommended_core_profile_count, 6);
    assert_eq!(report.metrics.strictly_independent_ids, vec!["O1", "O2"]);
    assert_eq!(
        report.waves,
        vec![
            vec!["O1", "O2", "G-Choice", "D-Choice", "R-Choice", "W-Choice",],
            vec!["F-Choice"],
            vec!["F-Dep-Policy"],
        ]
    );
    assert_eq!(report.soft_clusters.len(), 1);
    assert_eq!(report.soft_clusters[0].decisions.len(), 4);
    assert_eq!(report.starting_decisions.free_starts, vec!["O1", "O2"]);
    assert_eq!(
        report.starting_decisions.unblocked_anchors,
        vec!["G-Choice"]
    );
    assert_eq!(
        report.starting_decisions.least_dependent_order,
        vec![
            "O1",
            "O2",
            "G-Choice",
            "D-Choice",
            "R-Choice",
            "W-Choice",
            "F-Choice",
            "F-Dep-Policy",
        ]
    );
    let w_choice = report
        .decisions
        .iter()
        .find(|d| d.id == "W-Choice")
        .expect("W-Choice report entry");
    assert_eq!(w_choice.soft_blockers, vec!["G-Choice", "R-Choice"]);

    assert_eq!(report.hard_graph_edges.len(), 2);
    assert!(report.hard_graph_edges.iter().any(|edge| {
        edge.from == "D-Choice"
            && edge.to == "F-Choice"
            && edge.triggers == vec![HardEdgeTrigger::WhenOption(String::from("F1b"))]
    }));
    assert!(report.hard_graph_edges.iter().any(|edge| {
        edge.from == "F-Choice"
            && edge.to == "F-Dep-Policy"
            && edge.triggers == vec![HardEdgeTrigger::ActiveWhen(vec![String::from("F1b")])]
    }));

    assert!(report.soft_graph_edges.iter().any(|edge| {
        edge.from == "G-Choice"
            && edge.to == "D-Choice"
            && edge
                .triggers
                .iter()
                .any(|t| t.kind == SoftDepKind::SoftRequires && t.when_option == "D4")
    }));
    assert!(
        report.soft_clusters[0]
            .edges
            .iter()
            .any(|edge| edge.kind == SoftDepKind::SoftSynergy)
    );
    assert!(report.recommended_core_profiles.iter().any(|profile| {
        profile.get("F-Choice") == Some(&Some(String::from("F1a")))
            && profile.get("F-Dep-Policy") == Some(&None)
    }));
    assert!(report.recommended_core_profiles.iter().any(|profile| {
        profile.get("F-Choice") == Some(&Some(String::from("F1b")))
            && profile.get("F-Dep-Policy") == Some(&Some(String::from("E1")))
    }));
}

#[test]
fn hard_cycle_detected_with_path() {
    let manifest = DecisionManifest {
        title: String::from("Cyclic Hard DAG"),
        decisions: vec![
            DecisionSpec {
                id: String::from("A"),
                rfc: String::new(),
                label: String::new(),
                options: vec![String::from("A1"), String::from("A2")],
                discouraged: Vec::new(),
                active_when: None,
            },
            DecisionSpec {
                id: String::from("B"),
                rfc: String::new(),
                label: String::new(),
                options: vec![String::from("B1"), String::from("B2")],
                discouraged: Vec::new(),
                active_when: None,
            },
        ],
        hard_deps: vec![
            HardDep {
                from: String::from("B"),
                to: String::from("A"),
                when_option: None,
                requires_any_of: None,
                reason: String::new(),
            },
            HardDep {
                from: String::from("A"),
                to: String::from("B"),
                when_option: None,
                requires_any_of: None,
                reason: String::new(),
            },
        ],
        soft_deps: Vec::new(),
    };

    let Err(err) = analyze_manifest(&manifest, DEFAULT_MAX_COMBINATIONS) else {
        panic!("expected CycleDetected error for cyclic Hard DAG");
    };
    match err {
        DecisionDagError::CycleDetected { cycle_path, nodes } => {
            assert_eq!(cycle_path, vec!["A", "B", "A"]);
            assert_eq!(nodes, vec!["A", "B"]);
        }
        other => panic!("expected DecisionDagError::CycleDetected, got {other:?}"),
    }
}

#[test]
fn combination_limit_enforced() {
    let manifest = load_modular_ray_tracing_manifest();
    let Err(err) = analyze_manifest(&manifest, 10) else {
        panic!("expected CombinationLimitExceeded error when max_combinations = 10");
    };
    assert!(
        matches!(
            err,
            DecisionDagError::CombinationLimitExceeded {
                raw_count,
                max_combinations: 10
            } if raw_count > 10
        ),
        "expected CombinationLimitExceeded(> 10, 10), got {err:?}"
    );
}

#[cfg(feature = "cli")]
#[test]
fn cli_schema_and_markdown_succeed() {
    let Ok(schema_out) = std::process::Command::new(env!("CARGO_BIN_EXE_decision-dag"))
        .arg("schema")
        .output()
    else {
        panic!("failed to spawn decision-dag schema");
    };
    assert!(
        schema_out.status.success(),
        "expected exit status 0 for `schema`, stderr=`{}`",
        String::from_utf8_lossy(&schema_out.stderr)
    );
    let schema_str = String::from_utf8_lossy(&schema_out.stdout);
    assert!(
        schema_str.contains("DecisionManifest"),
        "expected schema text to contain `DecisionManifest`"
    );
    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&schema_out.stdout) else {
        panic!("CLI schema output should be valid JSON: {schema_str}");
    };
    assert_eq!(
        parsed.get("title").and_then(serde_json::Value::as_str),
        Some("DecisionManifest")
    );

    let Ok(md_out) = std::process::Command::new(env!("CARGO_BIN_EXE_decision-dag"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["analyze", "examples/modular-ray-tracing.dag.json"])
        .output()
    else {
        panic!("failed to spawn decision-dag analyze (markdown)");
    };
    assert!(
        md_out.status.success(),
        "expected exit status 0 for `analyze`, stderr=`{}`",
        String::from_utf8_lossy(&md_out.stderr)
    );
    let markdown = String::from_utf8_lossy(&md_out.stdout);
    assert!(
        markdown.contains("Unblocked Anchors"),
        "expected Unblocked Anchors line in Markdown output"
    );
    assert!(
        !markdown.contains("flowchart TD") && !markdown.contains("```mermaid"),
        "expected Mermaid diagram to be omitted from Markdown output"
    );
    assert!(
        markdown.contains("when F1b") && markdown.contains("active if F1b"),
        "expected hard-edge triggers to be preserved in Markdown output"
    );
    assert!(
        markdown.contains("Strictly Independent"),
        "expected Strictly Independent classification in Markdown output"
    );
    assert!(
        markdown.contains("Recommended Coherent Core Profiles"),
        "expected Recommended Coherent Core Profiles heading in Markdown output"
    );
}

#[cfg(feature = "cli")]
#[test]
fn cli_no_args_prints_help_and_exits_nonzero_or_help() {
    let Ok(output) = std::process::Command::new(env!("CARGO_BIN_EXE_decision-dag")).output() else {
        panic!("failed to spawn decision-dag binary");
    };

    assert!(
        !output.status.success(),
        "expected non-zero exit when invoked with zero arguments"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stderr.contains("Usage:") || stdout.contains("Usage:"),
        "expected `Usage:` in stderr or stdout; stderr=`{stderr}`, stdout=`{stdout}`"
    );
    if cfg!(feature = "mcp") {
        assert!(
            stderr.contains("mcp") || stdout.contains("mcp"),
            "expected `mcp` subcommand in help output; stderr=`{stderr}`, stdout=`{stdout}`"
        );
    }
}

#[cfg(feature = "cli")]
#[test]
fn cli_analyze_example_succeeds() {
    let Ok(output) = std::process::Command::new(env!("CARGO_BIN_EXE_decision-dag"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "analyze",
            "examples/modular-ray-tracing.dag.json",
            "--format",
            "json",
        ])
        .output()
    else {
        panic!("failed to spawn decision-dag binary");
    };

    assert!(
        output.status.success(),
        "expected exit status 0, stderr=`{}`",
        String::from_utf8_lossy(&output.stderr)
    );
    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        panic!(
            "CLI JSON output should parse: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    };
    assert_eq!(
        parsed
            .get("metrics")
            .and_then(|m| m.get("recommended_core_profile_count"))
            .and_then(serde_json::Value::as_u64),
        Some(6)
    );
    assert_eq!(
        parsed
            .get("metrics")
            .and_then(|m| m.get("core_decision_ids"))
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(6)
    );
    assert!(
        parsed.get("core_profile_columns").is_none(),
        "expected `core_profile_columns` to be omitted in compact JSON"
    );
    assert!(
        parsed.get("soft_coherent_core_profiles").is_none(),
        "expected `soft_coherent_core_profiles` (> 32 rows) to be omitted in compact JSON"
    );
    assert_eq!(
        parsed
            .get("recommended_core_profiles")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(6)
    );
}

#[cfg(all(feature = "cli", feature = "mcp"))]
#[allow(clippy::too_many_lines)]
#[test]
fn mcp_stdio_initialize_list_and_call_tool() {
    use std::collections::HashMap;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::process::{Command, Stdio};

    let Ok(mut child) = Command::new(env!("CARGO_BIN_EXE_decision-dag"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        panic!("failed to spawn decision-dag mcp server");
    };

    let Some(mut stdin) = child.stdin.take() else {
        panic!("child stdin should be piped");
    };
    let Some(stdout) = child.stdout.take() else {
        panic!("child stdout should be piped");
    };

    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0.1.0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"analyze_decision_dag","arguments":{"manifest_path":"examples/modular-ray-tracing.dag.json","format":"json"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"analyze_decision_dag","arguments":{"manifest":{"title":"Inline Typed Test","decisions":[{"id":"A","options":["A1","A2"]},{"id":"B","options":["B1"]}]},"format":"json"}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"analyze_decision_dag","arguments":{"manifest_path":"examples/modular-ray-tracing.dag.json","format":"json","detail":"full"}}}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"get_manifest_schema","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"get_manifest_schema","arguments":{"include_schema":true}}}"#,
    ];

    for line in requests {
        if let Err(err) = writeln!(stdin, "{line}") {
            panic!("failed writing JSON-RPC line to MCP stdin: {err}");
        }
    }
    if let Err(err) = stdin.flush() {
        panic!("failed flushing MCP stdin: {err}");
    }

    let mut reader = BufReader::new(stdout);
    let mut responses: HashMap<u64, serde_json::Value> = HashMap::new();
    let mut line_buf = String::new();

    while responses.len() < 7 {
        line_buf.clear();
        let Ok(bytes) = reader.read_line(&mut line_buf) else {
            panic!("failed reading line from MCP stdout");
        };
        if bytes == 0 {
            break;
        }
        let trimmed = line_buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            panic!("MCP stdout line should be valid JSON-RPC: `{trimmed}`");
        };
        if let Some(id) = val.get("id").and_then(serde_json::Value::as_u64) {
            responses.insert(id, val);
        }
    }

    drop(stdin);
    let Ok(output) = child.wait_with_output() else {
        panic!("failed waiting for MCP server process");
    };
    assert!(
        output.status.success(),
        "MCP server exited with non-zero status; stderr=`{}`",
        String::from_utf8_lossy(&output.stderr)
    );

    let Some(init_resp) = responses.get(&1) else {
        panic!("missing JSON-RPC response for id=1");
    };
    assert_eq!(
        init_resp
            .get("result")
            .and_then(|r| r.get("serverInfo"))
            .and_then(|s| s.get("name"))
            .and_then(serde_json::Value::as_str),
        Some("decision-dag"),
        "expected `result.serverInfo.name == \"decision-dag\"` in initialize response: {init_resp}"
    );
    let instructions = init_resp
        .get("result")
        .and_then(|r| r.get("instructions"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    assert!(
        instructions.contains("Strictly Independent")
            && instructions.contains("from` DEPENDS ON `to"),
        "expected workflow and edge-direction instructions in initialize response: `{instructions}`"
    );

    let Some(list_resp) = responses.get(&2) else {
        panic!("missing JSON-RPC response for id=2");
    };
    let Some(tools) = list_resp
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(serde_json::Value::as_array)
    else {
        panic!("expected `result.tools` array in tools/list response: {list_resp}");
    };
    let tool_names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(serde_json::Value::as_str))
        .collect();
    assert!(
        tool_names.contains(&"analyze_decision_dag"),
        "expected `analyze_decision_dag` in {tool_names:?}"
    );
    assert!(
        tool_names.contains(&"validate_decision_dag"),
        "expected `validate_decision_dag` in {tool_names:?}"
    );
    assert!(
        tool_names.contains(&"get_manifest_schema"),
        "expected `get_manifest_schema` in {tool_names:?}"
    );
    let analyze_tool = tools
        .iter()
        .find(|t| t.get("name").and_then(serde_json::Value::as_str) == Some("analyze_decision_dag"))
        .expect("analyze_decision_dag tool entry");
    assert_eq!(
        analyze_tool
            .get("annotations")
            .and_then(|a| a.get("readOnlyHint"))
            .and_then(serde_json::Value::as_bool),
        Some(true),
        "expected readOnlyHint=true annotation on analyze_decision_dag"
    );
    assert!(
        analyze_tool
            .get("inputSchema")
            .and_then(|s| s.get("properties"))
            .and_then(|p| p.get("manifest"))
            .is_some(),
        "expected typed `manifest` property in analyze_decision_dag inputSchema"
    );

    let Some(call_resp) = responses.get(&3) else {
        panic!("missing JSON-RPC response for id=3");
    };
    let Some(text) = call_resp
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(serde_json::Value::as_str)
    else {
        panic!("expected `result.content[0].text` in tools/call response: {call_resp}");
    };
    let Ok(compact_json) = serde_json::from_str::<serde_json::Value>(text) else {
        panic!("expected valid JSON in id=3 tool output: `{text}`");
    };
    assert_eq!(
        compact_json
            .get("metrics")
            .and_then(|m| m.get("recommended_core_profile_count"))
            .and_then(serde_json::Value::as_u64),
        Some(6)
    );
    assert_eq!(
        compact_json
            .get("metrics")
            .and_then(|m| m.get("core_decision_ids"))
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(6)
    );
    assert!(
        compact_json.get("waves").is_none(),
        "expected `waves` to be omitted in compact mode"
    );
    assert!(
        compact_json.get("soft_graph_edges").is_none(),
        "expected `soft_graph_edges` to be omitted in compact mode"
    );
    assert!(
        compact_json.get("core_profile_columns").is_none(),
        "expected `core_profile_columns` to be omitted in compact mode"
    );
    assert!(
        compact_json.get("soft_coherent_core_profiles").is_none(),
        "expected `soft_coherent_core_profiles` (> 32 rows) to be omitted in compact mode"
    );
    assert!(
        compact_json.get("soft_coherent_assignments").is_none(),
        "expected `soft_coherent_assignments` to be omitted in compact mode"
    );
    assert_eq!(
        compact_json
            .get("soft_clusters")
            .and_then(serde_json::Value::as_array)
            .and_then(|clusters| clusters.first())
            .and_then(|cluster| cluster.get("edges"))
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(6)
    );
    let Some(rec_profiles) = compact_json
        .get("recommended_core_profiles")
        .and_then(serde_json::Value::as_array)
    else {
        panic!("expected `recommended_core_profiles` array in compact JSON: `{text}`");
    };
    assert_eq!(rec_profiles.len(), 6);
    for row in rec_profiles {
        assert_eq!(
            row.as_array().map(Vec::len),
            Some(6),
            "expected 6 columns in compact core profile row: {row}"
        );
    }

    let Some(typed_resp) = responses.get(&4) else {
        panic!("missing JSON-RPC response for id=4");
    };
    let Some(typed_text) = typed_resp
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(serde_json::Value::as_str)
    else {
        panic!("expected text in typed manifest tools/call response: {typed_resp}");
    };
    let Ok(typed_json) = serde_json::from_str::<serde_json::Value>(typed_text) else {
        panic!("expected valid JSON in id=4 typed manifest response: `{typed_text}`");
    };
    assert_eq!(
        typed_json
            .get("metrics")
            .and_then(|m| m.get("recommended_coherent_count"))
            .and_then(serde_json::Value::as_u64),
        Some(2)
    );
    assert_eq!(
        typed_json
            .get("soft_coherent_core_profiles")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1)
    );

    let Some(full_resp) = responses.get(&5) else {
        panic!("missing JSON-RPC response for id=5");
    };
    let Some(full_text) = full_resp
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(serde_json::Value::as_str)
    else {
        panic!("expected text in full detail tools/call response: {full_resp}");
    };
    let Ok(full_json) = serde_json::from_str::<serde_json::Value>(full_text) else {
        panic!("expected valid JSON in id=5 full detail response: `{full_text}`");
    };
    assert_eq!(
        full_json
            .get("soft_coherent_core_profiles")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(172)
    );
    assert_eq!(
        full_json
            .get("recommended_coherent_assignments")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(24)
    );
    assert_eq!(
        full_json
            .get("soft_coherent_assignments")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(688)
    );

    let Some(schema_default_resp) = responses.get(&6) else {
        panic!("missing JSON-RPC response for id=6");
    };
    let Some(schema_default_text) = schema_default_resp
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(serde_json::Value::as_str)
    else {
        panic!(
            "expected text in default get_manifest_schema tools/call response: {schema_default_resp}"
        );
    };
    assert!(
        schema_default_text.starts_with("Example manifest:"),
        "expected default get_manifest_schema response to start with `Example manifest:`: `{schema_default_text}`"
    );
    assert!(
        !schema_default_text.contains("\"$schema\""),
        "expected default get_manifest_schema response to omit JSON Schema: `{schema_default_text}`"
    );
    let default_example_json = schema_default_text
        .trim_start_matches("Example manifest:\n```json\n")
        .trim_end()
        .trim_end_matches("```")
        .trim();
    let Ok(default_example_manifest) =
        serde_json::from_str::<DecisionManifest>(default_example_json)
    else {
        panic!(
            "expected valid DecisionManifest example in id=6 response: `{default_example_json}`"
        );
    };
    if let Err(err) = decision_dag::validate_manifest(&default_example_manifest) {
        panic!(
            "compact example manifest from default get_manifest_schema failed validation: {err}"
        );
    }

    let Some(schema_resp) = responses.get(&7) else {
        panic!("missing JSON-RPC response for id=7");
    };
    let Some(schema_text) = schema_resp
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(serde_json::Value::as_str)
    else {
        panic!("expected text in get_manifest_schema tools/call response: {schema_resp}");
    };
    let Some((schema_part, example_part)) =
        schema_text.split_once("\n\nExample manifest:\n```json\n")
    else {
        panic!("expected schema and fenced JSON example in id=7 response: `{schema_text}`");
    };
    let Ok(schema_json) = serde_json::from_str::<serde_json::Value>(schema_part) else {
        panic!("expected valid JSON schema in id=7 response: `{schema_part}`");
    };
    assert_eq!(
        schema_json.get("title").and_then(serde_json::Value::as_str),
        Some("DecisionManifest")
    );
    let example_json = example_part.trim_end().trim_end_matches("```").trim();
    let Ok(example_manifest) = serde_json::from_str::<DecisionManifest>(example_json) else {
        panic!("expected valid DecisionManifest example in id=7 response: `{example_json}`");
    };
    if let Err(err) = decision_dag::validate_manifest(&example_manifest) {
        panic!("compact example manifest from get_manifest_schema failed validation: {err}");
    }
}
