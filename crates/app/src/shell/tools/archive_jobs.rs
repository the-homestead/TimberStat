//! Archive actions from the context menu and the archive browser: extract here or to a folder,
//! extract the entries ticked in the browser, add to a new or an existing archive.
//! A password prompt or an overwrite prompt can stand between the request and the run; both
//! re-run the same request with the user's answer.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use timberstat_archive::{
    ArchiveError, ArchiveFormat, ArchiveManager, ExtractOptions, OverwritePolicy,
};
use timberstat_filesystem::{EntryKind, NodeId};

use super::{Prompt, Shell, Stop, with_password};

/// One extraction, kept whole so a prompt can run it again with one thing changed.
#[derive(Clone)]
pub(in crate::shell) struct ExtractRequest {
    pub archive: PathBuf,
    pub dest: PathBuf,
    pub options: ExtractOptions,
}

/// True when the file name looks like an archive TimberStat can read.
pub(in crate::shell) fn is_archive_name(name: &str) -> bool {
    ArchiveFormat::from_path(Path::new(name)).is_some()
}

impl Shell {
    /// "Extract here" and "Extract to…" on an archive in the tree.
    pub(in crate::shell) fn extract_node(
        &mut self,
        node: NodeId,
        here: bool,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(archive) = self.path_of_node(node) else {
            return;
        };
        self.extract_with_choice(archive, ExtractOptions::default(), here, cx);
    }

    /// The archive browser's "Extract all…" and "Extract ticked…" buttons.
    pub(in crate::shell) fn extract_from_browser(
        &mut self,
        selected_only: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(loaded) = self.archive.loaded.as_ref() else {
            return;
        };
        let selection: Vec<String> = self.archive.ticked.iter().cloned().collect();
        if selected_only && selection.is_empty() {
            return;
        }
        let options = ExtractOptions {
            selection: selected_only.then_some(selection),
            ..ExtractOptions::default()
        };
        self.extract_with_choice(loaded.path.clone(), options, false, cx);
    }

    fn extract_with_choice(
        &mut self,
        archive: PathBuf,
        options: ExtractOptions,
        here: bool,
        cx: &mut Context<Self>,
    ) {
        let parent = archive
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        if here {
            self.run_extract(
                ExtractRequest {
                    archive,
                    dest: parent,
                    options,
                },
                cx,
            );
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Extract to this folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut folders))) = picked.await else {
                return;
            };
            let Some(dest) = folders.pop() else {
                return;
            };
            let _ = this.update(cx, |shell, cx| {
                shell.run_extract(
                    ExtractRequest {
                        archive,
                        dest,
                        options,
                    },
                    cx,
                )
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::shell) fn run_extract(
        &mut self,
        request: ExtractRequest,
        cx: &mut Context<Self>,
    ) {
        let stop = Stop::default();
        let control = stop.control();
        let name = file_label(&request.archive);
        self.tools.prompt = None;
        self.show_job(
            "Extract archive",
            format!("Extracting {name} into {}", request.dest.display()),
            stop,
            cx,
        );
        let options = with_password(&request.options, self.known_password(&request.archive));
        let job_request = ExtractRequest {
            options: options.clone(),
            ..request.clone()
        };
        let job = cx.background_executor().spawn(async move {
            ArchiveManager::new().with_control(control).extract_with(
                &job_request.archive,
                &job_request.dest,
                &job_request.options,
            )
        });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                let request = ExtractRequest { options, ..request };
                match result {
                    Ok(listing) => {
                        let count = request
                            .options
                            .selection
                            .as_ref()
                            .map_or(listing.entries.len(), Vec::len);
                        let summary = format!(
                            "Extracted {count} item(s) from {} into {}.",
                            file_label(&request.archive),
                            request.dest.display()
                        );
                        shell.note_disk_change(&request.dest);
                        shell.finish_job("Extracted".into(), true, summary, Vec::new(), cx);
                    }
                    Err(ArchiveError::PasswordRequired(_)) => {
                        let wrong = request.options.password.is_some();
                        shell.forget_password(&request.archive);
                        let mut request = request;
                        request.options.password = None;
                        shell.tools.job = None;
                        shell.tools.prompt = Some(Prompt::Password {
                            request,
                            input: None,
                            wrong,
                        });
                        cx.notify();
                    }
                    Err(ArchiveError::WouldOverwrite(conflicts)) => {
                        shell.tools.job = None;
                        shell.tools.prompt = Some(Prompt::Overwrite { request, conflicts });
                        cx.notify();
                    }
                    Err(ArchiveError::Cancelled) => {
                        shell.note_disk_change(&request.dest);
                        shell.finish_job(
                            "Extract stopped".into(),
                            false,
                            format!(
                                "Stopped. Files already extracted into {} were left there.",
                                request.dest.display()
                            ),
                            Vec::new(),
                            cx,
                        )
                    }
                    Err(error) => shell.finish_job(
                        "Extract failed".into(),
                        false,
                        format!("Nothing was reported extracted: {error}"),
                        Vec::new(),
                        cx,
                    ),
                }
            });
        }));
    }

    /// The password prompt's OK. The password stays in memory for this session only.
    pub(in crate::shell) fn submit_archive_password(&mut self, cx: &mut Context<Self>) {
        let Some(Prompt::Password { request, input, .. }) = self.tools.prompt.take() else {
            return;
        };
        let password = input
            .map(|input| input.read(cx).value().to_string())
            .unwrap_or_default();
        if password.is_empty() {
            self.tools.prompt = Some(Prompt::Password {
                request,
                input: None,
                wrong: false,
            });
            cx.notify();
            return;
        }
        self.remember_password(request.archive.clone(), password.clone());
        let mut request = request;
        request.options.password = Some(password);
        self.run_extract(request, cx);
    }

    /// The overwrite prompt's Replace / Skip buttons.
    pub(in crate::shell) fn answer_overwrite(
        &mut self,
        policy: OverwritePolicy,
        cx: &mut Context<Self>,
    ) {
        let Some(Prompt::Overwrite { mut request, .. }) = self.tools.prompt.take() else {
            return;
        };
        request.options.overwrite = policy;
        self.run_extract(request, cx);
    }

    /// "Add to new archive…": the user names the archive; the entry is stored by its name.
    pub(in crate::shell) fn add_to_new_archive(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(path) = self.path_of_node(node) else {
            return;
        };
        let parent = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "archive".into());
        let picked = cx.prompt_for_new_path(&parent, Some(&format!("{stem}.zip")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(archive))) = picked.await else {
                return;
            };
            let _ = this.update(cx, |shell, cx| {
                shell.run_pack(archive, path, parent, true, cx)
            });
        })
        .detach();
        cx.notify();
    }

    /// "Add to existing archive…": appends the entry to an archive the user picks.
    pub(in crate::shell) fn add_to_existing_archive(
        &mut self,
        node: NodeId,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(path) = self.path_of_node(node) else {
            return;
        };
        let parent = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Add to this archive".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut archives))) = picked.await else {
                return;
            };
            let Some(archive) = archives.pop() else {
                return;
            };
            let _ = this.update(cx, |shell, cx| {
                shell.run_pack(archive, path, parent, false, cx)
            });
        })
        .detach();
        cx.notify();
    }

    fn run_pack(
        &mut self,
        archive: PathBuf,
        item: PathBuf,
        base: PathBuf,
        create: bool,
        cx: &mut Context<Self>,
    ) {
        let stop = Stop::default();
        let control = stop.control();
        let verb = if create { "Creating" } else { "Adding to" };
        self.show_job(
            if create {
                "Create archive"
            } else {
                "Add to archive"
            },
            format!("{verb} {}", archive.display()),
            stop,
            cx,
        );
        let job_archive = archive.clone();
        let job = cx.background_executor().spawn(async move {
            let manager = ArchiveManager::new().with_control(control);
            let files = [item];
            if create {
                manager.create_in(&job_archive, &files, Some(&base))
            } else {
                manager.add_in(&job_archive, &files, Some(&base))
            }
        });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| match result {
                Ok(()) => {
                    if let Some(folder) = archive.parent() {
                        shell.note_disk_change(folder);
                    }
                    shell.finish_job(
                        "Archive saved".into(),
                        true,
                        format!("{} {}.", if create { "Created" } else { "Updated" }, archive.display()),
                        Vec::new(),
                        cx,
                    )
                }
                Err(ArchiveError::ArchiveExists(path)) => shell.finish_job(
                    "Archive not created".into(),
                    false,
                    format!(
                        "{} already exists and was left unchanged. Use \"Add to existing archive…\" \
                         to append to it.",
                        path.display()
                    ),
                    Vec::new(),
                    cx,
                ),
                Err(error) => shell.finish_job(
                    "Archive not saved".into(),
                    false,
                    error.to_string(),
                    Vec::new(),
                    cx,
                ),
            });
        }));
    }

    /// "Open in archive browser": shows the browser widget and lists the archive.
    pub(in crate::shell) fn browse_archive_node(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(path) = self.path_of_node(node) else {
            return;
        };
        if self
            .layout
            .show(timberstat_core::workspace::WidgetKind::Archive)
        {
            self.save_layout(cx);
        }
        self.open_archive(path, cx);
    }

    /// After a tool wrote into `folder`: the tree on screen no longer matches the disk there.
    pub(in crate::shell) fn note_disk_change(&mut self, folder: &Path) {
        let inside = self
            .scan_root
            .as_deref()
            .is_some_and(|root| folder.starts_with(root));
        if inside {
            self.view_note = Some(format!(
                "{} changed on disk. Rescan the folder to see it.",
                folder.display()
            ));
        }
    }

    /// Whether `node` is a file whose name looks like an archive.
    pub(in crate::shell) fn node_is_archive(&self, node: NodeId) -> bool {
        self.tree
            .as_deref()
            .and_then(|tree| {
                let entry = tree.node(node)?;
                Some(
                    entry.kind() == EntryKind::File
                        && is_archive_name(&tree.name(node)?.to_string_lossy()),
                )
            })
            .unwrap_or(false)
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
