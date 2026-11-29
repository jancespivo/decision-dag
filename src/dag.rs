//! Manifest validation, Stage 1 Hard Dependency DAG, and Stage 2 Soft Dependency overlay.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use crate::error::DecisionDagError;
use crate::model::{
    ActiveWhen, DecisionManifest, DecisionReport, DecisionSpec, HardDep, HardEdgeTrigger,
    HardGraphEdge, IndependenceClass, SoftCluster, SoftDep, SoftDepKind, SoftEdgeDetail,
    SoftEdgeTrigger, SoftGraphEdge, StartingDecisions,
};

/// Validated decision manifest paired with fast lookup indices.
#[derive(Debug, Clone)]
pub(crate) struct ValidatedManifest<'a> {
    pub(crate) by_id: HashMap<&'a str, &'a DecisionSpec>,
    pub(crate) discouraged_by_id: HashMap<&'a str, HashSet<&'a str>>,
    pub(crate) order_index: HashMap<&'a str, usize>,
}

/// Validates structural integrity and referential consistency of a [`DecisionManifest`].
pub fn validate_manifest(manifest: &DecisionManifest) -> Result<(), DecisionDagError> {
    let validated = validate_internal(manifest)?;
    let _dag = build_hard_dag(manifest, &validated)?;
    Ok(())
}

pub(crate) fn validate_internal(
    manifest: &DecisionManifest,
) -> Result<ValidatedManifest<'_>, DecisionDagError> {
    if manifest.title.trim().is_empty() {
        return Err(DecisionDagError::Validation(String::from(
            "manifest `title` must be non-empty",
        )));
    }
    if manifest.decisions.is_empty() {
        return Err(DecisionDagError::Validation(String::from(
            "manifest `decisions` must contain at least one decision",
        )));
    }

    let mut by_id: HashMap<&str, &DecisionSpec> = HashMap::with_capacity(manifest.decisions.len());
    let mut options_by_id: HashMap<&str, HashSet<&str>> =
        HashMap::with_capacity(manifest.decisions.len());
    let mut discouraged_by_id: HashMap<&str, HashSet<&str>> =
        HashMap::with_capacity(manifest.decisions.len());
    let mut order_index: HashMap<&str, usize> = HashMap::with_capacity(manifest.decisions.len());

    for (idx, dec) in manifest.decisions.iter().enumerate() {
        let (id, opts, disc) = validate_decision_spec(idx, dec, &by_id)?;
        by_id.insert(id, dec);
        options_by_id.insert(id, opts);
        discouraged_by_id.insert(id, disc);
        order_index.insert(id, idx);
    }

    validate_active_when_clauses(&manifest.decisions, &options_by_id)?;

    for (idx, dep) in manifest.hard_deps.iter().enumerate() {
        validate_hard_dep(idx, dep, &options_by_id)?;
    }

    for (idx, dep) in manifest.soft_deps.iter().enumerate() {
        validate_soft_dep(idx, dep, &options_by_id)?;
    }

    Ok(ValidatedManifest {
        by_id,
        discouraged_by_id,
        order_index,
    })
}

fn validate_decision_spec<'a>(
    idx: usize,
    dec: &'a DecisionSpec,
    existing: &HashMap<&str, &DecisionSpec>,
) -> Result<(&'a str, HashSet<&'a str>, HashSet<&'a str>), DecisionDagError> {
    let id = dec.id.trim();
    if id.is_empty() || id != dec.id {
        return Err(DecisionDagError::Validation(format!(
            "decision at index {idx} has empty or untrimmed id `{}`",
            dec.id
        )));
    }
    if existing.contains_key(id) {
        return Err(DecisionDagError::Validation(format!(
            "duplicate decision id `{id}`"
        )));
    }
    if dec.options.is_empty() {
        return Err(DecisionDagError::Validation(format!(
            "decision `{id}` must declare at least one option"
        )));
    }

    let mut opts = HashSet::with_capacity(dec.options.len());
    for opt in &dec.options {
        let trimmed = opt.trim();
        if trimmed.is_empty() || trimmed != opt || opt == "N/A" {
            return Err(DecisionDagError::Validation(format!(
                "decision `{id}` has invalid option `{opt}`"
            )));
        }
        if !opts.insert(opt.as_str()) {
            return Err(DecisionDagError::Validation(format!(
                "decision `{id}` declares duplicate option `{opt}`"
            )));
        }
    }

    let mut disc = HashSet::with_capacity(dec.discouraged.len());
    for opt in &dec.discouraged {
        if !opts.contains(opt.as_str()) {
            return Err(DecisionDagError::Validation(format!(
                "decision `{id}` discouraged option `{opt}` is not in options"
            )));
        }
        disc.insert(opt.as_str());
    }

    Ok((id, opts, disc))
}

fn validate_active_when_clauses(
    decisions: &[DecisionSpec],
    options_by_id: &HashMap<&str, HashSet<&str>>,
) -> Result<(), DecisionDagError> {
    for dec in decisions {
        let Some(ActiveWhen {
            decision,
            in_options,
        }) = &dec.active_when
        else {
            continue;
        };
        let Some(up_opts) = options_by_id.get(decision.as_str()) else {
            return Err(DecisionDagError::Validation(format!(
                "decision `{}` active_when references unknown decision `{decision}`",
                dec.id
            )));
        };
        if decision == &dec.id {
            return Err(DecisionDagError::Validation(format!(
                "decision `{}` active_when cannot reference itself",
                dec.id
            )));
        }
        if in_options.is_empty() {
            return Err(DecisionDagError::Validation(format!(
                "decision `{}` active_when `in` must be non-empty",
                dec.id
            )));
        }
        for opt in in_options {
            if !up_opts.contains(opt.as_str()) {
                return Err(DecisionDagError::Validation(format!(
                    "decision `{}` active_when option `{opt}` not found on `{decision}`",
                    dec.id
                )));
            }
        }
    }
    Ok(())
}

fn validate_hard_dep(
    idx: usize,
    dep: &HardDep,
    options_by_id: &HashMap<&str, HashSet<&str>>,
) -> Result<(), DecisionDagError> {
    let Some(from_opts) = options_by_id.get(dep.from.as_str()) else {
        return Err(DecisionDagError::Validation(format!(
            "hard_deps[{idx}] unknown `from` decision `{}`",
            dep.from
        )));
    };
    let Some(to_opts) = options_by_id.get(dep.to.as_str()) else {
        return Err(DecisionDagError::Validation(format!(
            "hard_deps[{idx}] unknown `to` decision `{}`",
            dep.to
        )));
    };
    if dep.from == dep.to {
        return Err(DecisionDagError::Validation(format!(
            "hard_deps[{idx}] cannot self-reference `{}`",
            dep.from
        )));
    }
    if let Some(when_opt) = &dep.when_option
        && !from_opts.contains(when_opt.as_str())
    {
        return Err(DecisionDagError::Validation(format!(
            "hard_deps[{idx}] `when_option` `{when_opt}` not found on `{}`",
            dep.from
        )));
    }
    if let Some(req_opts) = &dep.requires_any_of {
        if req_opts.is_empty() {
            return Err(DecisionDagError::Validation(format!(
                "hard_deps[{idx}] `requires_any_of` must not be empty when provided"
            )));
        }
        for req in req_opts {
            if !to_opts.contains(req.as_str()) {
                return Err(DecisionDagError::Validation(format!(
                    "hard_deps[{idx}] required option `{req}` not found on `{}`",
                    dep.to
                )));
            }
        }
    }
    Ok(())
}

fn validate_soft_dep(
    idx: usize,
    dep: &SoftDep,
    options_by_id: &HashMap<&str, HashSet<&str>>,
) -> Result<(), DecisionDagError> {
    let (from, when_opt) = dep.trigger();
    let Some(from_opts) = options_by_id.get(from) else {
        return Err(DecisionDagError::Validation(format!(
            "soft_deps[{idx}] unknown `from` decision `{from}`"
        )));
    };
    if !from_opts.contains(when_opt) {
        return Err(DecisionDagError::Validation(format!(
            "soft_deps[{idx}] `when_option` `{when_opt}` not found on `{from}`"
        )));
    }

    match dep {
        SoftDep::SoftRequires {
            to, prefers_any_of, ..
        } => {
            validate_soft_target(idx, from, to, prefers_any_of, options_by_id)?;
        }
        SoftDep::SoftRequiresAny { targets, .. } | SoftDep::SoftSynergy { targets, .. } => {
            if targets.is_empty() {
                return Err(DecisionDagError::Validation(format!(
                    "soft_deps[{idx}] `targets` must be non-empty"
                )));
            }
            for target in targets {
                validate_soft_target(idx, from, &target.to, &target.prefers_any_of, options_by_id)?;
            }
        }
    }

    Ok(())
}

fn validate_soft_target(
    idx: usize,
    from: &str,
    to: &str,
    prefers_any_of: &[String],
    options_by_id: &HashMap<&str, HashSet<&str>>,
) -> Result<(), DecisionDagError> {
    let Some(to_opts) = options_by_id.get(to) else {
        return Err(DecisionDagError::Validation(format!(
            "soft_deps[{idx}] target references unknown decision `{to}`"
        )));
    };
    if from == to {
        return Err(DecisionDagError::Validation(format!(
            "soft_deps[{idx}] cannot self-reference `{from}`"
        )));
    }
    if prefers_any_of.is_empty() {
        return Err(DecisionDagError::Validation(format!(
            "soft_deps[{idx}] target `{to}` must list at least one preferred option"
        )));
    }
    for opt in prefers_any_of {
        if !to_opts.contains(opt.as_str()) {
            return Err(DecisionDagError::Validation(format!(
                "soft_deps[{idx}] preferred option `{opt}` not found on `{to}`"
            )));
        }
    }
    Ok(())
}

/// Stage 1 Hard Dependency DAG result.
pub(crate) struct HardDagResult {
    pub(crate) waves: Vec<Vec<String>>,
    pub(crate) wave_of: HashMap<String, usize>,
    pub(crate) blockers_of: HashMap<String, BTreeSet<String>>,
    pub(crate) dependents_of: HashMap<String, BTreeSet<String>>,
    pub(crate) hard_graph_edges: Vec<HardGraphEdge>,
}

pub(crate) fn build_hard_dag(
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
) -> Result<HardDagResult, DecisionDagError> {
    let mut adj: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut blockers_of: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut dependents_of: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut in_deg: HashMap<String, usize> = HashMap::new();
    let mut edge_triggers: BTreeMap<(String, String), Vec<HardEdgeTrigger>> = BTreeMap::new();

    for dec in &manifest.decisions {
        adj.insert(dec.id.clone(), BTreeSet::new());
        blockers_of.insert(dec.id.clone(), BTreeSet::new());
        dependents_of.insert(dec.id.clone(), BTreeSet::new());
        in_deg.insert(dec.id.clone(), 0);
    }

    let mut add_edge = |upstream: &str, downstream: &str, trigger: HardEdgeTrigger| {
        edge_triggers
            .entry((upstream.to_owned(), downstream.to_owned()))
            .or_default()
            .push(trigger);
        if let Some(children) = adj.get_mut(upstream)
            && children.insert(downstream.to_owned())
        {
            if let Some(deg) = in_deg.get_mut(downstream) {
                *deg += 1;
            }
            if let Some(blk) = blockers_of.get_mut(downstream) {
                blk.insert(upstream.to_owned());
            }
            if let Some(dep) = dependents_of.get_mut(upstream) {
                dep.insert(downstream.to_owned());
            }
        }
    };

    for dep in &manifest.hard_deps {
        let trigger = dep
            .when_option
            .as_ref()
            .map_or(HardEdgeTrigger::Always, |opt| {
                HardEdgeTrigger::WhenOption(opt.clone())
            });
        add_edge(&dep.to, &dep.from, trigger);
    }
    for dec in &manifest.decisions {
        if let Some(aw) = &dec.active_when {
            add_edge(
                &aw.decision,
                &dec.id,
                HardEdgeTrigger::ActiveWhen(aw.in_options.clone()),
            );
        }
    }

    let (waves, wave_of) = kahn_topological_waves(manifest, validated, &adj, &mut in_deg)?;
    let hard_graph_edges = collapse_hard_edges(edge_triggers);

    Ok(HardDagResult {
        waves,
        wave_of,
        blockers_of,
        dependents_of,
        hard_graph_edges,
    })
}

type KahnWaveOutput = (Vec<Vec<String>>, HashMap<String, usize>);

fn kahn_topological_waves(
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
    adj: &HashMap<String, BTreeSet<String>>,
    in_deg: &mut HashMap<String, usize>,
) -> Result<KahnWaveOutput, DecisionDagError> {
    let mut current_wave: Vec<String> = manifest
        .decisions
        .iter()
        .filter(|d| in_deg.get(&d.id).copied().unwrap_or(0) == 0)
        .map(|d| d.id.clone())
        .collect();

    let mut waves: Vec<Vec<String>> = Vec::new();
    let mut wave_of: HashMap<String, usize> = HashMap::new();
    let mut visited_count = 0usize;

    while !current_wave.is_empty() {
        let wave_idx = waves.len();
        for node in &current_wave {
            wave_of.insert(node.clone(), wave_idx);
            visited_count += 1;
        }
        waves.push(current_wave.clone());

        let mut next_candidates: Vec<String> = Vec::new();
        for node in &current_wave {
            if let Some(children) = adj.get(node) {
                for child in children {
                    if let Some(deg) = in_deg.get_mut(child) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            next_candidates.push(child.clone());
                        }
                    }
                }
            }
        }
        next_candidates.sort_by_key(|id| {
            validated
                .order_index
                .get(id.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
        current_wave = next_candidates;
    }

    if visited_count != manifest.decisions.len() {
        let remaining: BTreeSet<String> = in_deg
            .iter()
            .filter_map(|(k, &v)| if v > 0 { Some(k.clone()) } else { None })
            .collect();
        let cycle_path = find_cycle_path(&remaining, adj);
        let nodes = remaining.into_iter().collect();
        return Err(DecisionDagError::CycleDetected { cycle_path, nodes });
    }

    Ok((waves, wave_of))
}

fn collapse_hard_edges(
    edge_triggers: BTreeMap<(String, String), Vec<HardEdgeTrigger>>,
) -> Vec<HardGraphEdge> {
    edge_triggers
        .into_iter()
        .map(|((from, to), triggers)| {
            let mut dedup = BTreeSet::new();
            let unique_triggers = triggers
                .into_iter()
                .filter(|t| dedup.insert(t.clone()))
                .collect();
            HardGraphEdge {
                from,
                to,
                triggers: unique_triggers,
            }
        })
        .collect()
}

fn find_cycle_path(
    remaining: &BTreeSet<String>,
    adj: &HashMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let mut state: HashMap<&str, u8> = HashMap::new();
    let mut stack: Vec<String> = Vec::new();

    for start in remaining {
        if state.get(start.as_str()).copied().unwrap_or(0) == 0
            && let Some(path) = dfs_cycle(start, remaining, adj, &mut state, &mut stack)
        {
            return path;
        }
    }
    remaining.iter().cloned().collect()
}

fn dfs_cycle<'a>(
    node: &'a str,
    remaining: &'a BTreeSet<String>,
    adj: &'a HashMap<String, BTreeSet<String>>,
    state: &mut HashMap<&'a str, u8>,
    stack: &mut Vec<String>,
) -> Option<Vec<String>> {
    state.insert(node, 1);
    stack.push(node.to_owned());

    if let Some(children) = adj.get(node) {
        for next in children {
            if !remaining.contains(next) {
                continue;
            }
            let st = state.get(next.as_str()).copied().unwrap_or(0);
            if st == 1 {
                if let Some(pos) = stack.iter().position(|x| x == next) {
                    let mut cycle = stack[pos..].to_vec();
                    cycle.push(next.clone());
                    return Some(cycle);
                }
            } else if st == 0
                && let Some(found) = dfs_cycle(next, remaining, adj, state, stack)
            {
                return Some(found);
            }
        }
    }

    let _popped = stack.pop();
    state.insert(node, 2);
    None
}

/// Stage 2 Soft Dependency Layer result.
pub(crate) struct SoftLayerResult {
    pub(crate) starting_decisions: StartingDecisions,
    pub(crate) decision_reports: Vec<DecisionReport>,
    pub(crate) soft_clusters: Vec<SoftCluster>,
    pub(crate) soft_graph_edges: Vec<SoftGraphEdge>,
}

pub(crate) fn analyze_soft_layer(
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
    hard: &HardDagResult,
) -> SoftLayerResult {
    let collected = collect_soft_edges(manifest);
    let decision_reports = build_decision_reports(manifest, validated, hard, &collected);
    let starting_decisions = compute_starting_decisions(&decision_reports, validated);
    let soft_clusters = extract_soft_clusters(
        manifest,
        validated,
        &collected.neighbors,
        &collected.edge_details,
    );
    let soft_graph_edges = collapse_soft_edges(collected.directed_triggers);

    SoftLayerResult {
        starting_decisions,
        decision_reports,
        soft_clusters,
        soft_graph_edges,
    }
}

fn collapse_soft_edges(
    directed_triggers: BTreeMap<(String, String), Vec<SoftEdgeTrigger>>,
) -> Vec<SoftGraphEdge> {
    directed_triggers
        .into_iter()
        .map(|((from, to), triggers)| {
            let mut dedup = BTreeSet::new();
            let unique_triggers = triggers
                .into_iter()
                .filter(|t| dedup.insert(t.clone()))
                .collect();
            SoftGraphEdge {
                from,
                to,
                triggers: unique_triggers,
            }
        })
        .collect()
}

struct SoftEdgesCollected {
    neighbors: HashMap<String, BTreeSet<String>>,
    blockers: HashMap<String, BTreeSet<String>>,
    dependents: HashMap<String, BTreeSet<String>>,
    edge_details: Vec<SoftEdgeDetail>,
    directed_triggers: BTreeMap<(String, String), Vec<SoftEdgeTrigger>>,
}

impl SoftEdgesCollected {
    fn new(decisions: &[DecisionSpec]) -> Self {
        let map = || -> HashMap<String, BTreeSet<String>> {
            decisions
                .iter()
                .map(|d| (d.id.clone(), BTreeSet::new()))
                .collect()
        };
        Self {
            neighbors: map(),
            blockers: map(),
            dependents: map(),
            edge_details: Vec::new(),
            directed_triggers: BTreeMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn register(
        &mut self,
        graph_src: &str,
        graph_dst: &str,
        detail_from: &str,
        detail_to: &str,
        is_directed_blocker: bool,
        kind: SoftDepKind,
        when_option: &str,
        reason: &str,
    ) {
        if let Some(set) = self.neighbors.get_mut(detail_from) {
            set.insert(detail_to.to_owned());
        }
        if let Some(set) = self.neighbors.get_mut(detail_to) {
            set.insert(detail_from.to_owned());
        }
        if is_directed_blocker {
            if let Some(set) = self.blockers.get_mut(detail_to) {
                set.insert(detail_from.to_owned());
            }
            if let Some(set) = self.dependents.get_mut(detail_from) {
                set.insert(detail_to.to_owned());
            }
        } else if let Some(set) = self.dependents.get_mut(detail_from) {
            set.insert(detail_to.to_owned());
        }
        self.directed_triggers
            .entry((graph_src.to_owned(), graph_dst.to_owned()))
            .or_default()
            .push(SoftEdgeTrigger {
                kind,
                when_option: when_option.to_owned(),
            });
        self.edge_details.push(SoftEdgeDetail {
            from: detail_from.to_owned(),
            to: detail_to.to_owned(),
            kind,
            when_option: when_option.to_owned(),
            reason: reason.to_owned(),
        });
    }
}

fn collect_soft_edges(manifest: &DecisionManifest) -> SoftEdgesCollected {
    let mut collected = SoftEdgesCollected::new(&manifest.decisions);

    for dep in &manifest.soft_deps {
        match dep {
            SoftDep::SoftRequires {
                from,
                when_option,
                to,
                reason,
                ..
            } => {
                collected.register(to, from, to, from, true, dep.kind(), when_option, reason);
            }
            SoftDep::SoftRequiresAny {
                from,
                when_option,
                targets,
                reason,
            } => {
                for target in targets {
                    collected.register(
                        &target.to,
                        from,
                        &target.to,
                        from,
                        true,
                        dep.kind(),
                        when_option,
                        reason,
                    );
                }
            }
            SoftDep::SoftSynergy {
                from,
                when_option,
                targets,
                reason,
                ..
            } => {
                for target in targets {
                    collected.register(
                        from,
                        &target.to,
                        from,
                        &target.to,
                        false,
                        dep.kind(),
                        when_option,
                        reason,
                    );
                }
            }
        }
    }

    collected
}

fn build_decision_reports(
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
    hard: &HardDagResult,
    soft: &SoftEdgesCollected,
) -> Vec<DecisionReport> {
    let mut reports: Vec<DecisionReport> = manifest
        .decisions
        .iter()
        .map(|dec| {
            let blockers = hard
                .blockers_of
                .get(&dec.id)
                .map(|s| s.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let soft_blockers = soft
                .blockers
                .get(&dec.id)
                .map(|s| s.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let dependents = hard
                .dependents_of
                .get(&dec.id)
                .map(|s| s.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let soft_dependents = soft
                .dependents
                .get(&dec.id)
                .map(|s| s.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let softs = soft
                .neighbors
                .get(&dec.id)
                .map(|s| s.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();

            let class = match (blockers.is_empty(), dependents.is_empty(), softs.is_empty()) {
                (true, true, true) => IndependenceClass::StrictlyIndependent,
                (true, true, false) => IndependenceClass::HardIndependentSoftCoupled,
                (true, false, _) => IndependenceClass::HardFoundational,
                (false, false, _) => IndependenceClass::HardIntermediate,
                (false, true, _) => IndependenceClass::HardDependent,
            };

            DecisionReport {
                id: dec.id.clone(),
                rfc: dec.rfc.clone(),
                label: dec.label.clone(),
                wave: hard.wave_of.get(&dec.id).copied().unwrap_or(0),
                class,
                hard_blockers: blockers,
                soft_blockers,
                hard_dependents: dependents,
                soft_dependents,
                soft_couplings: softs,
                options: dec.options.clone(),
                discouraged: dec.discouraged.clone(),
            }
        })
        .collect();

    reports.sort_by_key(|r| {
        let is_strict = usize::from(r.class != IndependenceClass::StrictlyIndependent);
        let leverage = r.hard_dependents.len() + r.soft_dependents.len() + r.soft_couplings.len();
        let decl_idx = validated
            .order_index
            .get(r.id.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        (
            is_strict,
            r.wave,
            r.hard_blockers.len(),
            r.soft_blockers.len(),
            usize::MAX - leverage,
            decl_idx,
        )
    });

    reports
}

fn compute_starting_decisions(
    reports: &[DecisionReport],
    validated: &ValidatedManifest<'_>,
) -> StartingDecisions {
    let free_starts: Vec<String> = reports
        .iter()
        .filter(|r| r.class == IndependenceClass::StrictlyIndependent)
        .map(|r| r.id.clone())
        .collect();

    let mut anchors: Vec<&DecisionReport> = reports
        .iter()
        .filter(|r| {
            r.class != IndependenceClass::StrictlyIndependent
                && r.wave == 0
                && r.hard_blockers.is_empty()
                && r.soft_blockers.is_empty()
        })
        .collect();
    anchors.sort_by_key(|r| {
        let leverage = r.hard_dependents.len() + r.soft_dependents.len();
        let decl_idx = validated
            .order_index
            .get(r.id.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        (usize::MAX - leverage, decl_idx)
    });
    let unblocked_anchors = anchors.into_iter().map(|r| r.id.clone()).collect();

    let mut ordered: Vec<&DecisionReport> = reports.iter().collect();
    ordered.sort_by_key(|r| {
        let is_strict = usize::from(r.class != IndependenceClass::StrictlyIndependent);
        let leverage = r.hard_dependents.len() + r.soft_dependents.len();
        let decl_idx = validated
            .order_index
            .get(r.id.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        (
            is_strict,
            r.hard_blockers.len(),
            r.soft_blockers.len(),
            r.wave,
            usize::MAX - leverage,
            decl_idx,
        )
    });
    let least_dependent_order = ordered.into_iter().map(|r| r.id.clone()).collect();

    StartingDecisions {
        free_starts,
        unblocked_anchors,
        least_dependent_order,
    }
}

fn extract_soft_clusters(
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
    soft_neighbors: &HashMap<String, BTreeSet<String>>,
    soft_edge_details: &[SoftEdgeDetail],
) -> Vec<SoftCluster> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut soft_clusters: Vec<SoftCluster> = Vec::new();

    for dec in &manifest.decisions {
        if visited.contains(&dec.id) || soft_neighbors.get(&dec.id).is_none_or(BTreeSet::is_empty) {
            continue;
        }

        let mut comp_set: HashSet<String> = HashSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        queue.push_back(dec.id.clone());
        visited.insert(dec.id.clone());

        while let Some(cur) = queue.pop_front() {
            comp_set.insert(cur.clone());
            if let Some(neighbors) = soft_neighbors.get(&cur) {
                for nxt in neighbors {
                    if visited.insert(nxt.clone()) {
                        queue.push_back(nxt.clone());
                    }
                }
            }
        }

        if comp_set.len() >= 2 {
            let mut comp_decisions: Vec<String> = comp_set.iter().cloned().collect();
            comp_decisions.sort_by_key(|id| {
                validated
                    .order_index
                    .get(id.as_str())
                    .copied()
                    .unwrap_or(usize::MAX)
            });

            let edges: Vec<SoftEdgeDetail> = soft_edge_details
                .iter()
                .filter(|e| comp_set.contains(&e.from) && comp_set.contains(&e.to))
                .cloned()
                .collect();

            soft_clusters.push(SoftCluster {
                cluster_id: soft_clusters.len() + 1,
                decisions: comp_decisions,
                edges,
            });
        }
    }

    soft_clusters
}
