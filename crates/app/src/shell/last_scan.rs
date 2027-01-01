//! The kept last scan: reopening it at launch, catching it up with the change journal, and the
//! setting that turns keeping it off.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;
use timberstat_core::config;

use super::{Phase, Shell};
use crate::{history, platform};

/// The kept scan while it is the one on screen.
pub(super) struct Shown {
    root: PathBuf,
    taken_unix_secs: i64,
}

pub(super) struct LastScanUi {
    /// Shared with a running Fast scan, which reads it before and after keeping its result.
    pub keep: Arc<AtomicBool>,
    pub shown: Option<Shown>,
    task: Option<Task<()>>,
}

impl LastScanUi {
    pub fn new(keep: bool) -> Self {
        Self {
            keep: Arc::new(AtomicBool::new(keep)),
            shown: None,
            task: None,
        }
    }
}

impl Shell {
    pub(super) fn keeps_last_scan(&self) -> bool {
        self.last_scan.keep.load(Ordering::SeqCst)
    }

    /// Reads the newest kept scan in the background and shows it, unless something else was
    /// opened meanwhile. With the setting off it deletes what an earlier run kept instead.
    pub fn open_last_scan(&mut self, cx: &mut Context<Self>) {
        if !self.keeps_last_scan() {
            self.forget_last_scans(cx);
            return;
        }
        if !self.nothing_open() {
            return;
        }
        let Some(last) = history::last_scans() else {
            return;
        };
        let job = cx.background_executor().spawn(async move {
            // A drive that is gone, or a different volume at its letter, is passed over.
            last.newest(|root, tree| {
                timberstat_engine::incremental::volume_still_mounted(tree, root)
            })
        });
        // The app stays usable while this reads, so a scan the user starts is never refused.
        self.last_scan.task = Some(cx.spawn(async move |this, cx| {
            let found = job.await;
            let _ = this.update(cx, |shell, cx| {
                let Some((tree, provenance)) = found else {
                    return;
                };
                if !shell.nothing_open() || !shell.keeps_last_scan() {
                    return;
                }
                let shown = Shown {
                    root: provenance.root.clone(),
                    taken_unix_secs: provenance.timestamp_unix_secs,
                };
                shell.show_saved(tree, provenance, cx);
                shell.last_scan.shown = Some(shown);
                cx.notify();
            });
        }));
    }

    fn nothing_open(&self) -> bool {
        matches!(self.phase, Phase::Idle) && self.tree.is_none() && !self.is_busy()
    }

    /// The footer line for the kept scan: which drive and how old.
    pub(super) fn last_scan_status(&self) -> Option<String> {
        let shown = self.last_scan.shown.as_ref()?;
        let now = history::now_unix_secs();
        Some(format!(
            "Last scan of {}, {}",
            shown.root.display(),
            history::age_label(now, shown.taken_unix_secs)
        ))
    }

    /// Brings the kept scan up to date. The elevated helper applies the change journal since the
    /// scan, and reads the whole file table when the journal no longer reaches that far back.
    pub(super) fn catch_up(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let Some(root) = self
            .last_scan
            .shown
            .as_ref()
            .map(|shown| shown.root.clone())
        else {
            return;
        };
        self.history.notice = None;
        self.fast_mode = true;
        self.start_fast(root, cx);
    }

    /// Turns keeping the last scan on or off, and saves it. Off deletes the kept scans.
    pub fn set_keep_last_scan(&mut self, keep: bool, cx: &mut Context<Self>) {
        self.set_keep_last_scan_in_memory(keep, cx);
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_keep_last_scan(&path, keep) {
                    tracing::error!(%error, "last scan setting changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "last scan setting changed but no config path is available");
            }
        }
    }

    /// Applies the setting without saving it (config reload).
    pub(super) fn set_keep_last_scan_in_memory(&mut self, keep: bool, cx: &mut Context<Self>) {
        let was = self.last_scan.keep.swap(keep, Ordering::SeqCst);
        if was && !keep {
            self.forget_last_scans(cx);
        }
        cx.notify();
    }

    fn forget_last_scans(&mut self, cx: &mut Context<Self>) {
        let Some(last) = history::last_scans() else {
            return;
        };
        if let Err(error) = last.forget() {
            tracing::error!(%error, "kept scans not deleted");
            self.history.notice = Some(format!("Kept scans were not deleted: {error}"));
            cx.notify();
        }
    }
}

/// The footer button that catches the kept scan up, while there is one to catch up.
pub(super) fn footer_entry(shell: &Shell, handle: Entity<Shell>) -> Option<Button> {
    if !platform::FAST_NTFS_AVAILABLE || shell.last_scan.shown.is_none() || shell.is_busy() {
        return None;
    }
    Some(
        Button::new("catch-up")
            .ghost()
            .label("Catch up")
            .tooltip("Update this scan with what changed since. Asks for administrator permission.")
            .on_click(move |_, _, cx| {
                handle.update(cx, |shell, cx| shell.catch_up(cx));
            }),
    )
}
