//! Scan actions beyond starting a drive scan: pausing and resuming a walk, rescanning one folder,
//! scanning several folders as one tree, and the exclusions every walk applies. Each goes
//! through the shared engine, as the CLI's do.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use gpui_kit::*;
use timberstat_core::{config, timing};
use timberstat_engine::EngineError;
use timberstat_filesystem::{FileTree, NodeId};
use timberstat_scan_history::ScanMethod as HistoryMethod;
use timberstat_scanner::{CancelToken, ScanOptions, ScanProgress};

use super::{Phase, Shell};
use crate::{history, scan::summarize, search::Query};

impl Shell {
    /// Walk options for the next scan: the saved exclusions and a fresh pause control.
    pub(super) fn scan_options(&self) -> ScanOptions {
        timberstat_engine::options::scan_options(
            &self.exclude_extensions,
            &self.exclude_paths,
            &self.exclude_folder_names,
            self.scan_threads as usize,
            self.skip_hidden,
            self.track_hardlinks,
            self.skip_common_folders,
        )
    }

    /// Pauses a running walk, or resumes a paused one. Listings already in flight finish.
    pub(super) fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if let Phase::Walking { pause, .. } = &self.phase {
            if pause.is_paused() {
                pause.resume();
            } else {
                pause.pause();
            }
        }
        cx.notify();
    }

    /// Sets the file types and folders every walk leaves out, and saves them. Applies from the
    /// next scan.
    pub fn set_exclusions(
        &mut self,
        extensions: Vec<String>,
        folders: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let extensions = timberstat_engine::options::normalize_extensions(&extensions);
        self.exclude_extensions = extensions.clone();
        self.exclude_paths = folders.clone();
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_exclusions(&path, extensions, folders) {
                    tracing::error!(%error, "exclusions changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "exclusions changed but no config path is available");
            }
        }
        cx.notify();
    }

    /// Saves the scanner tuning fields to config.json and logs a failed write.
    fn save_scan_tuning(&self) {
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_scan_tuning(
                    &path,
                    self.exclude_folder_names.clone(),
                    self.scan_threads,
                    self.skip_hidden,
                    self.track_hardlinks,
                    self.skip_common_folders,
                ) {
                    tracing::error!(%error, "scan settings changed but could not be saved");
                }
            }
            Err(error) => tracing::error!(%error, "scan settings changed but no config path"),
        }
    }

    /// Sets the folder names every scan skips wherever they appear, and saves them.
    pub fn set_exclude_folder_names(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        self.exclude_folder_names = names
            .into_iter()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        self.save_scan_tuning();
        cx.notify();
    }

    /// Sets the directory-listing worker count (0 picks the automatic default), and saves it.
    pub fn set_scan_threads(&mut self, threads: u32, cx: &mut Context<Self>) {
        self.scan_threads = threads;
        self.save_scan_tuning();
        cx.notify();
    }

    /// Sets whether hidden and system entries are left out, and saves it.
    pub fn set_scan_skip_hidden(&mut self, skip: bool, cx: &mut Context<Self>) {
        self.skip_hidden = skip;
        self.save_scan_tuning();
        cx.notify();
    }

    /// Sets whether hard-linked files are counted once or by link, and saves it.
    pub fn set_scan_track_hardlinks(&mut self, track: bool, cx: &mut Context<Self>) {
        self.track_hardlinks = track;
        self.save_scan_tuning();
        cx.notify();
    }

    /// Sets whether common Windows system/junk folders are skipped, and saves it.
    pub fn set_scan_skip_common_folders(&mut self, skip: bool, cx: &mut Context<Self>) {
        self.skip_common_folders = skip;
        self.save_scan_tuning();
        cx.notify();
    }

    /// Re-reads one folder of the tree on screen and replaces its contents, off the UI thread.
    /// The rest of the tree is kept. Not offered for imported or merged trees, whose folders do
    /// not map to one disk path.
    pub(super) fn rescan_folder(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if self.is_busy() || self.scan_io.imported {
            return;
        }
        let (Some(tree), Some(root)) = (self.tree.clone(), self.scan_root.clone()) else {
            return;
        };
        let label = tree.path_of(node).map_or_else(
            || root.display().to_string(),
            |path| path.display().to_string(),
        );
        let options = self.scan_options();
        self.close_menu(cx);
        self.phase = Phase::Busy {
            title: "Rescanning folder",
            file: label.clone(),
        };
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            let started = Instant::now();
            let mut copy = (*tree).clone();
            timberstat_engine::refresh_subtree(
                &mut copy,
                node,
                &root,
                &options,
                &CancelToken::new(),
                &mut |_| {},
            )
            .map(|report| (copy, report.entries_visited, started.elapsed()))
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let _ = this.update(cx, |shell, cx| {
                shell.phase = match outcome {
                    Ok((tree, entries, elapsed)) => {
                        tracing::info!("{}", timing::line("rescan folder", elapsed));
                        shell.replace_tree(tree, cx);
                        Phase::Notice {
                            title: "Folder rescanned".into(),
                            message: format!(
                                "{label}: {entries} entries read in {:.2} s.",
                                elapsed.as_secs_f64()
                            ),
                        }
                    }
                    Err(EngineError::Cancelled) => Phase::Idle,
                    Err(error) => Phase::Failed {
                        drive: label,
                        message: error.to_string(),
                    },
                };
                cx.notify();
            });
        }));
    }

    /// Swaps in an edited copy of the tree on screen. The focus and selection stay where they
    /// were when their folders still exist, and the analyses run again.
    fn replace_tree(&mut self, files: FileTree, cx: &mut Context<Self>) {
        if !is_attached(&files, self.focus) {
            self.focus = NodeId::ROOT;
        }
        self.selected = self.selected.filter(|node| is_attached(&files, *node));
        self.query = Query::new(self.query.text(), Some(&files));
        self.tree_state = None;
        self.tree_sub = None;
        self.tree = Some(Arc::new(files));
        self.rebuild_tree(cx);
        self.refresh_extensions(cx);
        self.refresh_dev_storage(cx);
    }

    /// Walks the folder the app was started on, or says why it cannot.
    pub fn open_start_folder(&mut self, folder: std::path::PathBuf, cx: &mut Context<Self>) {
        if folder.is_dir() {
            self.start_walk(folder, cx);
            return;
        }
        tracing::warn!(path = %folder.display(), "the start path is not a folder");
        self.phase = Phase::Failed {
            drive: folder.display().to_string(),
            message: "This is not a folder, or it no longer exists.".into(),
        };
        cx.notify();
    }

    /// Asks for folders, then walks them as one tree.
    pub(super) fn scan_folders(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Scan folders".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(folders))) = picked.await else {
                return;
            };
            let _ = this.update(cx, |shell, cx| shell.walk_folders(folders, cx));
        })
        .detach();
    }

    /// Walks several folders as one tree through the engine. One folder is an ordinary walk.
    /// The merged tree's top folders sit on different disk paths, so file operations are off
    /// for it, as for an imported scan, and the status line says so.
    fn walk_folders(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        if folders.len() == 1 {
            self.start_walk(folders[0].clone(), cx);
            return;
        }
        if self.is_busy() || folders.is_empty() {
            return;
        }
        let options = self.scan_options();
        let entries = Arc::new(AtomicU64::new(0));
        let cancel = CancelToken::new();
        let label = PathBuf::from(format!("{} folders", folders.len()));
        self.clear_tree();
        self.phase = Phase::Walking {
            root: label.clone(),
            entries: entries.clone(),
            cancel: cancel.clone(),
            pause: options.pause.clone(),
        };
        cx.notify();
        let started = Instant::now();
        let roots = folders.clone();
        let job = cx.background_executor().spawn(async move {
            let mut on_progress =
                |progress: ScanProgress| entries.store(progress.entries_visited, Ordering::Relaxed);
            timberstat_engine::scan_walk_roots(&roots, &options, &cancel, &mut on_progress)
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let elapsed = started.elapsed();
            tracing::info!("{}", timing::line("scan folders", elapsed));
            let _ = this.update(cx, |shell, cx| {
                shell.phase = match outcome {
                    Ok(output) => {
                        let summary = summarize(label.clone(), &output, elapsed);
                        let provenance =
                            history::new_provenance(HistoryMethod::GenericTraversal, &folders[0]);
                        shell.install_tree(output.tree, folders[0].clone(), provenance.clone(), cx);
                        shell.scan_io.record_scan(provenance);
                        shell.scan_io.imported = true;
                        shell.view_note = Some(
                            "several folders in one tree: reveal and file operations are off"
                                .to_string(),
                        );
                        Phase::Walked(summary)
                    }
                    Err(EngineError::Cancelled) => Phase::Cancelled(label),
                    Err(error) => Phase::Failed {
                        drive: label.display().to_string(),
                        message: error.to_string(),
                    },
                };
                cx.notify();
            });
        }));
    }
}

/// True when `id` still hangs from the root. A folder rescan detaches the old contents.
fn is_attached(files: &FileTree, id: NodeId) -> bool {
    let mut current = id;
    loop {
        if current == files.root() {
            return true;
        }
        match files.node(current).and_then(|node| node.parent()) {
            Some(parent) => current = parent,
            None => return false,
        }
    }
}
