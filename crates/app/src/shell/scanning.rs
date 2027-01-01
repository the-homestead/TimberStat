//! Scan lifecycle actions, kept out of the main shell state module.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use timberstat_core::{
    config,
    free_space::DriveSplit,
    relayout::{self, RelayoutMode},
    tween::TWEEN_DURATION,
};
use timberstat_engine::{ScanKind, ScanModeChoice};
use timberstat_filesystem::FileTree;

use gpui_kit::*;
use timberstat_scanner::{Cadence, ScanProgress};

use super::{
    MenuTarget, PROGRESS_REFRESH, Phase, Shell,
    live::{self, SnapshotSlot, TWEEN_FRAME},
};
use crate::{history, platform, scan::summarize};

use timberstat_engine::fast;

/// How often the walk's snapshot slot is checked. Short, so a snapshot shows within one poll.
const SNAPSHOT_POLL: Duration = Duration::from_millis(50);

/// The drive letter of a path, uppercase. `?` when there is none.
pub(super) fn drive_letter(drive: &Path) -> char {
    timberstat_engine::drive_letter(drive).unwrap_or('?')
}

impl Shell {
    pub fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Checking { .. }
                | Phase::Walking { .. }
                | Phase::Elevated { .. }
                | Phase::Busy { .. }
        ) || self.delete.blocks_changes()
            || self.tools.is_open()
            || !self.transfer.is_closed()
            || !self.rename.is_closed()
            || self.history.working
    }

    /// Scans a drive. Its mode is the drive's override, or `Auto`. The disk check runs once per
    /// drive per session, off the UI thread, and the engine decides the mode from its answer.
    pub fn choose_volume(&mut self, drive: PathBuf, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let letter = drive_letter(&drive);
        let choice = self.drive_mode(letter);
        match self.hdd_cache.get(&letter).copied() {
            Some(hdd) => {
                let kind = timberstat_engine::plan(&drive, choice, Some(hdd));
                self.begin_scan(drive, kind, cx);
            }
            None if choice == ScanModeChoice::Auto && platform::FAST_NTFS_AVAILABLE => {
                self.detect_then_scan(drive, letter, choice, cx);
            }
            None => {
                let kind = timberstat_engine::plan(&drive, choice, Some(false));
                self.begin_scan(drive, kind, cx);
            }
        }
    }

    /// The mode a drive is set to. Drives without an override use `Auto`.
    pub fn drive_mode(&self, letter: char) -> ScanModeChoice {
        timberstat_engine::choice_for(&self.drive_modes, letter)
    }

    /// Sets a drive's mode and saves it to config.json. The change applies to the next scan.
    pub fn set_drive_mode(&mut self, letter: char, choice: ScanModeChoice, cx: &mut Context<Self>) {
        self.drive_modes
            .insert(letter.to_ascii_uppercase().to_string(), choice);
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_drive_mode(&path, letter, choice) {
                    tracing::error!(%error, "drive mode changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "drive mode changed but no config path is available");
            }
        }
        cx.notify();
    }

    /// Probes the disk in the background, remembers the answer for the session, then scans.
    fn detect_then_scan(
        &mut self,
        drive: PathBuf,
        letter: char,
        choice: ScanModeChoice,
        cx: &mut Context<Self>,
    ) {
        let probe = drive.clone();
        let detect = cx
            .background_executor()
            .spawn(async move { timberstat_engine::probe::is_spinning_hdd(&probe) });
        self.phase = Phase::Checking {
            drive: drive.clone(),
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let hdd = detect.await;
            let _ = this.update(cx, |shell, cx| {
                shell.hdd_cache.insert(letter, hdd);
                // The check is over. Clear its phase first: the scan start refuses to run while
                // the app is busy, and a `Checking` phase counts as busy.
                shell.phase = Phase::Idle;
                let kind = timberstat_engine::plan(&drive, choice, Some(hdd));
                shell.begin_scan(drive, kind, cx);
            });
        })
        .detach();
    }

    fn begin_scan(&mut self, drive: PathBuf, kind: ScanKind, cx: &mut Context<Self>) {
        self.history.notice = None;
        self.fast_mode = kind == ScanKind::Fast;
        match kind {
            ScanKind::Fast => self.start_fast(drive, cx),
            ScanKind::Walk => self.start_walk(drive, cx),
        }
    }

    pub(super) fn start_walk(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let entries = Arc::new(AtomicU64::new(0));
        let cancel = timberstat_scanner::CancelToken::new();
        let options = self.scan_options();
        self.clear_tree();
        self.remember_location(&root);
        self.phase = Phase::Walking {
            root: root.clone(),
            entries: entries.clone(),
            cancel: cancel.clone(),
            pause: options.pause.clone(),
        };

        let started = Instant::now();
        let scan_root = root.clone();
        let cadence = match self.relayout {
            RelayoutMode::PerSnapshot => Some(Cadence::Interval(relayout::SNAPSHOT_INTERVAL)),
            RelayoutMode::PerFolder => Some(Cadence::OnFolder {
                min_gap: relayout::FOLDER_MIN_GAP,
            }),
            RelayoutMode::Off => None,
        };
        // Off: no snapshot slot, so the walk never copies its tree and no tween loop runs.
        let slot: Option<SnapshotSlot> = cadence.map(|_| Arc::new(Mutex::new(None)));
        self.live_slot = slot.clone();
        // Where there is no Fast scan, the walk is what the next start reopens.
        let keep = self.last_scan.keep.clone();
        let last = history::last_scans().filter(|_| !platform::FAST_NTFS_AVAILABLE);
        let walk = move || {
            let mut on_progress =
                |progress: ScanProgress| entries.store(progress.entries_visited, Ordering::Relaxed);
            let (Some(cadence), Some(slot)) = (cadence, slot) else {
                return timberstat_engine::scan_walk(
                    &scan_root,
                    &options,
                    &cancel,
                    &mut on_progress,
                );
            };
            // The free and not-yet-scanned slices need the drive's size, read once before the walk.
            let split = timberstat_engine::probe::disk_space(&scan_root)
                .map(|(capacity, free)| DriveSplit::new(capacity, free));
            let mut on_snapshot = |tree: &mut FileTree| {
                let started = Instant::now();
                let pruned = live::prune(tree, split);
                tracing::debug!(
                    prune_ms = started.elapsed().as_secs_f64() * 1_000.0,
                    source_entries = tree.len(),
                    pruned_entries = pruned.len(),
                    "live snapshot pruned"
                );
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(pruned);
                }
            };
            timberstat_engine::scan_walk_live(
                &scan_root,
                &options,
                &cancel,
                &mut on_progress,
                cadence,
                &mut on_snapshot,
            )
        };
        let keep_root = root.clone();
        let job = cx.background_executor().spawn(async move {
            let outcome = walk();
            if let (Ok(output), Some(last)) = (&outcome, &last) {
                let method = walk_method(&output.tree);
                let provenance = history::new_provenance(method, &keep_root);
                if let Err(error) = history::keep_if_wanted(
                    last,
                    &keep_root,
                    &output.tree,
                    &provenance,
                    None,
                    &keep,
                ) {
                    tracing::warn!(%error, "could not keep the last scan");
                }
            }
            outcome
        });

        self.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let elapsed = started.elapsed();
            tracing::info!("{}", timberstat_core::timing::line("scan", elapsed));
            let _ = this.update(cx, |shell, cx| {
                shell.end_live();
                shell.phase = match outcome {
                    Ok(output) => {
                        tracing::info!(root = %root.display(), entries = output.report.entries_visited, "walk finished");
                        let summary = summarize(root.clone(), &output, elapsed);
                        let provenance =
                            history::new_provenance(walk_method(&output.tree), &root);
                        shell.install_tree(output.tree, root.clone(), provenance.clone(), cx);
                        shell.scan_io.record_scan(provenance);

                        Phase::Walked(summary)
                    }
                    Err(timberstat_engine::EngineError::Cancelled) => Phase::Cancelled(root),
                    Err(error) => {
                        tracing::error!(%error, root = %root.display(), "walk failed");
                        Phase::Failed {
                            drive: root.display().to_string(),
                            message: error.to_string(),
                        }
                    }
                };
                cx.notify();
            });
        }));

        // Picks up each snapshot as it lands (about every 50 ms), and redraws the progress line on
        // the PROGRESS_REFRESH clock whether or not a snapshot came.
        cx.spawn(async move |this, cx| {
            let mut since_progress = Duration::ZERO;
            loop {
                cx.background_executor().timer(SNAPSHOT_POLL).await;
                since_progress += SNAPSHOT_POLL;
                let progress_due = since_progress >= PROGRESS_REFRESH;
                if progress_due {
                    since_progress = Duration::ZERO;
                }
                let still_walking = this
                    .update(cx, |shell, cx| {
                        let walking = matches!(shell.phase, Phase::Walking { .. });
                        let snapshot = walking && shell.take_snapshot(cx);
                        if walking && (snapshot || progress_due) {
                            cx.notify();
                        }
                        walking
                    })
                    .unwrap_or(false);
                if !still_walking {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn start_fast(&mut self, drive: PathBuf, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.phase = Phase::Elevated {
            drive: drive.clone(),
            granted: false,
            stage: None,
        };
        cx.notify();

        let paths = fast::FastPaths::for_this_run();
        let job_paths = paths.clone();
        let options = self.scan_options();
        let job_drive = drive.clone();
        let last = history::last_scans();
        let keep = self.last_scan.keep.clone();
        let job_baseline = last
            .as_ref()
            .filter(|_| self.keeps_last_scan())
            .and_then(|last| last.path(&job_drive));
        let job = cx.background_executor().spawn(async move {
            let result = timberstat_engine::scan_mft_with_summary_and_baseline(
                &job_drive,
                &job_paths,
                &options,
                job_baseline.as_deref(),
            );
            if let (Ok((_, output, checkpoint)), Some(last)) = (&result, &last) {
                let provenance = history::new_provenance(
                    timberstat_scan_history::ScanMethod::NtfsMft,
                    &job_drive,
                );
                if let Err(error) = history::keep_if_wanted(
                    last,
                    &job_drive,
                    &output.tree,
                    &provenance,
                    *checkpoint,
                    &keep,
                ) {
                    tracing::warn!(%error, "could not keep the last scan");
                }
            }
            result.map(|(summary, output, _)| (summary, output))
        });

        let started = paths.started.clone();
        let progress_file = paths.progress.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PROGRESS_REFRESH).await;
                let approved = started.exists();
                let stage = fast::read_stage(&progress_file);
                let still_elevated = this
                    .update(cx, |shell, cx| match &mut shell.phase {
                        Phase::Elevated {
                            granted,
                            stage: shown,
                            ..
                        } => {
                            if approved && !*granted {
                                *granted = true;
                                cx.notify();
                            }
                            if stage.is_some() && *shown != stage {
                                *shown = stage;
                                cx.notify();
                            }
                            true
                        }
                        _ => false,
                    })
                    .unwrap_or(false);
                if !still_elevated {
                    break;
                }
            }
        })
        .detach();
        self.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let _ = this.update(cx, |shell, cx| {
                match outcome {
                    Ok((summary, output)) => {
                        tracing::info!(volume = %summary.volume, files = summary.files, "fast scan finished");
                        let provenance = history::new_provenance(
                            timberstat_scan_history::ScanMethod::NtfsMft,
                            &drive,
                        );
                        shell.install_tree(output.tree, drive.clone(), provenance.clone(), cx);
                        shell.scan_io.record_scan(provenance);
                        shell.phase = Phase::FastDone(summary);
                    }
                    Err(timberstat_engine::EngineError::Cancelled) => {
                        shell.phase = Phase::Cancelled(drive.clone());
                    }
                    Err(timberstat_engine::EngineError::Failed(message)) => {
                        // The same rule as the CLI: a file table that cannot be read (consent
                        // declined, helper failed) falls back to a folder walk, which says why.
                        let reason = timberstat_engine::fallback_reason(&message);
                        tracing::warn!(%reason, drive = %drive.display(), "walking the drive instead");
                        shell.phase = Phase::Idle;
                        shell.start_walk(drive.clone(), cx);
                        shell.view_note = Some(format!("{reason}; folder walk used instead"));
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Picks up the newest snapshot the walk left, if any, and makes it the tree the charts draw.
    /// The focus, the selection and an open menu follow their folders by path. A folder the
    /// snapshot does not hold yet falls back to the root, or is dropped from the selection/menu.
    /// Returns true when a snapshot was taken.
    pub(super) fn take_snapshot(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(slot) = self.live_slot.clone() else {
            return false;
        };
        let next = slot.lock().ok().and_then(|mut guard| guard.take());
        let Some(tree) = next else {
            return false;
        };
        let old = self.live_tree.take();
        let old_ref = old.as_deref();
        self.focus = live::remap_focus(old_ref, self.focus, &tree);
        self.selected = self
            .selected
            .and_then(|node| live::find_by_path(old_ref, node, &tree));
        let menu_node = self.menu.as_ref().and_then(|menu| match menu.target {
            MenuTarget::Node(node) => Some(live::find_by_path(old_ref, node, &tree)),
            // The columns menu does not belong to a node, so it survives the snapshot.
            MenuTarget::TreeColumns => None,
        });
        match menu_node {
            Some(Some(node)) => {
                if let Some(menu) = self.menu.as_mut() {
                    menu.target = MenuTarget::Node(node);
                }
            }
            Some(None) => self.menu = None,
            None => {}
        }
        self.sunburst_hover = None;
        self.live_tree = Some(Arc::new(tree));
        self.start_tween_loop(cx);
        true
    }

    /// Redraws the charts while a tween moves. The loop runs for one tween length after each
    /// snapshot, so the first frame of the new tweens is drawn, and after that only while a
    /// tween still runs. Replacing `tween_task` drops the previous loop.
    fn start_tween_loop(&mut self, cx: &mut Context<Self>) {
        if self.reduced_motion {
            // No tweens: each snapshot is drawn once, as it arrives.
            self.tween_task = None;
            cx.notify();
            return;
        }
        let grace = Instant::now() + TWEEN_DURATION;
        self.tween_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TWEEN_FRAME).await;
                let moving = this
                    .update(cx, |shell, cx| {
                        let now = Instant::now();
                        let moving = shell.live_tree.is_some()
                            && (now < grace || shell.chart_tweens.borrow().active(now));
                        if moving {
                            cx.notify();
                        }
                        moving
                    })
                    .unwrap_or(false);
                if !moving {
                    break;
                }
            }
        }));
    }

    /// Drops the walk's snapshots, their tweens and the tween loop. The finished tree, or nothing,
    /// replaces them.
    pub(super) fn end_live(&mut self) {
        self.live_slot = None;
        self.live_tree = None;
        self.tween_task = None;
        self.chart_tweens.borrow_mut().clear();
    }

    pub(super) fn cancel_walk(&mut self, cx: &mut Context<Self>) {
        if let Phase::Walking { cancel, .. } = &self.phase {
            cancel.cancel();
        }
        cx.notify();
    }
}

/// How a walked tree was read.
fn walk_method(tree: &FileTree) -> timberstat_scan_history::ScanMethod {
    history::method_from_scanner(
        tree.provenance()
            .map(|p| p.method)
            .unwrap_or(timberstat_scanner::ScanMethod::GenericTraversal),
    )
}
