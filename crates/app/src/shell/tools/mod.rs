//! Tools that act on one entry or one file the user picks: the Properties dialog with
//! checksums, checksum manifests, archive extract / add, and Recycle Bin restore.
//!
//! Every job that reads or writes disk runs on the background executor. Results come back to
//! the shell through `cx.spawn`, and a newer job of the same kind replaces an older one by
//! dropping its task. Nothing here deletes anything; extraction never replaces a file unless
//! the user picked Replace in the overwrite prompt.

mod archive_jobs;
mod properties;
mod restore;
mod uninstall;
mod uninstall_view;
#[cfg(test)]
pub(in crate::shell) use uninstall::Mode as UninstallMode;
mod view;

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use timberstat_archive::ExtractOptions;
use timberstat_fileops::Control;
use timberstat_hashing::{
    Algorithm, ManifestFormat, Observer, VerifyStatus, build_manifest, verify_manifest,
};

use super::Shell;

pub(super) use view::overlay;

/// A cancel flag the hashing crate polls between chunks, and the archive crate while a handler
/// runs.
#[derive(Clone, Default)]
pub(super) struct Stop(Arc<Control>);

impl Stop {
    fn stop(&self) {
        self.0.cancel();
    }

    fn control(&self) -> Arc<Control> {
        self.0.clone()
    }
}

impl Observer for Stop {
    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

/// A finished or running background job, shown as one dialog.
pub(super) enum Job {
    Running {
        title: String,
        detail: String,
        stop: Stop,
    },
    Done {
        title: String,
        ok: bool,
        summary: String,
        lines: Vec<String>,
    },
}

/// What the archive prompt is asking.
pub(super) enum Prompt {
    Password {
        request: archive_jobs::ExtractRequest,
        input: Option<Entity<InputState>>,
        wrong: bool,
    },
    Overwrite {
        request: archive_jobs::ExtractRequest,
        conflicts: Vec<PathBuf>,
    },
}

#[derive(Default)]
pub struct ToolsUi {
    pub(super) props: Option<properties::Props>,
    pub(super) job: Option<Job>,
    pub(super) prompt: Option<Prompt>,
    pub(super) restore: Option<restore::RestoreUi>,
    pub(super) uninstall: Option<uninstall::UninstallUi>,
    /// Passwords typed this session, by archive path. Never written to disk.
    passwords: HashMap<PathBuf, String>,
    /// Dropping a task cancels it.
    task: Option<Task<()>>,
    hash_task: Option<Task<()>>,
}

impl ToolsUi {
    pub(super) fn is_open(&self) -> bool {
        self.props.is_some()
            || self.job.is_some()
            || self.prompt.is_some()
            || self.restore.is_some()
            || self.uninstall.is_some()
    }
}

/// Creates the password field when the password prompt opens. Inputs need a window.
pub(super) fn ensure_inputs(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    uninstall::ensure_search(shell, window, cx);
    if let Some(Prompt::Password { input, .. }) = shell.tools.prompt.as_mut()
        && input.is_none()
    {
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Archive password")
        });
        field.update(cx, |state, cx| state.focus(window, cx));
        *input = Some(field);
    }
}

impl Shell {
    /// Closes whichever tool dialog is open and stops its job.
    pub(super) fn close_tool(&mut self, cx: &mut Context<Self>) {
        if let Some(Job::Running { stop, .. }) = &self.tools.job {
            stop.stop();
        }
        if let Some(props) = &self.tools.props {
            props.stop.stop();
        }
        self.tools.job = None;
        self.tools.prompt = None;
        self.tools.props = None;
        self.tools.restore = None;
        self.tools.uninstall = None;
        self.tools.task = None;
        self.tools.hash_task = None;
        cx.notify();
    }

    /// Asks the user for a stop of the running job. The dialog stays until the job reports.
    pub(super) fn stop_tool_job(&mut self, cx: &mut Context<Self>) {
        if let Some(Job::Running { stop, detail, .. }) = self.tools.job.as_mut() {
            stop.stop();
            *detail = "Stopping…".to_owned();
            cx.notify();
        }
    }

    fn show_job(&mut self, title: &str, detail: String, stop: Stop, cx: &mut Context<Self>) {
        self.menu = None;
        self.tools.job = Some(Job::Running {
            title: title.to_owned(),
            detail,
            stop,
        });
        cx.notify();
    }

    fn finish_job(
        &mut self,
        title: String,
        ok: bool,
        summary: String,
        lines: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.tools.job = Some(Job::Done {
            title,
            ok,
            summary,
            lines,
        });
        self.tools.task = None;
        cx.notify();
    }

    /// Context menu on a folder: hash every file under it and save a manifest where the user picks.
    pub(super) fn create_manifest(
        &mut self,
        node: timberstat_filesystem::NodeId,
        algorithm: Algorithm,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(folder) = self.path_of_node(node) else {
            return;
        };
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "checksums".to_owned());
        let suggested = format!("{name}.{}", algorithm.manifest_extension());
        let picked = cx.prompt_for_new_path(&folder, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(out))) = picked.await else {
                return;
            };
            let _ = this.update(cx, |shell, cx| {
                shell.run_manifest_build(folder, out, algorithm, cx)
            });
        })
        .detach();
        cx.notify();
    }

    fn run_manifest_build(
        &mut self,
        folder: PathBuf,
        out: PathBuf,
        algorithm: Algorithm,
        cx: &mut Context<Self>,
    ) {
        let stop = Stop::default();
        self.show_job(
            "Create checksum manifest",
            format!(
                "{} of every file under {}",
                algorithm.label(),
                folder.display()
            ),
            stop.clone(),
            cx,
        );
        let job = cx.background_executor().spawn(async move {
            let built = build_manifest(&folder, algorithm, Some(&out), &stop);
            if built.cancelled {
                return Err(("Stopped. No manifest was written.".to_owned(), Vec::new()));
            }
            let lines: Vec<String> = built
                .failures
                .iter()
                .map(|f| format!("Could not read {}: {}", f.path.display(), f.message))
                .collect();
            if !built.failures.is_empty() {
                return Err((
                    format!(
                        "{} file(s) could not be read, so no manifest was written. A manifest that \
                         leaves files out would later pass a folder it never saw.",
                        built.failures.len()
                    ),
                    lines,
                ));
            }
            if built.manifest.entries.is_empty() {
                return Err(("The folder holds no files.".to_owned(), Vec::new()));
            }
            // The save dialog already asked before replacing an existing file.
            built
                .manifest
                .write(&out, ManifestFormat::default_for(algorithm), true)
                .map_err(|e| (e.to_string(), Vec::new()))?;
            Ok(format!(
                "Wrote {} entries ({}) to {}",
                built.manifest.entries.len(),
                crate::scan::format_bytes(built.bytes),
                out.display()
            ))
        });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| match result {
                Ok(summary) => shell.finish_job(
                    "Checksum manifest saved".into(),
                    true,
                    summary,
                    Vec::new(),
                    cx,
                ),
                Err((summary, lines)) => {
                    shell.finish_job("Manifest not saved".into(), false, summary, lines, cx)
                }
            });
        }));
    }

    /// Palette and menu: pick a manifest file and check the files beside it.
    pub(super) fn verify_manifest_prompt(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Verify checksum manifest".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.pop() else {
                return;
            };
            let _ = this.update(cx, |shell, cx| shell.run_manifest_verify(path, cx));
        })
        .detach();
    }

    fn run_manifest_verify(&mut self, manifest_path: PathBuf, cx: &mut Context<Self>) {
        let stop = Stop::default();
        self.show_job(
            "Verify checksums",
            format!("Reading {}", manifest_path.display()),
            stop.clone(),
            cx,
        );
        let job = cx.background_executor().spawn(async move {
            let manifest = timberstat_hashing::Manifest::read(&manifest_path)
                .map_err(|e| (e.to_string(), Vec::new()))?;
            let base = manifest_path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let report = verify_manifest(&manifest, &base, &stop);
            if report.cancelled {
                return Err((
                    "Stopped before every file was checked.".to_owned(),
                    Vec::new(),
                ));
            }
            let ok = report.count(|s| *s == VerifyStatus::Ok);
            let lines: Vec<String> = report
                .entries
                .iter()
                .filter_map(|e| {
                    let what = match &e.status {
                        VerifyStatus::Ok => return None,
                        VerifyStatus::Mismatch { .. } => "changed".to_owned(),
                        VerifyStatus::Missing => "missing".to_owned(),
                        VerifyStatus::Unreadable(m) => format!("unreadable: {m}"),
                        VerifyStatus::Rejected => "refused (absolute path or ..)".to_owned(),
                    };
                    Some(format!("{}: {what}", e.entry.path))
                })
                .collect();
            Ok((report.all_ok(), ok, report.entries.len(), lines))
        });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| match result {
                Ok((all_ok, ok, total, lines)) => {
                    let summary = if all_ok {
                        format!("All {total} files match the manifest.")
                    } else {
                        format!("{ok} of {total} files match. {} did not.", total - ok)
                    };
                    let title = if all_ok {
                        "Checksums match"
                    } else {
                        "Checksums do not match"
                    };
                    shell.finish_job(title.into(), all_ok, summary, lines, cx)
                }
                Err((summary, lines)) => {
                    shell.finish_job("Verify stopped".into(), false, summary, lines, cx)
                }
            });
        }));
    }

    fn remember_password(&mut self, archive: PathBuf, password: String) {
        self.tools.passwords.insert(archive, password);
    }

    fn known_password(&self, archive: &std::path::Path) -> Option<String> {
        self.tools.passwords.get(archive).cloned()
    }

    fn forget_password(&mut self, archive: &std::path::Path) {
        self.tools.passwords.remove(archive);
    }
}

/// Fills in a session password for an extract the user did not type one for.
fn with_password(options: &ExtractOptions, password: Option<String>) -> ExtractOptions {
    let mut options = options.clone();
    if options.password.is_none() {
        options.password = password;
    }
    options
}
