//! Scan comparison in the app: the snapshot list for the scanned folder, saving the current scan
//! as a snapshot, and running the diff and the growth trend on the background executor. Snapshots
//! live in the per-user data folder; nothing here writes to a scanned drive.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui_kit::*;
use timberstat_core::scan_snapshots;
use timberstat_scan_history::{Scan, ScanMethod, ScanProvenance, ScanStore};

use super::{Phase, Shell};
use crate::compare_model::{self, Outcome, SnapshotRow};

/// State of the scan-comparison widget. `task` is kept here because dropping a gpui task
/// cancels it.
#[derive(Default)]
pub struct CompareUi {
    /// Readable snapshots of the scanned folder, newest first.
    pub(super) snapshots: Vec<SnapshotRow>,
    /// Snapshot files in the folder that could not be read.
    pub(super) unreadable: usize,
    /// The snapshot used as the older side of the diff.
    pub(super) before: Option<String>,
    /// The snapshot used as the newer side of the diff.
    pub(super) after: Option<String>,
    pub(super) outcome: Option<Arc<Outcome>>,
    pub(super) error: Option<String>,
    /// What runs in the background now, e.g. "Saving snapshot".
    pub(super) busy: Option<&'static str>,
    /// The folder the snapshot list was last loaded for. A new folder reloads the list.
    pub(super) loaded_root: Option<PathBuf>,
    /// Identifies the newest comparison. A result from an older one is dropped.
    generation: u64,
    task: Option<Task<()>>,
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(0))
}

impl Shell {
    /// Loads the snapshot list when the scanned folder changes. Runs every frame, so it only
    /// starts a load when the folder differs from the one the list was loaded for.
    pub(super) fn ensure_compare_loaded(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.scan_root.clone() else {
            return;
        };
        if self.compare.busy.is_some()
            || self.compare.loaded_root.as_deref() == Some(root.as_path())
        {
            return;
        }
        self.compare.loaded_root = Some(root.clone());
        self.compare.outcome = None;
        self.compare.before = None;
        self.compare.after = None;
        let Some(dir) = scan_snapshots::snapshot_dir() else {
            self.compare.error =
                Some("No per-user data folder, so snapshots cannot be kept.".into());
            return;
        };
        self.compare.busy = Some("Loading snapshots");
        let job = cx.background_executor().spawn(async move {
            // A folder that was never created means no snapshots yet, not an error.
            if !dir.exists() {
                return Ok((Vec::new(), 0));
            }
            let summaries = ScanStore::new(&dir)
                .list()
                .map_err(|error| error.to_string())?;
            Ok(compare_model::snapshots_for_root(summaries, &root))
        });
        self.compare.task = Some(cx.spawn(async move |this, cx| {
            let loaded: Result<(Vec<SnapshotRow>, usize), String> = job.await;
            let _ = this.update(cx, |shell, cx| {
                shell.compare.busy = None;
                match loaded {
                    Ok((rows, unreadable)) => {
                        shell.compare.snapshots = rows;
                        shell.compare.unreadable = unreadable;
                        shell.compare.error = None;
                        shell.pick_default_snapshots(cx);
                    }
                    Err(message) => {
                        shell.compare.snapshots.clear();
                        shell.compare.error =
                            Some(format!("Could not read saved scans: {message}"));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Chooses the newest snapshot as the newer side and the one before it as the older side,
    /// keeping a choice that still exists. Then runs the comparison.
    fn pick_default_snapshots(&mut self, cx: &mut Context<Self>) {
        let ids = compare_model::ids(&self.compare.snapshots);
        let still_there = |id: &Option<String>| id.as_ref().is_some_and(|id| ids.contains(id));
        if !still_there(&self.compare.after) {
            self.compare.after = ids.first().cloned();
        }
        if !still_there(&self.compare.before) {
            self.compare.before = ids.get(1).cloned();
        }
        if self.compare.before == self.compare.after {
            self.compare.before = None;
        }
        self.run_compare(cx);
    }

    /// Sets the older side of the diff, then compares.
    pub(super) fn pick_before(&mut self, id: String, cx: &mut Context<Self>) {
        if self.compare.busy.is_none() {
            self.compare.before = Some(id);
            self.run_compare(cx);
        }
    }

    /// Sets the newer side of the diff, then compares.
    pub(super) fn pick_after(&mut self, id: String, cx: &mut Context<Self>) {
        if self.compare.busy.is_none() {
            self.compare.after = Some(id);
            self.run_compare(cx);
        }
    }

    /// Diffs the two picked snapshots and builds the growth trend from every snapshot of the
    /// folder. Both run off the UI thread; a result from an older pick is dropped.
    pub(super) fn run_compare(&mut self, cx: &mut Context<Self>) {
        self.compare.outcome = None;
        self.compare.error = None;
        let (Some(before_id), Some(after_id)) =
            (self.compare.before.clone(), self.compare.after.clone())
        else {
            cx.notify();
            return;
        };
        if before_id == after_id {
            self.compare.error = Some("Pick two different snapshots to compare.".into());
            cx.notify();
            return;
        }
        let Some(dir) = scan_snapshots::snapshot_dir() else {
            return;
        };
        let ids = compare_model::ids(&self.compare.snapshots);
        self.compare.generation += 1;
        let generation = self.compare.generation;
        self.compare.busy = Some("Comparing scans");
        let job = cx.background_executor().spawn(async move {
            let store = ScanStore::new(&dir);
            let before = store.load(&before_id).map_err(|error| error.to_string())?;
            let after = store.load(&after_id).map_err(|error| error.to_string())?;
            let mut history: Vec<Scan> = ids.iter().filter_map(|id| store.load(id).ok()).collect();
            history.sort_by_key(|scan| scan.provenance.timestamp_unix_secs);
            compare_model::run(&before, &after, &history)
        });
        self.compare.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                if shell.compare.generation != generation {
                    return;
                }
                shell.compare.busy = None;
                match result {
                    Ok(outcome) => shell.compare.outcome = Some(Arc::new(outcome)),
                    Err(message) => {
                        shell.compare.error = Some(format!("Could not compare: {message}"))
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Saves the scanned tree as a new snapshot in the per-user data folder. The list then
    /// reloads and selects the new snapshot as the newer side.
    pub(super) fn save_snapshot(&mut self, cx: &mut Context<Self>) {
        if self.compare.busy.is_some() {
            return;
        }
        let (Some(files), Some(root)) = (self.tree.clone(), self.scan_root.clone()) else {
            return;
        };
        let Some(dir) = scan_snapshots::snapshot_dir() else {
            self.compare.error =
                Some("No per-user data folder, so snapshots cannot be kept.".into());
            cx.notify();
            return;
        };
        let method = match &self.phase {
            Phase::FastDone(_) => ScanMethod::NtfsMft,
            Phase::Walked(summary) if summary.method == "file table (MFT)" => ScanMethod::NtfsMft,
            _ => ScanMethod::GenericTraversal,
        };
        self.compare.error = None;
        self.compare.busy = Some("Saving snapshot");
        let timestamp = unix_now();
        let job = cx.background_executor().spawn(async move {
            std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
            let provenance = ScanProvenance {
                method,
                timestamp_unix_secs: timestamp,
                root,
            };
            let scan = Scan::from_tree(provenance, &files).map_err(|error| error.to_string())?;
            ScanStore::new(&dir)
                .save(&scan)
                .map(|_| ())
                .map_err(|error| error.to_string())
        });
        self.compare.task = Some(cx.spawn(async move |this, cx| {
            let result: Result<(), String> = job.await;
            let _ = this.update(cx, |shell, cx| {
                shell.compare.busy = None;
                match result {
                    // Clearing the loaded folder makes the next frame reload the list.
                    Ok(()) => shell.compare.loaded_root = None,
                    Err(message) => {
                        shell.compare.error = Some(format!("Could not save snapshot: {message}"));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
