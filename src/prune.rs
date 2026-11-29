//! Combination-space enumeration, Hard/Soft pruning, and core profile projection.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::dag::{HardDagResult, SoftLayerResult, ValidatedManifest};
use crate::error::DecisionDagError;
use crate::model::{
    ActiveWhen, AnalysisMetrics, AnalysisReport, DecisionManifest, IndependenceClass, SoftDep,
    SoftTarget,
};

/// Prunes the Cartesian option space through Hard, Soft-Coherent, and Recommended filters.
pub(crate) fn prune_combination_space(
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
    hard: &HardDagResult,
    soft: &SoftLayerResult,
    max_combinations: usize,
) -> Result<AnalysisReport, DecisionDagError> {
    let (raw_cartesian_count, normalized_assignments) =
        enumerate_normalized_assignments(manifest, validated, hard, max_combinations)?;

    let ordered_ids: Vec<&str> = manifest.decisions.iter().map(|d| d.id.as_str()).collect();
    let id_to_idx: HashMap<&str, usize> = ordered_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect();

    let mut hard_valid: Vec<&[Option<String>]> = Vec::new();
    let mut soft_coherent: Vec<&[Option<String>]> = Vec::new();
    let mut recommended_coherent: Vec<&[Option<String>]> = Vec::new();

    for row in &normalized_assignments {
        if !is_hard_valid(row, manifest, &id_to_idx) {
            continue;
        }
        hard_valid.push(row.as_slice());

        if !is_soft_coherent(row, manifest, &id_to_idx) {
            continue;
        }
        soft_coherent.push(row.as_slice());

        if is_recommended_coherent(row, manifest, validated, &id_to_idx) {
            recommended_coherent.push(row.as_slice());
        }
    }

    let strictly_independent_ids: Vec<String> = soft
        .decision_reports
        .iter()
        .filter(|d| d.class == IndependenceClass::StrictlyIndependent)
        .map(|d| d.id.clone())
        .collect();

    let core_decision_ids: Vec<String> = manifest
        .decisions
        .iter()
        .filter(|d| !strictly_independent_ids.contains(&d.id))
        .map(|d| d.id.clone())
        .collect();

    let strict_set: BTreeSet<&str> = strictly_independent_ids
        .iter()
        .map(String::as_str)
        .collect();
    let core_indices: Vec<(usize, &str)> = ordered_ids
        .iter()
        .enumerate()
        .filter(|(_, id)| !strict_set.contains(**id))
        .map(|(i, id)| (i, *id))
        .collect();

    let soft_coherent_core_profiles = project_core_profiles(&soft_coherent, &core_indices);
    let recommended_core_profiles = project_core_profiles(&recommended_coherent, &core_indices);

    let strictly_independent_soft_multiplier =
        compute_strict_multiplier(&soft_coherent, &strictly_independent_ids, &id_to_idx);
    let strictly_independent_recommended_multiplier =
        compute_strict_multiplier(&recommended_coherent, &strictly_independent_ids, &id_to_idx);

    let soft_coherent_assignments = to_assignment_maps(&soft_coherent, &ordered_ids);
    let recommended_coherent_assignments = to_assignment_maps(&recommended_coherent, &ordered_ids);

    let metrics = AnalysisMetrics {
        raw_cartesian_count,
        unique_normalized_count: normalized_assignments.len(),
        hard_valid_count: hard_valid.len(),
        soft_coherent_count: soft_coherent.len(),
        recommended_coherent_count: recommended_coherent.len(),
        soft_core_profile_count: soft_coherent_core_profiles.len(),
        recommended_core_profile_count: recommended_core_profiles.len(),
        strictly_independent_ids,
        core_decision_ids,
        strictly_independent_soft_multiplier,
        strictly_independent_recommended_multiplier,
    };

    Ok(AnalysisReport {
        title: manifest.title.clone(),
        metrics,
        waves: hard.waves.clone(),
        starting_decisions: soft.starting_decisions.clone(),
        decisions: soft.decision_reports.clone(),
        hard_graph_edges: hard.hard_graph_edges.clone(),
        soft_graph_edges: soft.soft_graph_edges.clone(),
        soft_clusters: soft.soft_clusters.clone(),
        soft_coherent_core_profiles,
        recommended_core_profiles,
        soft_coherent_assignments,
        recommended_coherent_assignments,
        ordered_ids: ordered_ids.into_iter().map(str::to_owned).collect(),
    })
}

type EnumeratedAssignments = (usize, Vec<Vec<Option<String>>>);

fn enumerate_normalized_assignments(
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
    hard: &HardDagResult,
    max_combinations: usize,
) -> Result<EnumeratedAssignments, DecisionDagError> {
    let mut raw_cartesian_count = 1usize;
    for dec in &manifest.decisions {
        raw_cartesian_count = raw_cartesian_count.saturating_mul(dec.options.len());
        if raw_cartesian_count > max_combinations {
            return Err(DecisionDagError::CombinationLimitExceeded {
                raw_count: raw_cartesian_count,
                max_combinations,
            });
        }
    }

    let ordered_ids: Vec<&str> = manifest.decisions.iter().map(|d| d.id.as_str()).collect();
    let option_lists: Vec<&[String]> = manifest
        .decisions
        .iter()
        .map(|d| d.options.as_slice())
        .collect();

    let mut seen: BTreeSet<Vec<Option<String>>> = BTreeSet::new();
    let mut normalized_assignments: Vec<Vec<Option<String>>> = Vec::new();
    let mut indices = vec![0usize; option_lists.len()];

    loop {
        let mut assignment = Vec::with_capacity(option_lists.len());
        for (i, opts) in option_lists.iter().enumerate() {
            assignment.push(opts[indices[i]].clone());
        }

        let normalized = normalize_assignment(&ordered_ids, &assignment, validated, hard);
        if seen.insert(normalized.clone()) {
            normalized_assignments.push(normalized);
        }

        let mut pos = option_lists.len();
        let mut advanced = false;
        while pos > 0 {
            pos -= 1;
            indices[pos] += 1;
            if indices[pos] < option_lists[pos].len() {
                advanced = true;
                break;
            }
            indices[pos] = 0;
        }
        if !advanced {
            break;
        }
    }

    Ok((raw_cartesian_count, normalized_assignments))
}

fn normalize_assignment(
    ordered_ids: &[&str],
    raw: &[String],
    validated: &ValidatedManifest<'_>,
    hard: &HardDagResult,
) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = raw.iter().cloned().map(Some).collect();
    let idx_of: HashMap<&str, usize> = ordered_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect();

    for wave in &hard.waves {
        for id in wave {
            let Some(&idx) = idx_of.get(id.as_str()) else {
                continue;
            };
            let Some(spec) = validated.by_id.get(id.as_str()) else {
                continue;
            };
            if let Some(ActiveWhen {
                decision,
                in_options,
            }) = &spec.active_when
                && let Some(&up_idx) = idx_of.get(decision.as_str())
            {
                let is_active = out[up_idx]
                    .as_ref()
                    .is_some_and(|up_val| in_options.iter().any(|opt| opt == up_val));
                if !is_active {
                    out[idx] = None;
                }
            }
        }
    }

    out
}

fn is_hard_valid(
    row: &[Option<String>],
    manifest: &DecisionManifest,
    id_to_idx: &HashMap<&str, usize>,
) -> bool {
    for dep in &manifest.hard_deps {
        let Some(&from_idx) = id_to_idx.get(dep.from.as_str()) else {
            return false;
        };
        let Some(&to_idx) = id_to_idx.get(dep.to.as_str()) else {
            return false;
        };
        let Some(from_val) = row[from_idx].as_deref() else {
            continue;
        };
        let triggered = dep.when_option.as_deref().is_none_or(|opt| opt == from_val);
        if !triggered {
            continue;
        }
        let Some(to_val) = row[to_idx].as_deref() else {
            return false;
        };
        if let Some(allowed) = &dep.requires_any_of
            && !allowed.iter().any(|opt| opt == to_val)
        {
            return false;
        }
    }
    true
}

fn target_satisfied(
    row: &[Option<String>],
    target: &SoftTarget,
    id_to_idx: &HashMap<&str, usize>,
) -> bool {
    let Some(&to_idx) = id_to_idx.get(target.to.as_str()) else {
        return false;
    };
    row[to_idx]
        .as_deref()
        .is_some_and(|val| target.prefers_any_of.iter().any(|opt| opt == val))
}

fn is_soft_coherent(
    row: &[Option<String>],
    manifest: &DecisionManifest,
    id_to_idx: &HashMap<&str, usize>,
) -> bool {
    for dep in &manifest.soft_deps {
        match dep {
            SoftDep::SoftRequires {
                from,
                when_option,
                to,
                prefers_any_of,
                ..
            } => {
                if row[id_to_idx[from.as_str()]].as_deref() == Some(when_option.as_str()) {
                    let satisfied = row[id_to_idx[to.as_str()]]
                        .as_deref()
                        .is_some_and(|to_val| prefers_any_of.iter().any(|opt| opt == to_val));
                    if !satisfied {
                        return false;
                    }
                }
            }
            SoftDep::SoftRequiresAny {
                from,
                when_option,
                targets,
                ..
            } => {
                if row[id_to_idx[from.as_str()]].as_deref() == Some(when_option.as_str())
                    && !targets.iter().any(|t| target_satisfied(row, t, id_to_idx))
                {
                    return false;
                }
            }
            SoftDep::SoftSynergy { .. } => {}
        }
    }
    true
}

fn is_recommended_coherent(
    row: &[Option<String>],
    manifest: &DecisionManifest,
    validated: &ValidatedManifest<'_>,
    id_to_idx: &HashMap<&str, usize>,
) -> bool {
    for (idx, dec) in manifest.decisions.iter().enumerate() {
        let Some(val) = row[idx].as_deref() else {
            continue;
        };
        if let Some(disc) = validated.discouraged_by_id.get(dec.id.as_str())
            && disc.contains(val)
        {
            return false;
        }
    }

    for dep in &manifest.soft_deps {
        if let SoftDep::SoftSynergy {
            from,
            when_option,
            targets,
            require_all,
            ..
        } = dep
        {
            if row[id_to_idx[from.as_str()]].as_deref() != Some(when_option.as_str()) {
                continue;
            }
            let satisfied = if *require_all {
                targets.iter().all(|t| target_satisfied(row, t, id_to_idx))
            } else {
                targets.iter().any(|t| target_satisfied(row, t, id_to_idx))
            };
            if !satisfied {
                return false;
            }
        }
    }

    true
}

fn project_core_profiles(
    rows: &[&[Option<String>]],
    core_indices: &[(usize, &str)],
) -> Vec<BTreeMap<String, Option<String>>> {
    let mut seen: BTreeSet<Vec<Option<String>>> = BTreeSet::new();
    let mut profiles = Vec::new();

    for row in rows {
        let key: Vec<Option<String>> = core_indices.iter().map(|(i, _)| row[*i].clone()).collect();
        if seen.insert(key) {
            let mut map = BTreeMap::new();
            for (i, id) in core_indices {
                map.insert((*id).to_owned(), row[*i].clone());
            }
            profiles.push(map);
        }
    }

    profiles
}

fn compute_strict_multiplier(
    rows: &[&[Option<String>]],
    strict_ids: &[String],
    id_to_idx: &HashMap<&str, usize>,
) -> usize {
    if strict_ids.is_empty() || rows.is_empty() {
        return 1;
    }
    let mut mult = 1usize;
    for id in strict_ids {
        let Some(&idx) = id_to_idx.get(id.as_str()) else {
            continue;
        };
        let distinct: BTreeSet<Option<&str>> = rows.iter().map(|r| r[idx].as_deref()).collect();
        mult = mult.saturating_mul(distinct.len().max(1));
    }
    mult
}

fn to_assignment_maps(
    rows: &[&[Option<String>]],
    ordered_ids: &[&str],
) -> Vec<BTreeMap<String, Option<String>>> {
    rows.iter()
        .map(|row| {
            ordered_ids
                .iter()
                .enumerate()
                .map(|(i, &id)| (id.to_owned(), row[i].clone()))
                .collect()
        })
        .collect()
}
