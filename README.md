# decision-dag

Deterministic two-stage Hard and Soft dependency DAG analyzer and option-space pruner for RFCs, ADRs, and multi-decision architectures, available as a Rust library, CLI, and self-triggering MCP server.

## Why decision-dag

Multi-RFC designs and architecture decision suites often couple choices across subsystems. Estimating dependency waves, independence, and valid combinations manually or with an LLM causes missed cycles, hidden coupling, and miscounted option spaces. `decision-dag` computes the exact graph and option space deterministically from a JSON manifest:

1. **Stage 1: Hard Dependency DAG:** Validates schema references, detects cycles, resolves conditional applicability (`active_when`), and groups decisions into Kahn topological waves.
2. **Stage 2: Soft Dependency Overlay:** Layers non-blocking preferences and synergies (`soft_requires`, `soft_requires_any`, `soft_synergy`) onto the Hard DAG and extracts soft-coupled clusters.
3. **Starting-Decision Detection & Independence Ranking:** Identifies `free_starts` (`Strictly Independent`), `unblocked_anchors` (`0` hard and `0` soft blockers), and `least_dependent_order`, alongside four independence classes (`Strictly Independent`, `Hard-Independent / Soft-Coupled`, `Hard-Foundational`, `Hard-Dependent`, plus `Hard-Intermediate`) so teams can lock unconstrained choices first.
4. **Core Profile Projection:** Factors out `Strictly Independent` choices as an exact multiplier and collapses inactive conditional choices to `N/A`, showing the compact core profiles for both `Soft-Coherent` and `Recommended Coherent` sets.
5. **Self-Triggering MCP Server:** Embeds trigger intents, workflow instructions, edge-direction rules, read-only tool annotations, and the full manifest JSON Schema directly in the MCP protocol metadata so AI assistants discover and invoke it without custom prompt boilerplate.

Algorithmic evaluation eliminates LLM estimation errors because every edge, topological wave, cluster, and valid assignment is derived from exhaustive enumeration and graph traversal.

## Installation

### From crates.io

Install the full CLI and MCP server:

```bash
cargo install decision-dag
```

### From GitHub Releases

Download prebuilt archives for Linux (`x86_64`, `aarch64`), macOS (`x86_64`, `aarch64`), and Windows (`x86_64`) from [GitHub Releases](https://github.com/jancespivo/decision-dag/releases). Extract the `decision-dag` binary into a directory on your `PATH`.

### From Source

Install directly from the repository:

```bash
cargo install --git https://github.com/jancespivo/decision-dag
```

### As a Rust Library

Add the core library with minimal dependencies (excludes `clap`, `rmcp`, and `tokio`):

```bash
cargo add decision-dag --no-default-features
```

## Editor and AI Client MCP Setup

Run `decision-dag mcp` as a stdio Model Context Protocol (MCP) server in your editor or AI client. Make sure `decision-dag` is available on your `PATH` (or replace `"decision-dag"` with the absolute binary path).

### Zed

Add to `~/.config/zed/settings.json`:

```json
{
  "context_servers": {
    "decision-dag": {
      "command": "decision-dag",
      "args": ["mcp"]
    }
  }
}
```

### Claude Code

Register the server with the Claude Code CLI:

```bash
claude mcp add decision-dag -- decision-dag mcp
```

### Claude Desktop

Add to `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "decision-dag": {
      "command": "decision-dag",
      "args": ["mcp"]
    }
  }
}
```

### Cursor

Add to `.cursor/mcp.json` (project) or `~/.cursor/mcp.json` (global):

```json
{
  "mcpServers": {
    "decision-dag": {
      "command": "decision-dag",
      "args": ["mcp"]
    }
  }
}
```

### VS Code (GitHub Copilot MCP)

Add to `.vscode/mcp.json`:

```json
{
  "servers": {
    "decision-dag": {
      "type": "stdio",
      "command": "decision-dag",
      "args": ["mcp"]
    }
  }
}
```

### Windsurf

Add to `~/.codeium/windsurf/mcp_config.json`:

```json
{
  "mcpServers": {
    "decision-dag": {
      "command": "decision-dag",
      "args": ["mcp"]
    }
  }
}
```

### Neovim (mcphub.nvim)

Add to `~/.config/mcphub/servers.json`:

```json
{
  "mcpServers": {
    "decision-dag": {
      "command": "decision-dag",
      "args": ["mcp"]
    }
  }
}
```

### Exposed MCP Tools

`decision-dag mcp` exposes three tools:

- `analyze_decision_dag`: Runs Stage 1 Hard DAG analysis, Stage 2 Soft Overlay, starting-decision detection (`free_starts`, `unblocked_anchors`, `least_dependent_order`), independence classification, and core profile pruning. Accepts a typed `manifest` object, `manifest_json`, or `manifest_path`, optional `format` (`"markdown"` default or `"json"`), optional `detail` (`"compact"` default, omitting redundant fields, expanded assignments, and `> 32`-row `soft_coherent_core_profiles`, or `"full"` for all fields and expanded assignments), and optional `max_combinations`.
- `validate_decision_dag`: Validates manifest structure, option references, and Hard DAG acyclicity. Accepts a typed `manifest` object, `manifest_json`, or `manifest_path`.
- `get_manifest_schema`: Returns a complete multi-RFC example manifest by default (set `include_schema: true` to also include the full Draft 2020-12 JSON Schema for `DecisionManifest`).

### Self-Triggering Zero-Prompt MCP Behavior

`decision-dag mcp` works out of the box with no `AGENTS.md` or `CLAUDE.md` rules required:

- **Intent-matched tool description:** `analyze_decision_dag` advertises multi-RFC, ADR, feature-choice, and 3+ coupled-decision triggers directly in `tools/list`, instructing agents to prefer it over prose estimation.
- **Built-in workflow and schema:** Server `instructions` and inline JSON Schema definitions provide the two-stage workflow, edge-direction convention (`from` depends on `to`), and `active_when` / `soft_deps` rules in a single round-trip.
- **Non-intrusive read-only execution:** All tools set `readOnlyHint: true`, allowing editors to run analysis automatically without per-call write confirmation prompts.

If you want strict enforcement across every multi-decision prompt even when the user does not mention dependency analysis, you can optionally add one tool-agnostic rule to your `AGENTS.md`:

```markdown
When creating or reviewing multiple RFCs or 3+ coupled architectural choices, run a two-stage Hard + Soft dependency analysis with an available decision-analysis tool instead of estimating in prose, and present independent and least-dependent starting decisions first.
```

## CLI Usage

Running `decision-dag` with no arguments prints help:

```bash
decision-dag
```

Analyze a manifest and render a Markdown report:

```bash
decision-dag analyze examples/modular-ray-tracing.dag.json
```

Analyze a manifest and emit structured JSON (uses compact detail by default, or pass `--detail full` for expanded assignments):

```bash
decision-dag analyze examples/modular-ray-tracing.dag.json --format json
```

Validate a manifest and verify that its Hard DAG is acyclic:

```bash
decision-dag validate examples/modular-ray-tracing.dag.json
```

Print the JSON Schema for `DecisionManifest`:

```bash
decision-dag schema
```

Start the stdio MCP server:

```bash
decision-dag mcp
```

## Rust Library Example

```rust
use decision_dag::{
    DEFAULT_MAX_COMBINATIONS, DecisionManifest, DecisionSpec, HardDep, analyze_manifest,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = DecisionManifest {
        title: String::from("Service Architecture"),
        decisions: vec![
            DecisionSpec {
                id: String::from("Storage"),
                rfc: String::from("ADR-001"),
                label: String::from("Primary Storage"),
                options: vec![String::from("Postgres"), String::from("Sqlite")],
                discouraged: Vec::new(),
                active_when: None,
            },
            DecisionSpec {
                id: String::from("Cache"),
                rfc: String::from("ADR-002"),
                label: String::from("Cache Layer"),
                options: vec![String::from("Redis"), String::from("InMemory")],
                discouraged: Vec::new(),
                active_when: None,
            },
        ],
        hard_deps: vec![HardDep {
            from: String::from("Cache"),
            to: String::from("Storage"),
            when_option: None,
            requires_any_of: None,
            reason: String::from("Cache invalidation depends on storage selection."),
        }],
        soft_deps: Vec::new(),
    };

    let report = analyze_manifest(&manifest, DEFAULT_MAX_COMBINATIONS)?;
    println!("Waves: {:?}", report.waves);
    println!("Free starts: {:?}", report.starting_decisions.free_starts);
    println!("Coherent profiles: {}", report.metrics.recommended_core_profile_count);
    Ok(())
}
```

## Manifest Format and Independence Classes

A `*.dag.json` manifest contains a `title`, an ordered list of `decisions`, optional `hard_deps`, and optional `soft_deps`. See `examples/modular-ray-tracing.dag.json` or run `decision-dag schema` for the full JSON Schema.

### Manifest Elements

- `decisions`: Array of decision objects (`id`, optional `rfc`, optional `label`, `options`, optional `discouraged`, optional `active_when`). Options listed in `discouraged` remain valid in the `Soft-Coherent` set and are excluded from the `Recommended Coherent` set.
- `active_when`: Optional applicability rule (`{ "decision": "<upstream_id>", "in": ["<opt>", ...] }`). When the upstream decision selects another value or `N/A`, the conditional decision collapses to `N/A`.
- `hard_deps`: Array of strict technical dependencies (`from`, `to`, optional `when_option`, optional `requires_any_of`, optional `reason`). Forms the Stage 1 DAG and blocks cycles.
- `soft_deps`: Array of Stage 2 preference and synergy rules tagged by `kind`:
  - `soft_requires`: When `from` selects `when_option`, `to` must select one of `prefers_any_of` to stay in the `Soft-Coherent` set.
  - `soft_requires_any`: When `from` selects `when_option`, at least one clause in `targets` (`to`, `prefers_any_of`) must hold in the `Soft-Coherent` set.
  - `soft_synergy`: When `from` selects `when_option`, sibling `targets` must hold (all targets when `require_all` is `true`, or at least one when `false`) to enter the `Recommended Coherent` set.

### Independence Classes

Each decision is classified from the combined Hard and Soft graph:

- `Strictly Independent`: Zero hard blockers, zero hard dependents, and zero soft couplings. Safe to decide in any order without affecting other decisions.
- `Hard-Independent / Soft-Coupled`: Zero hard edges, but linked to sibling decisions through `soft_deps`.
- `Hard-Foundational`: Zero upstream hard blockers, with one or more downstream hard dependents.
- `Hard-Dependent`: One or more upstream hard blockers, with zero downstream hard dependents.

Decisions that have both upstream hard blockers and downstream hard dependents are reported as `Hard-Intermediate (Foundational + Dependent)`.

## Development, Conventional Commits, and Releasing

This repository uses Conventional Commits enforced by a local Git hook and automated releases via `just release`. See [CONTRIBUTING.md](CONTRIBUTING.md) for local formatting, Clippy, test commands, and hook setup, and [RELEASE.md](RELEASE.md) for release procedures.

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
