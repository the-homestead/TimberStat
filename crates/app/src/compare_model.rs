//! Scan comparison as plain data: the snapshot list, ranked changes, folder growth, the trend
//! rows and signed formatting. Calls the same `compare` and `growth_trend` the CLI calls. No
//! GPUI types here, so the logic is testable without a window.

use std::path::Path;

use timberstat_scan_comparison::{
    ChangeCategory, DirectoryDelta, EntryChange, GrowthTrend, ScanComparison, compare, growth_trend,
};
use timberstat_scan_history::{Scan, ScanSummary};

use crate::scan::format_bytes;

/// Changed entries listed before the rest are counted only.
pub const CHANGES_SHOWN: usize = 200;
/// Folders listed in the growth table.
pub const FOLDERS_SHOWN: usize = 10;

/// One saved snapshot of the scanned folder, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRow {
    pub id: String,
    pub timestamp_unix_secs: i64,
    pub label: String,
}

/// Keeps the readable snapshots of `root`, newest first. Unreadable files and snapshots of other
/// folders are left out; the second value counts the unreadable ones so the list can say so.
pub fn snapshots_for_root(summaries: Vec<ScanSummary>, root: &Path) -> (Vec<SnapshotRow>, usize) {
    let mut unreadable = 0;
    let mut rows: Vec<SnapshotRow> = summaries
        .into_iter()
        .filter_map(|summary| {
            if summary.error.is_some() {
                unreadable += 1;
                return None;
            }
            if summary.provenance.root.as_path() != root {
                return None;
            }
            let timestamp = summary.provenance.timestamp_unix_secs;
            Some(SnapshotRow {
                label: timestamp_label(timestamp),
                timestamp_unix_secs: timestamp,
                id: summary.id,
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        b.timestamp_unix_secs
            .cmp(&a.timestamp_unix_secs)
            .then_with(|| a.id.cmp(&b.id))
    });
    (rows, unreadable)
}

/// Counts of each change kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeCounts {
    pub new: usize,
    pub deleted: usize,
    pub modified: usize,
}

pub fn change_counts(comparison: &ScanComparison) -> ChangeCounts {
    ChangeCounts {
        new: comparison.new_entries().count(),
        deleted: comparison.deleted_entries().count(),
        modified: comparison.modified_entries().count(),
    }
}

pub fn category_label(category: ChangeCategory) -> &'static str {
    match category {
        ChangeCategory::New => "New",
        ChangeCategory::Deleted => "Deleted",
        ChangeCategory::Modified => "Modified",
    }
}

/// Changed entries, largest absolute change in their own logical size first. Ties sort by path.
pub fn ranked_changes(comparison: &ScanComparison) -> Vec<&EntryChange> {
    let mut changes: Vec<&EntryChange> = comparison.changes.iter().collect();
    changes.sort_by(|a, b| {
        b.logical_delta()
            .unsigned_abs()
            .cmp(&a.logical_delta().unsigned_abs())
            .then_with(|| a.path.cmp(&b.path))
    });
    changes
}

/// Folders whose subtree size changed, largest absolute change first. Unchanged folders drop out.
pub fn ranked_folders(comparison: &ScanComparison) -> Vec<&DirectoryDelta> {
    let mut folders: Vec<&DirectoryDelta> = comparison
        .directories
        .iter()
        .filter(|folder| folder.delta.logical != 0)
        .collect();
    folders.sort_by(|a, b| {
        b.delta
            .logical
            .unsigned_abs()
            .cmp(&a.delta.logical.unsigned_abs())
            .then_with(|| a.path.cmp(&b.path))
    });
    folders
}

/// Bar length for `value` against the largest magnitude `max`, between 0 and 1.
pub fn bar_fraction(value: i128, max: i128) -> f32 {
    if max <= 0 {
        return 0.0;
    }
    (value.unsigned_abs() as f64 / max as f64).clamp(0.0, 1.0) as f32
}

/// Signed byte change with a sign and binary units, e.g. `+1.5 GiB`, `-512 B`, `0 B`.
pub fn signed_bytes(delta: i128) -> String {
    if delta == 0 {
        return format_bytes(0);
    }
    let sign = if delta > 0 { "+" } else { "-" };
    let magnitude = u64::try_from(delta.unsigned_abs()).unwrap_or(u64::MAX);
    format!("{sign}{}", format_bytes(magnitude))
}

/// Logical bytes as `u64` for display; a total beyond `u64::MAX` saturates.
pub fn bytes_u64(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// A snapshot timestamp in UTC, e.g. `2026-11-27 15:59 UTC`.
pub fn timestamp_label(unix_secs: i64) -> String {
    let (year, month, day) = civil_from_days(unix_secs.div_euclid(86_400));
    let seconds_of_day = unix_secs.rem_euclid(86_400);
    let (hour, minute) = (seconds_of_day / 3600, (seconds_of_day % 3600) / 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

/// Proleptic Gregorian date for a count of days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// One row of the growth trend: a snapshot, its root total, and the change since the one before.
#[derive(Debug, Clone, PartialEq)]
pub struct TrendRow {
    pub label: String,
    pub total: String,
    /// `None` for the first snapshot, which has nothing before it.
    pub since_previous: Option<String>,
    /// Bar height against the largest total, between 0 and 1.
    pub fraction: f32,
}

pub fn trend_rows(trend: &GrowthTrend) -> Vec<TrendRow> {
    let largest = trend
        .snapshots
        .iter()
        .map(|snapshot| bytes_u64(snapshot.total.logical))
        .max()
        .unwrap_or(0);
    trend
        .snapshots
        .iter()
        .enumerate()
        .map(|(index, snapshot)| {
            let total = bytes_u64(snapshot.total.logical);
            TrendRow {
                label: timestamp_label(snapshot.timestamp_unix_secs),
                total: format_bytes(total),
                since_previous: index
                    .checked_sub(1)
                    .and_then(|previous| trend.intervals.get(previous))
                    .map(|interval| signed_bytes(interval.delta.logical)),
                fraction: if largest == 0 {
                    0.0
                } else {
                    (total as f64 / largest as f64) as f32
                },
            }
        })
        .collect()
}

/// Everything the view shows for one pair of snapshots.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub comparison: ScanComparison,
    pub trend: Result<GrowthTrend, String>,
}

/// Diffs `before` against `after`, and builds the trend over `history` (oldest first). The trend
/// needs at least three snapshots; with fewer, `trend` carries the reason and the diff still shows.
pub fn run(before: &Scan, after: &Scan, history: &[Scan]) -> Result<Outcome, String> {
    let comparison = compare(before, after).map_err(|error| error.to_string())?;
    let refs: Vec<&Scan> = history.iter().collect();
    let trend = growth_trend(&refs).map_err(|error| error.to_string());
    Ok(Outcome { comparison, trend })
}

/// Snapshot ids, newest first, in the order the list shows them.
pub fn ids(rows: &[SnapshotRow]) -> Vec<String> {
    rows.iter().map(|row| row.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn civil_dates_match_known_timestamps() {
        assert_eq!(timestamp_label(0), "1970-01-01 00:00 UTC");
        // 2001-09-09 01:46:40 UTC is the well-known 1e9 epoch second.
        assert_eq!(timestamp_label(1_000_000_000), "2001-09-09 01:46 UTC");
        // Leap day in 2000 (divisible by 400).
        assert_eq!(timestamp_label(951_782_400), "2000-02-29 00:00 UTC");
        // Before the epoch.
        assert_eq!(timestamp_label(-1), "1969-12-31 23:59 UTC");
    }

    #[test]
    fn signed_bytes_carry_a_sign_and_zero_is_plain() {
        assert_eq!(signed_bytes(0), "0 B");
        assert_eq!(signed_bytes(1536), "+1.5 KiB");
        assert_eq!(signed_bytes(-(1 << 20)), "-1.0 MiB");
    }

    #[test]
    fn bar_fraction_is_relative_and_clamped() {
        assert_eq!(bar_fraction(50, 100), 0.5);
        assert_eq!(bar_fraction(-100, 100), 1.0);
        assert_eq!(bar_fraction(5, 0), 0.0);
        assert_eq!(bar_fraction(500, 100), 1.0);
    }

    #[test]
    fn snapshots_keep_only_readable_scans_of_the_root_newest_first() {
        use timberstat_scan_history::{ScanMethod, ScanProvenance};

        let summary = |id: &str, root: &str, secs: i64, error: Option<&str>| ScanSummary {
            id: id.to_string(),
            provenance: ScanProvenance {
                method: ScanMethod::GenericTraversal,
                timestamp_unix_secs: secs,
                root: PathBuf::from(root),
            },
            schema_version: 1,
            error: error.map(str::to_string),
        };
        let summaries = vec![
            summary("old", "C:/data", 100, None),
            summary("new", "C:/data", 300, None),
            summary("other", "D:/elsewhere", 200, None),
            summary("broken", "C:/data", 250, Some("checksum mismatch")),
        ];
        let (rows, unreadable) = snapshots_for_root(summaries, Path::new("C:/data"));
        assert_eq!(unreadable, 1);
        assert_eq!(ids(&rows), vec!["new".to_string(), "old".to_string()]);
        assert_eq!(rows[0].label, timestamp_label(300));
    }

    #[test]
    fn ranked_changes_put_the_biggest_movers_first() {
        use timberstat_scan_comparison::ModificationReasons;

        let change = |path: &str, logical_delta: u64| EntryChange {
            path: PathBuf::from(path),
            category: ChangeCategory::New,
            before: None,
            after: Some(timberstat_scan_comparison::EntrySnapshot {
                kind: timberstat_filesystem::EntryKind::File,
                logical_size: logical_delta,
                physical_size: Some(logical_delta),
                modified_unix_secs: None,
                identity: None,
                hardlink_duplicate: false,
            }),
            reasons: ModificationReasons::default(),
        };
        let comparison = ScanComparison {
            root: PathBuf::from("C:/data"),
            before_timestamp_unix_secs: 1,
            after_timestamp_unix_secs: 2,
            changes: vec![change("a", 10), change("b", 900), change("c", 900)],
            directories: Vec::new(),
            total: zero_delta(),
        };
        let order: Vec<&Path> = ranked_changes(&comparison)
            .iter()
            .map(|change| change.path.as_path())
            .collect();
        assert_eq!(order, vec![Path::new("b"), Path::new("c"), Path::new("a")]);
        assert_eq!(change_counts(&comparison).new, 3);
    }

    /// A scan with one file of `bytes` bytes under the root `C:/data`.
    fn scan_with_file(timestamp: i64, bytes: u64) -> Scan {
        use std::ffi::OsString;
        use timberstat_filesystem::EntryKind;
        use timberstat_scan_history::{ScanEntry, ScanMethod, ScanProvenance};

        let root = ScanEntry {
            parent: None,
            name: OsString::from("data"),
            kind: EntryKind::Directory,
            logical_size: 0,
            physical_size: Some(0),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            modified_unix_secs: Some(1),
            readonly: false,
            windows_attributes: None,
        };
        let file = ScanEntry {
            parent: Some(0),
            name: OsString::from("a.bin"),
            kind: EntryKind::File,
            logical_size: bytes,
            physical_size: Some(bytes),
            modified_unix_secs: Some(1),
            ..root.clone()
        };
        Scan::new(
            ScanProvenance {
                method: ScanMethod::GenericTraversal,
                timestamp_unix_secs: timestamp,
                root: PathBuf::from("C:/data"),
            },
            vec![root, file],
        )
    }

    #[test]
    fn run_diffs_two_snapshots_and_trends_across_the_history() {
        let first = scan_with_file(100, 300);
        let second = scan_with_file(200, 500);
        let third = scan_with_file(300, 500);
        let history = [first.clone(), second, third.clone()];

        let outcome = run(&first, &third, &history).expect("compare two scans of one root");
        let counts = change_counts(&outcome.comparison);
        assert_eq!(counts.modified, 1);
        assert_eq!((counts.new, counts.deleted), (0, 0));
        assert_eq!(signed_bytes(outcome.comparison.total.logical), "+200 B");

        let trend = outcome.trend.expect("three snapshots make a trend");
        let rows = trend_rows(&trend);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].since_previous, None);
        assert_eq!(rows[1].since_previous.as_deref(), Some("+200 B"));
        assert_eq!(rows[2].since_previous.as_deref(), Some("0 B"));
        assert_eq!(rows[2].fraction, 1.0);

        let short = run(&first, &third, &history[..2]).expect("the diff still runs");
        assert!(
            short.trend.is_err(),
            "two snapshots are too few for a trend"
        );
    }

    fn zero_delta() -> timberstat_scan_comparison::SizeDelta {
        let totals = timberstat_scan_comparison::SizeTotals::default();
        timberstat_scan_comparison::SizeDelta {
            before: totals,
            after: totals,
            logical: 0,
            physical: Some(0),
        }
    }
}
