//! Deterministic Markdown + Mermaid rendering for [`AnalysisReport`].

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Write as _};

use decision_dag::model::{AnalysisReport, SoftDepKind};

use crate::transform::{
    format_hard_triggers, format_soft_triggers, independence_display_name, soft_dep_kind_name,
};

const MAX_MARKDOWN_SOFT_PROFILE_ROWS: usize = 32;

fn push_fmt(out: &mut String, args: fmt::Arguments<'_>) {
    out.write_fmt(args)
        .unwrap_or_else(|err| unreachable!("writing to in-memory String cannot fail: {err}"));
}

/// Renders an [`AnalysisReport`] as structured Markdown with an embedded Mermaid diagram.
#[must_use]
pub fn render_markdown(report: &AnalysisReport) -> String {
    let mut out = String::with_capacity(4096);
    let mult_expr = format_multiplier_expr(report);

    push_fmt(&mut out, format_args!("# {}\n\n", report.title));
    write_summary_section(&mut out, report, &mult_expr);
    write_mermaid_section(&mut out, report);
    write_independence_section(&mut out, report);
    write_clusters_section(&mut out, report);
    write_profiles_section(&mut out, report, &mult_expr);

    out
}

fn write_summary_section(out: &mut String, report: &AnalysisReport, mult_expr: &str) {
    let m = &report.metrics;
    out.push_str("## 1. Summary Metrics\n\n");
    out.push_str("| Stage | Count | Notes |\n");
    out.push_str("| :--- | :--- | :--- |\n");
    push_fmt(
        out,
        format_args!(
            "| Raw Cartesian Space | {} | Product of option counts across {} decisions |\n",
            m.raw_cartesian_count,
            report.decisions.len()
        ),
    );
    push_fmt(
        out,
        format_args!(
            "| Unique Normalized | {} | Inactive conditional decisions collapsed to N/A |\n",
            m.unique_normalized_count
        ),
    );
    push_fmt(
        out,
        format_args!(
            "| Hard-Valid | {} | Satisfies all hard_deps and active_when rules |\n",
            m.hard_valid_count
        ),
    );
    push_fmt(
        out,
        format_args!(
            "| Soft-Coherent | {} | Satisfies soft_requires and soft_requires_any ({} core profiles, {mult_expr} = {}x) |\n",
            m.soft_coherent_count,
            m.soft_core_profile_count,
            m.strictly_independent_soft_multiplier
        ),
    );
    push_fmt(
        out,
        format_args!(
            "| Recommended Coherent | {} | Excludes discouraged options and satisfies soft_synergy ({} core profiles, {mult_expr} = {}x) |\n\n",
            m.recommended_coherent_count,
            m.recommended_core_profile_count,
            m.strictly_independent_recommended_multiplier
        ),
    );
}

fn write_mermaid_section(out: &mut String, report: &AnalysisReport) {
    out.push_str("## 2. Hard and Soft Dependency Graph\n\n");
    out.push_str("```mermaid\n");
    out.push_str("flowchart TD\n");
    for dec in &report.decisions {
        let node_id = mermaid_node_id(&dec.id);
        let scope = if dec.rfc.is_empty() {
            String::new()
        } else {
            format!(" ({})", dec.rfc)
        };
        let label = if dec.label.is_empty() {
            format!("{}{scope}", dec.id)
        } else {
            format!("{}{scope}: {}", dec.id, dec.label)
        };
        let safe_label = label.replace('"', "'");
        push_fmt(out, format_args!("    {node_id}[\"{safe_label}\"]\n"));
    }
    for edge in &report.hard_graph_edges {
        let src = mermaid_node_id(&edge.from);
        let dst = mermaid_node_id(&edge.to);
        let lbl = format_hard_triggers(&edge.triggers).replace('"', "'");
        push_fmt(out, format_args!("    {src} -->|\"{lbl}\"| {dst}\n"));
    }
    for edge in &report.soft_graph_edges {
        let src = mermaid_node_id(&edge.from);
        let dst = mermaid_node_id(&edge.to);
        let lbl = format_soft_triggers(&edge.triggers).replace('"', "'");
        push_fmt(out, format_args!("    {src} -.->|\"{lbl}\"| {dst}\n"));
    }
    out.push_str("```\n\n");
    out.push_str(
        "Solid arrows (`-->`) mark Hard DAG edges. Dashed arrows (`-.->`) mark Soft Dependency edges.\n\n",
    );
}

fn write_independence_section(out: &mut String, report: &AnalysisReport) {
    out.push_str("## 3. Decision Independence and Recommended Order\n\n");
    let sd = &report.starting_decisions;
    let free = join_backticked_or_none(&sd.free_starts);
    let anchors = join_backticked_or_none(&sd.unblocked_anchors);
    let order = sd
        .least_dependent_order
        .iter()
        .map(|id| format!("`{id}`"))
        .collect::<Vec<_>>()
        .join(" -> ");
    push_fmt(
        out,
        format_args!("- **Free Starting Decisions (`Strictly Independent`):** {free}\n"),
    );
    push_fmt(
        out,
        format_args!("- **Unblocked Anchors (`0` Hard, `0` Soft Blockers):** {anchors}\n"),
    );
    push_fmt(
        out,
        format_args!("- **Least-Dependent Sequence:** {order}\n\n"),
    );

    out.push_str(
        "| Wave | Decision | RFC | Class | Hard Blockers | Soft Blockers | Hard Dependents | Soft Couplings |\n",
    );
    out.push_str("| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |\n");
    for dec in &report.decisions {
        let desc = if dec.label.is_empty() {
            format!("`{}`", dec.id)
        } else {
            format!("`{}` ({})", dec.id, dec.label)
        };
        let rfc = if dec.rfc.is_empty() { "-" } else { &dec.rfc };
        let hard_blockers = join_or_none(&dec.hard_blockers);
        let soft_blockers = join_or_none(&dec.soft_blockers);
        let dependents = join_or_none(&dec.hard_dependents);
        let softs = join_or_none(&dec.soft_couplings);
        push_fmt(
            out,
            format_args!(
                "| Wave {} | {desc} | {rfc} | {} | {hard_blockers} | {soft_blockers} | {dependents} | {softs} |\n",
                dec.wave,
                independence_display_name(dec.class)
            ),
        );
    }
    out.push('\n');
}

struct EdgeGroup<'a> {
    kind: SoftDepKind,
    when_option: &'a str,
    reason: &'a str,
    froms: Vec<&'a str>,
    tos: Vec<&'a str>,
}

fn write_clusters_section(out: &mut String, report: &AnalysisReport) {
    out.push_str("## 4. Soft-Coupled Clusters\n\n");
    if report.soft_clusters.is_empty() {
        out.push_str("None.\n\n");
        return;
    }

    for cluster in &report.soft_clusters {
        let decs = cluster
            .decisions
            .iter()
            .map(|d| format!("`{d}`"))
            .collect::<Vec<_>>()
            .join(", ");
        push_fmt(
            out,
            format_args!(
                "- **Cluster {}** ({} decisions): {decs}\n",
                cluster.cluster_id,
                cluster.decisions.len()
            ),
        );

        let mut group_indices: HashMap<(SoftDepKind, &str, &str), usize> = HashMap::new();
        let mut groups: Vec<EdgeGroup<'_>> = Vec::new();
        for edge in &cluster.edges {
            let key = (edge.kind, edge.when_option.as_str(), edge.reason.as_str());
            let idx = match group_indices.entry(key) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => {
                    let idx = groups.len();
                    entry.insert(idx);
                    groups.push(EdgeGroup {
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

        for group in groups {
            let froms = join_backticked_strs(&group.froms);
            let tos = join_backticked_strs(&group.tos);
            let reason = if group.reason.is_empty() {
                String::new()
            } else {
                format!(": {}", group.reason)
            };
            push_fmt(
                out,
                format_args!(
                    "  - {froms} -> {tos} (`{}` on `{}`{reason})\n",
                    soft_dep_kind_name(group.kind),
                    group.when_option
                ),
            );
        }
    }
    out.push('\n');
}

fn write_profiles_section(out: &mut String, report: &AnalysisReport, mult_expr: &str) {
    let m = &report.metrics;
    out.push_str("## 5. Recommended Coherent Core Profiles\n\n");
    push_fmt(
        out,
        format_args!(
            "Projected onto coupled decisions ({} decisions). Strictly independent multiplier: `{mult_expr} = {}x`.\n\n",
            m.core_decision_ids.len(),
            m.strictly_independent_recommended_multiplier
        ),
    );
    write_profile_table(out, &m.core_decision_ids, &report.recommended_core_profiles);
    out.push('\n');

    out.push_str("## 6. All Soft-Coherent Core Profiles\n\n");
    push_fmt(
        out,
        format_args!(
            "Total soft-coherent core profiles: **{}** (strictly independent multiplier: `{mult_expr} = {}x`, total soft-coherent assignments: **{}**).\n\n",
            m.soft_core_profile_count,
            m.strictly_independent_soft_multiplier,
            m.soft_coherent_count
        ),
    );
    if report.soft_coherent_core_profiles.len() <= MAX_MARKDOWN_SOFT_PROFILE_ROWS {
        write_profile_table(
            out,
            &m.core_decision_ids,
            &report.soft_coherent_core_profiles,
        );
    } else {
        push_fmt(
            out,
            format_args!(
                "Table omitted because {} rows exceed the {MAX_MARKDOWN_SOFT_PROFILE_ROWS}-row Markdown display limit. Use JSON format to inspect all profiles.\n",
                report.soft_coherent_core_profiles.len()
            ),
        );
    }
}

fn write_profile_table(
    out: &mut String,
    core_ids: &[String],
    profiles: &[BTreeMap<String, Option<String>>],
) {
    if profiles.is_empty() {
        out.push_str("No coherent profiles satisfy all constraints.\n");
        return;
    }
    if core_ids.is_empty() {
        out.push_str("All decisions are strictly independent (1 trivial empty core).\n");
        return;
    }

    out.push_str("| # |");
    for id in core_ids {
        push_fmt(out, format_args!(" {id} |"));
    }
    out.push('\n');

    out.push_str("| :--- |");
    for _ in core_ids {
        out.push_str(" :--- |");
    }
    out.push('\n');

    for (idx, prof) in profiles.iter().enumerate() {
        push_fmt(out, format_args!("| {} |", idx + 1));
        for id in core_ids {
            let val = prof.get(id).and_then(Option::as_deref).unwrap_or("N/A");
            push_fmt(out, format_args!(" {val} |"));
        }
        out.push('\n');
    }
}

fn format_multiplier_expr(report: &AnalysisReport) -> String {
    if report.metrics.strictly_independent_ids.is_empty() {
        return String::from("1");
    }
    report
        .metrics
        .strictly_independent_ids
        .iter()
        .map(|id| {
            let count = report
                .decisions
                .iter()
                .find(|d| &d.id == id)
                .map_or(1, |d| d.options.len());
            format!("{id} ({count})")
        })
        .collect::<Vec<_>>()
        .join(" x ")
}

fn join_or_none(items: &[String]) -> String {
    if items.is_empty() {
        String::from("None")
    } else {
        items.join(", ")
    }
}

fn join_backticked_or_none(items: &[String]) -> String {
    if items.is_empty() {
        String::from("None")
    } else {
        items
            .iter()
            .map(|id| format!("`{id}`"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn join_backticked_strs(items: &[&str]) -> String {
    items
        .iter()
        .map(|id| format!("`{id}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn mermaid_node_id(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}
