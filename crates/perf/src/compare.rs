//! Compare two benchmark summaries and flag regressions.
//!
//! Summaries are matched by dataset id and worker-thread count. A dataset counts
//! as regressed when its median wall time is more than `max_regress_pct` slower
//! than the baseline. Wall time is the gate; entries per second and peak working
//! set are reported beside it. Comparing a warm-cache summary against a
//! cold-cache one, or two different dataset shapes, is refused as a problem
//! rather than reported as a speed change.

use std::collections::HashSet;

use serde::Serialize;

use crate::summary::DatasetSummary;

/// Default wall-time regression threshold, in percent of the baseline median.
pub const DEFAULT_MAX_REGRESS_PCT: f64 = 10.0;

/// Change from `base` to `current` as a percentage of `base`. 0 when `base` is not positive.
pub fn change_pct(base: f64, current: f64) -> f64 {
    if base > 0.0 {
        (current - base) / base * 100.0
    } else {
        0.0
    }
}

/// Per-dataset comparison of one baseline summary against one current summary.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DatasetDelta {
    pub dataset: String,
    pub threads: Option<usize>,
    pub base_wall_ms_median: f64,
    pub current_wall_ms_median: f64,
    /// Positive means slower than the baseline.
    pub wall_ms_change_pct: f64,
    pub base_entries_per_sec_median: f64,
    pub current_entries_per_sec_median: f64,
    /// Positive means faster than the baseline.
    pub entries_per_sec_change_pct: f64,
    pub base_peak_working_set_bytes_median: u64,
    pub current_peak_working_set_bytes_median: u64,
    pub peak_working_set_change_pct: f64,
    /// Median wall time is more than the threshold slower than the baseline.
    pub regressed: bool,
    /// Reasons the two samples are not comparable, or failed the manifest check.
    pub problems: Vec<String>,
}

/// Result of comparing a baseline summary with a current summary.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CompareReport {
    pub max_regress_pct: f64,
    pub compared: usize,
    pub datasets: Vec<DatasetDelta>,
    pub missing_in_current: Vec<String>,
    pub missing_in_base: Vec<String>,
    pub ok: bool,
}

fn label(dataset: &str, threads: Option<usize>) -> String {
    match threads {
        Some(t) => format!("{dataset}@t{t}"),
        None => dataset.to_owned(),
    }
}

fn delta(base: &DatasetSummary, current: &DatasetSummary, max_regress_pct: f64) -> DatasetDelta {
    let wall_pct = change_pct(base.wall_ms_median, current.wall_ms_median);
    let rate_pct = change_pct(base.entries_per_sec_median, current.entries_per_sec_median);
    let peak_pct = change_pct(
        base.peak_working_set_bytes_median as f64,
        current.peak_working_set_bytes_median as f64,
    );
    let mut problems = Vec::new();
    if base.expected_tree_nodes != current.expected_tree_nodes {
        problems.push(format!(
            "expected tree nodes differ: base {:?}, current {:?}",
            base.expected_tree_nodes, current.expected_tree_nodes
        ));
    }
    if current.all_nodes_match_manifest == Some(false) {
        problems.push("current node count differs from the dataset manifest".to_owned());
    }
    if base.samples == 0 || current.samples == 0 {
        problems.push("a summary has no samples".to_owned());
    }
    if base.cache_labels != current.cache_labels {
        problems.push(format!(
            "cache labels differ: base {:?}, current {:?}",
            base.cache_labels, current.cache_labels
        ));
    }
    DatasetDelta {
        dataset: base.dataset.clone(),
        threads: current.threads.or(base.threads),
        base_wall_ms_median: base.wall_ms_median,
        current_wall_ms_median: current.wall_ms_median,
        wall_ms_change_pct: wall_pct,
        base_entries_per_sec_median: base.entries_per_sec_median,
        current_entries_per_sec_median: current.entries_per_sec_median,
        entries_per_sec_change_pct: rate_pct,
        base_peak_working_set_bytes_median: base.peak_working_set_bytes_median,
        current_peak_working_set_bytes_median: current.peak_working_set_bytes_median,
        peak_working_set_change_pct: peak_pct,
        regressed: wall_pct > max_regress_pct,
        problems,
    }
}

/// Compares every baseline summary with its current counterpart.
///
/// A current entry matches when it has the same dataset id and thread count. A
/// summary written before `threads` was recorded (so `threads` is `None`) matches
/// the single entry for that dataset on the other side.
pub fn compare(
    base: &[DatasetSummary],
    current: &[DatasetSummary],
    max_regress_pct: f64,
) -> CompareReport {
    let mut matched_current: HashSet<usize> = HashSet::new();
    let mut datasets = Vec::new();
    let mut missing_in_current = Vec::new();
    for b in base {
        let candidates: Vec<(usize, &DatasetSummary)> = current
            .iter()
            .enumerate()
            .filter(|(_, c)| c.dataset == b.dataset)
            .collect();
        let found = candidates
            .iter()
            .find(|(_, c)| c.threads == b.threads)
            .or_else(|| {
                if candidates.len() == 1
                    && (b.threads.is_none() || candidates[0].1.threads.is_none())
                {
                    Some(&candidates[0])
                } else {
                    None
                }
            });
        let Some((idx, c)) = found else {
            missing_in_current.push(label(&b.dataset, b.threads));
            continue;
        };
        matched_current.insert(*idx);
        datasets.push(delta(b, c, max_regress_pct));
    }
    let mut missing_in_base: Vec<String> = current
        .iter()
        .enumerate()
        .filter(|(idx, _)| !matched_current.contains(idx))
        .map(|(_, c)| label(&c.dataset, c.threads))
        .collect();
    missing_in_base.sort();
    let ok = missing_in_current.is_empty()
        && missing_in_base.is_empty()
        && datasets
            .iter()
            .all(|d| d.problems.is_empty() && !d.regressed);
    CompareReport {
        max_regress_pct,
        compared: datasets.len(),
        datasets,
        missing_in_current,
        missing_in_base,
        ok,
    }
}
