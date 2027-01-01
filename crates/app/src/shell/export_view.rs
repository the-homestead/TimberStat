//! Exports the items a sunburst or treemap draws for the focused folder as CSV. The rows come
//! from the same layout the graph paints, so the file matches what is on screen. The user picks
//! where the file goes; the scanned data is only read.

use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;
use timberstat_filesystem::{EntryKind, FileTree, NodeId};

use super::{Shell, rings, treemap};
use crate::{
    explore::{self, Basis},
    partition::Algorithm,
    tiles::{self, Tile},
};

/// One exported item: its depth in the graph, what it is, and its size and share.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ViewRow {
    pub(super) depth: u32,
    pub(super) path: String,
    pub(super) is_dir: bool,
    pub(super) bytes: u64,
    pub(super) share: f64,
}

impl Shell {
    /// Asks where to save, writes the rows the `kind` graph draws for the focused folder there
    /// as CSV, and reports the outcome in the status bar. Nothing is scanned.
    pub fn export_view(&mut self, kind: WidgetKind, cx: &mut Context<Self>) {
        let Some((label, rows)) = self.view_export_rows(kind) else {
            self.export_note = Some("nothing to export: scan a drive first".to_string());
            cx.notify();
            return;
        };
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        let name = format!("timberstat-{label}-{stamp}.csv");
        let folder = self.log_dir.join("exports");
        if let Err(error) = fs::create_dir_all(&folder) {
            // The dialog still opens, just not in this folder.
            tracing::warn!(%error, path = %folder.display(), "could not create export folder");
        }
        // The rows are taken now, so the file matches what was on screen at the click.
        let picked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let note = match picked.await {
                Ok(Ok(Some(path))) => write_csv(&path, &rows),
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    tracing::warn!(%error, "save dialog failed");
                    format!("export failed: {error}")
                }
            };
            let _ = this.update(cx, |shell, cx| {
                shell.export_note = Some(note);
                cx.notify();
            });
        })
        .detach();
    }

    /// The label for the file name and the rows of one graph. `None` without a scan.
    fn view_export_rows(&self, kind: WidgetKind) -> Option<(String, Vec<ViewRow>)> {
        let files = self.tree.as_deref()?;
        let (label, rows) = match kind {
            WidgetKind::Sunburst => (
                "sunburst",
                sunburst_rows(files, self.focus, self.basis, self.rings_now()),
            ),
            _ => (
                kind.name(),
                treemap_rows(
                    files,
                    self.focus,
                    self.basis,
                    treemap::algorithm_for(kind),
                    self.depth_now(),
                ),
            ),
        };
        Some((format!("{label}-{}", file_slug(files, self.focus)), rows))
    }
}

fn write_csv(path: &Path, rows: &[ViewRow]) -> String {
    match fs::write(path, to_csv(rows)) {
        Ok(()) => {
            tracing::info!(rows = rows.len(), path = %path.display(), "exported visualization");
            format!("exported {} rows to {}", rows.len(), path.display())
        }
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "visualization export failed");
            format!("export failed: {error}")
        }
    }
}

/// The arcs the sunburst draws, one row each, with the depth of the ring they sit in.
fn sunburst_rows(files: &FileTree, focus: NodeId, basis: Basis, levels: u32) -> Vec<ViewRow> {
    let total = explore::bytes_of(files, focus, basis);
    rings::sunburst_arcs(files, focus, basis, levels)
        .iter()
        .filter_map(|arc| item_row(files, arc.item, arc.depth, total, basis))
        .collect()
}

fn item_row(
    files: &FileTree,
    node: NodeId,
    depth: u32,
    total: u64,
    basis: Basis,
) -> Option<ViewRow> {
    let entry = files.node(node)?;
    let bytes = explore::bytes_of(files, node, basis);
    Some(ViewRow {
        depth,
        path: files.path_of(node)?.display().to_string(),
        is_dir: entry.kind() == EntryKind::Directory,
        bytes,
        share: if total > 0 {
            bytes as f64 * 100.0 / total as f64
        } else {
            0.0
        },
    })
}

/// Every tile the treemap draws, parents before their children.
fn treemap_rows(
    files: &FileTree,
    focus: NodeId,
    basis: Basis,
    algorithm: Algorithm,
    depth: u32,
) -> Vec<ViewRow> {
    let drawn = tiles::nested(files, focus, 1.0, treemap::limits(basis, algorithm, depth));
    let mut out = Vec::new();
    push_tiles(files, &drawn, 1, &mut out);
    out
}

fn push_tiles(files: &FileTree, drawn: &[Tile], depth: u32, out: &mut Vec<ViewRow>) {
    for tile in drawn {
        if let Some(path) = files.path_of(tile.node) {
            // A folded tile stands for many small items inside the folder its node names.
            let path = if tile.more > 0 {
                path.join(format!("({} more items)", tile.more))
            } else {
                path
            };
            out.push(ViewRow {
                depth,
                path: path.display().to_string(),
                is_dir: tile.is_dir,
                bytes: tile.bytes,
                share: tile.share * 100.0,
            });
        }
        push_tiles(files, &tile.children, depth + 1, out);
    }
}

/// The CSV document: a header line, then one line per row.
pub(super) fn to_csv(rows: &[ViewRow]) -> String {
    let mut out = String::from("depth,kind,bytes,share_percent,path\n");
    for row in rows {
        let kind = if row.is_dir { "folder" } else { "file" };
        out.push_str(&format!(
            "{},{},{},{:.2},{}\n",
            row.depth,
            kind,
            row.bytes,
            row.share,
            csv_cell(&row.path)
        ));
    }
    out
}

/// One CSV cell. It is quoted when it holds a separator, quote or line break, and gets a
/// leading apostrophe when it starts with a character a spreadsheet reads as a formula.
pub(super) fn csv_cell(value: &str) -> String {
    let guarded = if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// The focused folder's name, reduced to letters, digits and dashes, for the file name.
fn file_slug(files: &FileTree, focus: NodeId) -> String {
    let name = files
        .name(focus)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let slug: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(32)
        .collect();
    if slug.is_empty() {
        "root".to_string()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    // Named imports only: a glob import of gpui_kit shadows the `#[test]` attribute.
    use super::{ViewRow, csv_cell, to_csv};

    #[test]
    fn plain_cell_is_unchanged() {
        assert_eq!(csv_cell(r"C:\Games\big"), r"C:\Games\big");
    }

    #[test]
    fn separator_and_quote_force_quoting() {
        assert_eq!(csv_cell("a,\"b\""), "\"a,\"\"b\"\"\"");
    }

    #[test]
    fn formula_start_is_guarded() {
        assert_eq!(csv_cell("=HYPERLINK(x)"), "'=HYPERLINK(x)");
    }

    #[test]
    fn csv_has_header_then_one_line_per_row() {
        let rows = vec![ViewRow {
            depth: 1,
            path: "C:/a,b".to_string(),
            is_dir: true,
            bytes: 2048,
            share: 12.5,
        }];
        assert_eq!(
            to_csv(&rows),
            "depth,kind,bytes,share_percent,path\n1,folder,2048,12.50,\"C:/a,b\"\n"
        );
    }
}
