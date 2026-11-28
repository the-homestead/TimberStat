//! Restore from the Recycle Bin (Windows) or the desktop Trash (Linux): list what is in it,
//! tick items, and put them back where they were deleted from. An occupied original path is
//! reported and the item stays in the bin; nothing is ever overwritten.

use std::sync::Arc;

use gpui_kit::*;
use timberstat_fileops::{BinItem, Control, execute_restore, list_recycle_bin};

use super::Shell;

/// Rows shown before the list asks the user to search instead.
pub(in crate::shell) const MAX_ROWS: usize = 400;

pub(in crate::shell) struct RestoreUi {
    /// `None` while the bin is read.
    pub items: Option<Vec<BinItem>>,
    pub ticked: Vec<bool>,
    pub error: Option<String>,
    pub running: Option<Arc<Control>>,
    pub summary: Option<(bool, String, Vec<String>)>,
}

impl Shell {
    /// Palette and File menu: "Restore from Recycle Bin…".
    pub(in crate::shell) fn open_restore(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.tools.restore = Some(RestoreUi {
            items: None,
            ticked: Vec::new(),
            error: None,
            running: None,
            summary: None,
        });
        let job = cx.background_executor().spawn(async move {
            let mut items = list_recycle_bin().map_err(|e| e.to_string())?;
            // Newest first: the item just deleted by mistake is the usual one to restore.
            items.sort_by_key(|item| std::cmp::Reverse(item.time_deleted()));
            Ok::<_, String>(items)
        });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.restore.as_mut() {
                    match result {
                        Ok(items) => {
                            ui.ticked = vec![false; items.len()];
                            ui.items = Some(items);
                        }
                        Err(error) => {
                            ui.items = Some(Vec::new());
                            ui.error = Some(format!(
                                "The {} could not be read: {error}",
                                crate::platform::TRASH_NAME
                            ));
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(in crate::shell) fn tick_restore(
        &mut self,
        index: usize,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(slot) = self
            .tools
            .restore
            .as_mut()
            .and_then(|ui| ui.ticked.get_mut(index))
        {
            *slot = on;
            cx.notify();
        }
    }

    pub(in crate::shell) fn run_restore(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.tools.restore.as_mut() else {
            return;
        };
        let Some(items) = ui.items.as_ref() else {
            return;
        };
        let chosen: Vec<BinItem> = items
            .iter()
            .zip(&ui.ticked)
            .filter(|(_, on)| **on)
            .map(|(item, _)| item.clone())
            .collect();
        if chosen.is_empty() || ui.running.is_some() {
            return;
        }
        let control = Control::new();
        ui.running = Some(control.clone());
        let job = cx
            .background_executor()
            .spawn(async move { execute_restore(&chosen, &control) });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let report = job.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.restore.as_mut() {
                    ui.running = None;
                    let lines = report
                        .failures
                        .iter()
                        .map(|f| format!("{}: {}", f.path.display(), f.detail))
                        .collect();
                    ui.summary = Some((report.is_complete(), report.summary(), lines));
                    // Restored items left the bin; drop them from the list.
                    if let Some(items) = ui.items.as_mut() {
                        let restored = &report.restored;
                        let keep: Vec<bool> = items
                            .iter()
                            .map(|item| !restored.contains(&item.original_path()))
                            .collect();
                        let mut index = 0;
                        items.retain(|_| {
                            index += 1;
                            keep[index - 1]
                        });
                        ui.ticked = vec![false; items.len()];
                    }
                    if let Some(first) = report.restored.first().and_then(|p| p.parent()) {
                        shell.note_disk_change(first);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(in crate::shell) fn stop_restore(&mut self, cx: &mut Context<Self>) {
        if let Some(control) = self
            .tools
            .restore
            .as_ref()
            .and_then(|ui| ui.running.as_ref())
        {
            control.cancel();
        }
        cx.notify();
    }
}
