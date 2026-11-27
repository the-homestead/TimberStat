//! Analyses derived from the installed tree that are too heavy for the UI thread: extension
//! totals for the focused folder, and the developer storage report. Each runs on the
//! background executor against the shared `Arc<FileTree>`; the result replaces the shell's copy
//! when it lands. The task handle lives on the shell, so a newer request drops (and so cancels)
//! an older one, and a stale tree can never overwrite a fresh result.

use std::{sync::Arc, time::Instant};

use gpui_kit::*;

use super::Shell;

impl Shell {
    /// Recomputes extension totals for the focused folder in the background.
    pub fn refresh_extensions(&mut self, cx: &mut Context<Self>) {
        let Some(files) = self.tree.clone() else {
            self.extension_totals = Arc::new(Vec::new());
            self.extensions_task = None;
            return;
        };
        let (focus, basis) = (self.focus, self.basis);
        let job = cx.background_executor().spawn(async move {
            let started = Instant::now();
            let totals = crate::extensions::totals(&files, focus, basis);
            (totals, started.elapsed())
        });
        self.extensions_task = Some(cx.spawn(async move |this, cx| {
            let (totals, elapsed) = job.await;
            tracing::info!(
                "{}",
                timberstat_core::timing::line("extension totals", elapsed)
            );
            let _ = this.update(cx, |shell, cx| {
                shell.extension_totals = Arc::new(totals);
                shell.extensions_task = None;
                cx.notify();
            });
        }));
    }

    /// Builds the developer storage report from the installed tree in the background. It reads
    /// only the tree in memory; no disk is touched. Called once per tree, not per frame.
    pub fn refresh_dev_storage(&mut self, cx: &mut Context<Self>) {
        self.dev_storage = None;
        let (Some(files), Some(root)) = (self.tree.clone(), self.scan_root.clone()) else {
            self.dev_storage_task = None;
            return;
        };
        let job = cx.background_executor().spawn(async move {
            let started = Instant::now();
            let report = timberstat_dev_storage::analyse(&files, &root);
            (report, started.elapsed())
        });
        self.dev_storage_task = Some(cx.spawn(async move |this, cx| {
            let (report, elapsed) = job.await;
            tracing::info!(
                "{}",
                timberstat_core::timing::line("developer storage", elapsed)
            );
            let _ = this.update(cx, |shell, cx| {
                shell.dev_storage = Some(Arc::new(report));
                shell.dev_storage_task = None;
                cx.notify();
            });
        }));
    }

    /// Forgets both analyses and stops any that are still running. For a cleared tree.
    pub(super) fn clear_analyses(&mut self) {
        self.extension_totals = Arc::new(Vec::new());
        self.extensions_task = None;
        self.dev_storage = None;
        self.dev_storage_task = None;
    }
}
