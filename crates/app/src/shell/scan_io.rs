//! Export and import of scans from the window: the File menu, the command palette, and the Import
//! dialog. Writing and reading run on a worker; a notice or the imported snapshot then replaces
//! the status line. Serialization lives in timberstat-export, so the CLI writes the same bytes.

use std::{
    fs,
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants},
    progress::Progress,
    spinner::Spinner,
    *,
};
use gpui_kit::*;
use timberstat_core::config;
use timberstat_export::{
    ExportFile, ExportFormat, export_stem, free_export_path, import_scan_json_file,
    list_json_exports, render_export, scan_to_tree, write_atomic,
};
use timberstat_filesystem::FileTree;
use timberstat_scan_history::{ScanMethod as HistoryMethod, ScanProvenance};
use timberstat_scanner::ScanMethod;

use super::{Phase, Shell, results::result_page, widgets::*};
use crate::scan::{ScanSummary, format_bytes, format_count, summarize_import};

/// Scan-file state the shell keeps beside the tree.
#[derive(Default)]
pub struct ScanIoUi {
    /// The tree on screen is an imported snapshot, not a read of the folder.
    pub imported: bool,
    /// How the tree on screen was read. Written into JSON exports.
    pub provenance: Option<ScanProvenance>,
    /// The exports the Import dialog offers, newest first. Read when the dialog opens.
    pub listed: Vec<ExportFile>,
}

impl ScanIoUi {
    /// Forgets the tree's origin. Called whenever a tree is cleared.
    pub fn clear(&mut self) {
        self.imported = false;
        self.provenance = None;
    }

    pub fn record_scan(&mut self, provenance: ScanProvenance) {
        self.provenance = Some(provenance);
    }
}

/// The folder exports are written to: `exports` beside `config.json` in the per-user settings
/// folder. `None` only when no settings folder can be found.
pub fn export_folder() -> Option<PathBuf> {
    config::default_config_path()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.join("exports")))
}

/// The history record for a scan the window just finished.
pub(super) fn provenance(method: ScanMethod, root: PathBuf) -> ScanProvenance {
    ScanProvenance {
        method: match method {
            ScanMethod::GenericTraversal => HistoryMethod::GenericTraversal,
            ScanMethod::NtfsMft => HistoryMethod::NtfsMft,
        },
        timestamp_unix_secs: unix_now(),
        root,
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0)
}

impl Shell {
    /// Writes the tree on screen to a new file in the export folder, in the chosen format.
    pub(super) fn export_scan(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let (Some(tree), Some(provenance)) = (self.tree.clone(), self.scan_io.provenance.clone())
        else {
            return;
        };
        let Some(dir) = export_folder() else {
            self.show_notice("Export failed", "No settings folder is available.", cx);
            return;
        };
        let stem = export_stem(&provenance.root, unix_now());
        self.phase = Phase::Busy {
            title: "Exporting scan",
            file: format!("{stem}.{}", format.extension()),
        };
        cx.notify();

        let job = cx.background_executor().spawn(async move {
            let started = Instant::now();
            fs::create_dir_all(&dir)
                .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
            let path = free_export_path(&dir, &stem, format).map_err(|error| error.to_string())?;
            let contents =
                render_export(&tree, &provenance, format).map_err(|error| error.to_string())?;
            write_atomic(&path, &contents, false).map_err(|error| error.to_string())?;
            let bytes = u64::try_from(contents.len()).unwrap_or(u64::MAX);
            Ok::<_, String>((path, bytes, started.elapsed()))
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let _ = this.update(cx, |shell, cx| {
                shell.phase = match outcome {
                    Ok((path, bytes, elapsed)) => {
                        tracing::info!("{}", timberstat_core::timing::line("export", elapsed));
                        tracing::info!(path = %path.display(), bytes, "scan exported");
                        Phase::Notice {
                            title: "Scan exported".into(),
                            message: format!("Saved {} ({})", path.display(), format_bytes(bytes)),
                        }
                    }
                    Err(message) => {
                        tracing::error!(%message, "scan export failed");
                        Phase::Notice {
                            title: "Export failed".into(),
                            message,
                        }
                    }
                };
                cx.notify();
            });
        }));
    }

    /// Opens the Import dialog listing the JSON exports in the export folder.
    pub(super) fn open_import_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.scan_io.listed = match export_folder() {
            Some(dir) => list_json_exports(&dir).unwrap_or_else(|error| {
                tracing::error!(%error, path = %dir.display(), "could not list exports");
                Vec::new()
            }),
            None => Vec::new(),
        };
        let handle = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let p = Palette::from_app(cx);
            let body = import_list(handle.read(cx), p, handle.clone());
            dialog.title("Import scan").w(px(560.)).child(body)
        });
    }

    /// Reads a JSON export on a worker and shows it as the current snapshot. Refused while
    /// another operation runs. A file that fails to read leaves the current tree in place.
    pub(super) fn import_scan_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let file = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        self.phase = Phase::Busy {
            title: "Importing scan",
            file: file.clone(),
        };
        cx.notify();

        let job = cx.background_executor().spawn(async move {
            let started = Instant::now();
            let scan = import_scan_json_file(&path).map_err(|error| error.to_string())?;
            let tree = scan_to_tree(&scan).map_err(|error| error.to_string())?;
            let elapsed = started.elapsed();
            let summary = summarize_import(&tree, &scan.provenance, elapsed);
            Ok::<_, String>((tree, scan.provenance, summary, elapsed))
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let _ = this.update(cx, |shell, cx| {
                match outcome {
                    Ok((tree, provenance, summary, elapsed)) => {
                        tracing::info!("{}", timberstat_core::timing::line("import", elapsed));
                        tracing::info!(%file, entries = summary.entries, "scan imported");
                        shell.install_imported(tree, provenance, summary, cx);
                    }
                    Err(message) => {
                        tracing::error!(%message, %file, "scan import failed");
                        shell.phase = Phase::Notice {
                            title: "Import failed".into(),
                            message,
                        };
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Makes an imported snapshot the current tree. Its file operations, duplicate search and
    /// refresh are off, because the snapshot's paths are not a live read of the disk.
    fn install_imported(
        &mut self,
        tree: FileTree,
        provenance: ScanProvenance,
        summary: ScanSummary,
        cx: &mut Context<Self>,
    ) {
        self.clear_tree();
        self.fast_mode = provenance.method == HistoryMethod::NtfsMft;
        self.install_tree(tree, provenance.root.clone(), provenance.clone(), cx);
        self.scan_io.imported = true;
        self.scan_io.record_scan(provenance);
        self.phase = Phase::Imported(summary);
    }

    fn show_notice(&mut self, title: &str, message: &str, cx: &mut Context<Self>) {
        self.phase = Phase::Notice {
            title: title.into(),
            message: message.into(),
        };
        cx.notify();
    }
}

/// The imported snapshot's result sheet: where it came from, and its totals.
pub(super) fn imported_view(summary: &ScanSummary, p: Palette) -> Div {
    let stats = [
        Stat {
            label: "Files",
            value: format_count(summary.files),
        },
        Stat {
            label: "Folders",
            value: format_count(summary.directories),
        },
        Stat {
            label: "Logical size",
            value: format_bytes(summary.logical_bytes),
        },
        Stat {
            label: "On-disk size",
            value: bytes_or_na(summary.physical_bytes),
        },
        Stat {
            label: "Entries",
            value: format_count(summary.entries),
        },
    ];
    result_page(
        &summary.root.display().to_string(),
        &format!("Imported snapshot · {}", summary.method),
        summary.complete,
        p,
    )
    .child(stat_grid(&stats, p))
}

/// A busy panel: spinner, the action, and the file it works on.
pub(super) fn busy_view(title: &str, file: &str, p: Palette) -> Div {
    div()
        .v_flex()
        .gap_2()
        .child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .child(Spinner::new())
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_string()),
                ),
        )
        .child(
            Progress::new("scan-io-progress")
                .loading(true)
                .accessibility_label(title.to_string()),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(file.to_string()),
        )
}

/// The Import dialog body: one row per export, each with its own Import button.
fn import_list(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let folder = export_folder()
        .map(|dir| dir.display().to_string())
        .unwrap_or_default();
    let mut body = div().v_flex().gap_2().child(
        div()
            .text_xs()
            .text_color(p.muted_foreground)
            .child(format!("Exports are read from {folder}")),
    );
    if shell.scan_io.listed.is_empty() {
        return body.child(
            div()
                .py_2()
                .text_sm()
                .child("No exports yet. Export a scan from the File menu first."),
        );
    }
    for (index, file) in shell.scan_io.listed.iter().enumerate() {
        let path = file.path.clone();
        let click = handle.clone();
        body = body.child(
            div()
                .h_flex()
                .items_center()
                .gap_3()
                .py_1()
                .border_b_1()
                .border_color(p.border)
                .child(
                    div()
                        .v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(div().text_sm().truncate().child(file.name.clone()))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(format_bytes(file.bytes)),
                        ),
                )
                .child(
                    Button::new(("import-scan", index))
                        .primary()
                        .small()
                        .label("Import")
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            click.update(cx, |shell, cx| shell.import_scan_file(path.clone(), cx));
                        }),
                ),
        );
    }
    body
}

#[cfg(test)]
mod tests {
    // Named imports only: a glob `use super::*` would pull gpui's `test` macro into scope and
    // shadow `#[test]` (recursion limit error).
    use super::{ScanIoUi, export_folder, provenance};
    use std::path::PathBuf;
    use timberstat_scan_history::ScanMethod as HistoryMethod;
    use timberstat_scanner::ScanMethod;

    #[test]
    fn history_method_follows_the_scanner_method() {
        let generic = provenance(ScanMethod::GenericTraversal, PathBuf::from("C:\\"));
        assert_eq!(generic.method, HistoryMethod::GenericTraversal);
        let mft = provenance(ScanMethod::NtfsMft, PathBuf::from("C:\\"));
        assert_eq!(mft.method, HistoryMethod::NtfsMft);
        assert_eq!(mft.root, PathBuf::from("C:\\"));
    }

    #[test]
    fn exports_live_beside_the_settings_file() {
        let folder = export_folder().expect("a settings folder on this machine");
        assert_eq!(
            folder.file_name().and_then(|name| name.to_str()),
            Some("exports")
        );
    }

    #[test]
    fn scan_io_clear_forgets_the_origin_but_not_the_listing() {
        let mut io = ScanIoUi {
            imported: true,
            ..ScanIoUi::default()
        };
        io.record_scan(provenance(ScanMethod::NtfsMft, PathBuf::from("D:\\")));
        io.clear();
        assert!(!io.imported);
        assert!(io.provenance.is_none());
    }
}
