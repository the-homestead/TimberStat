//! The Properties dialog: what the disk says about one entry right now (not only what the scan
//! recorded), and checksums computed on request in one read of the file.

use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use gpui_kit::*;
use timberstat_filesystem::{EntryKind, NodeId};
use timberstat_hashing::{Algorithm, Digest, hash_file};

use super::{Shell, Stop};
use crate::explore::{Basis, allocated_of, bytes_of};

pub(in crate::shell) struct Props {
    pub name: String,
    pub path: PathBuf,
    pub is_file: bool,
    /// `Label`, `value` rows, in display order.
    pub rows: Vec<(&'static str, String)>,
    /// Algorithms ticked for the next checksum run.
    pub algorithms: Vec<Algorithm>,
    pub digests: Vec<Digest>,
    pub hashing: bool,
    pub hash_error: Option<String>,
    pub stop: Stop,
}

impl Shell {
    /// Context menu "Properties…".
    pub(in crate::shell) fn open_properties(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(path) = self.path_of_node(node) else {
            return;
        };
        let Some(tree) = self.tree.as_deref() else {
            return;
        };
        let Some(entry) = tree.node(node) else {
            return;
        };
        let logical = bytes_of(tree, node, Basis::Logical);
        let name = tree
            .name(node)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut rows = vec![
            ("Name", name.clone()),
            (
                "Location",
                path.parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            ),
            ("Type", kind_label(entry.kind()).to_owned()),
            (
                "Size (scan)",
                format!("{} ({} bytes)", crate::scan::format_bytes(logical), logical),
            ),
            (
                "Allocated (scan)",
                allocated_of(tree, node).map_or_else(
                    || "not recorded by this scan".to_owned(),
                    crate::scan::format_bytes,
                ),
            ),
        ];
        if entry.kind() == EntryKind::Directory {
            let (files, folders) = count_below(self.tree.as_deref(), node);
            rows.push((
                "Contains (scan)",
                format!("{files} files, {folders} folders"),
            ));
        }
        rows.extend(disk_rows(&path));
        self.tools.props = Some(Props {
            name,
            is_file: entry.kind() == EntryKind::File,
            path,
            rows,
            algorithms: vec![Algorithm::Sha256],
            digests: Vec::new(),
            hashing: false,
            hash_error: None,
            stop: Stop::default(),
        });
        cx.notify();
    }

    pub(in crate::shell) fn toggle_props_algorithm(
        &mut self,
        algorithm: Algorithm,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(props) = self.tools.props.as_mut() {
            props.algorithms.retain(|a| *a != algorithm);
            if on {
                props.algorithms.push(algorithm);
                props
                    .algorithms
                    .sort_by_key(|a| Algorithm::ALL.iter().position(|b| b == a));
            }
            cx.notify();
        }
    }

    /// Hashes the file with every ticked algorithm, reading it once.
    pub(in crate::shell) fn compute_props_checksums(&mut self, cx: &mut Context<Self>) {
        let Some(props) = self.tools.props.as_mut() else {
            return;
        };
        if props.hashing || props.algorithms.is_empty() || !props.is_file {
            return;
        }
        props.hashing = true;
        props.hash_error = None;
        props.digests.clear();
        props.stop = Stop::default();
        let stop = props.stop.clone();
        let path = props.path.clone();
        let algorithms = props.algorithms.clone();
        let job = cx
            .background_executor()
            .spawn(async move { hash_file(&path, &algorithms, &stop) });
        self.tools.hash_task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(props) = shell.tools.props.as_mut() {
                    props.hashing = false;
                    match result {
                        Ok(Some((_, digests))) => props.digests = digests,
                        Ok(None) => props.hash_error = Some("Stopped.".into()),
                        Err(error) => props.hash_error = Some(error.to_string()),
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(in crate::shell) fn stop_props_checksums(&mut self, cx: &mut Context<Self>) {
        if let Some(props) = self.tools.props.as_ref() {
            props.stop.stop();
        }
        cx.notify();
    }

    pub(in crate::shell) fn copy_text_to_clipboard(
        &mut self,
        text: String,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

fn kind_label(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::File => "File",
        EntryKind::Directory => "Folder",
        EntryKind::Symlink => "Symbolic link",
        _ => "Other",
    }
}

fn count_below(tree: Option<&timberstat_filesystem::FileTree>, node: NodeId) -> (u64, u64) {
    let Some(tree) = tree else {
        return (0, 0);
    };
    let (mut files, mut folders) = (0_u64, 0_u64);
    let mut stack = vec![node];
    while let Some(next) = stack.pop() {
        for child in tree.children(next) {
            match tree.node(child).map(|e| e.kind()) {
                Some(EntryKind::Directory) => {
                    folders += 1;
                    stack.push(child);
                }
                Some(_) => files += 1,
                None => {}
            }
        }
    }
    (files, folders)
}

/// Facts read from the disk now. A failure is shown as a row, never hidden.
fn disk_rows(path: &Path) -> Vec<(&'static str, String)> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) => return vec![("On disk now", format!("could not be read: {error}"))],
    };
    let mut rows = Vec::new();
    // A folder's own entry says nothing about what it holds.
    if !meta.is_dir() {
        rows.push(("Size on disk now", format!("{} bytes", meta.len())));
    }
    let time = |value: std::io::Result<SystemTime>| match value {
        Ok(time) => format_time(time),
        Err(_) => "not available on this file system".to_owned(),
    };
    rows.push(("Created", time(meta.created())));
    rows.push(("Modified", time(meta.modified())));
    rows.push(("Accessed", time(meta.accessed())));
    rows.push(("Attributes", attributes(&meta)));
    rows.extend(platform_rows(&meta));
    rows
}

/// `YYYY-MM-DD HH:MM:SS UTC`.
fn format_time(time: SystemTime) -> String {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => crate::copy_text::format_utc(since.as_secs() as i64),
        Err(_) => "before 1970".to_owned(),
    }
}

#[cfg(windows)]
fn attributes(meta: &std::fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    let bits = meta.file_attributes();
    let names = [
        (0x1, "read-only"),
        (0x2, "hidden"),
        (0x4, "system"),
        (0x20, "archive"),
        (0x100, "temporary"),
        (0x200, "sparse"),
        (0x400, "reparse point"),
        (0x800, "compressed"),
        (0x1000, "offline"),
        (0x2000, "not content indexed"),
        (0x4000, "encrypted"),
        (0x40_0000, "cloud placeholder (recall on open)"),
    ];
    let set: Vec<&str> = names
        .iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    if set.is_empty() {
        "none".to_owned()
    } else {
        set.join(", ")
    }
}

#[cfg(not(windows))]
fn attributes(meta: &std::fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    format!("mode {:o}", meta.permissions().mode() & 0o7777)
}

#[cfg(windows)]
fn platform_rows(_meta: &std::fs::Metadata) -> Vec<(&'static str, String)> {
    Vec::new()
}

#[cfg(not(windows))]
fn platform_rows(meta: &std::fs::Metadata) -> Vec<(&'static str, String)> {
    use std::os::unix::fs::MetadataExt;
    vec![
        ("Owner", format!("uid {} / gid {}", meta.uid(), meta.gid())),
        ("Hard links", meta.nlink().to_string()),
        ("Device / inode", format!("{} / {}", meta.dev(), meta.ino())),
    ]
}
