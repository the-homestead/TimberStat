//! The visualization workspace: which widgets are shown, and where each one sits.
//!
//! A widget is a movable, resizable panel in the content area. Frames are fractions of the
//! workspace (0.0 to 1.0), so a saved layout keeps its proportions when the window is resized.
//! Minimum sizes in pixels are the app's business; this module only keeps frames inside the
//! workspace and above `MIN_SIZE`, so a hand-edited file cannot produce an empty widget.
//!
//! Widgets tile the workspace: together they cover it with no gaps and no overlaps (see
//! `layout_resize`). Nothing here depends on GPUI.

pub mod direct;
pub mod saved;

use serde::{Deserialize, Serialize};

/// Smallest width or height a frame may have, as a fraction of the workspace. The app enforces
/// a larger minimum in pixels while the user drags; this bound only guards loaded files.
pub const MIN_SIZE: f32 = 0.05;

/// The widgets the content area can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    /// The folder tree with its status line and search matches.
    Tree,
    /// Scan progress, or the result of the last scan.
    Summary,
    /// File types under the focused folder: size, share and file count per extension.
    Extensions,
    Treemap,
    Sunburst,
    Pie,
    /// Byte-verified duplicate groups, with reclaimable space and per-file actions.
    Duplicates,
    /// Saved snapshots of the scanned folder: diff of two, changes, folder growth, trend.
    Compare,
    /// Read-only browser over one archive: folders, sizes and compression ratios.
    Archive,
    /// Developer storage: repositories, build output, caches and virtual environments.
    DevStorage,
    /// The focused folder's children as slices of a strip, alternating direction by depth.
    SliceDice,
    /// The focused folder's children split in halves by size, cut along the longer side.
    BinaryTreemap,
    /// The focused folder's tree as depth rows, each box as wide as its share.
    Icicle,
    /// The focused folder's tree as nested circles, area tracking size.
    CirclePacking,
    /// The focused folder's largest children against file age, bytes per cell.
    Heatmap,
    /// Bytes by the month files were last modified.
    Timeline,
    /// Bytes by file category and size class, and the largest files.
    Composition,
    /// The largest files under the focused folder at any depth, ranked.
    LargestFiles,
}

impl WidgetKind {
    /// Every kind, in the order the View menu lists them.
    pub const ALL: [WidgetKind; 18] = [
        WidgetKind::Tree,
        WidgetKind::Summary,
        WidgetKind::Extensions,
        WidgetKind::Treemap,
        WidgetKind::Sunburst,
        WidgetKind::Pie,
        WidgetKind::Duplicates,
        WidgetKind::Compare,
        WidgetKind::Archive,
        WidgetKind::DevStorage,
        WidgetKind::SliceDice,
        WidgetKind::BinaryTreemap,
        WidgetKind::Icicle,
        WidgetKind::CirclePacking,
        WidgetKind::Heatmap,
        WidgetKind::Timeline,
        WidgetKind::Composition,
        WidgetKind::LargestFiles,
    ];

    /// The title shown in the widget header and the View menu.
    pub fn title(self) -> &'static str {
        match self {
            Self::Tree => "Folder tree",
            Self::Summary => "Summary",
            Self::Extensions => "Extensions",
            Self::Treemap => "Treemap",
            Self::Sunburst => "Sunburst",
            Self::Pie => "Pie",
            Self::Duplicates => "Duplicates",
            Self::Compare => "Scan comparison",
            Self::Archive => "Archive browser",
            Self::DevStorage => "Developer storage",
            Self::SliceDice => "Slice and dice",
            Self::BinaryTreemap => "Binary treemap",
            Self::Icicle => "Icicle",
            Self::CirclePacking => "Circle packing",
            Self::Heatmap => "Age heatmap",
            Self::Timeline => "Modification timeline",
            Self::Composition => "Storage composition",
            Self::LargestFiles => "Largest files",
        }
    }

    /// The name serde writes for this kind. Stable: it is the saved key, and also an element id.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Summary => "summary",
            Self::Extensions => "extensions",
            Self::Treemap => "treemap",
            Self::Sunburst => "sunburst",
            Self::Pie => "pie",
            Self::Duplicates => "duplicates",
            Self::Compare => "compare",
            Self::Archive => "archive",
            Self::DevStorage => "dev_storage",
            Self::SliceDice => "slice_dice",
            Self::BinaryTreemap => "binary_treemap",
            Self::Icicle => "icicle",
            Self::CirclePacking => "circle_packing",
            Self::Heatmap => "heatmap",
            Self::Timeline => "timeline",
            Self::Composition => "composition",
            Self::LargestFiles => "largest_files",
        }
    }

    /// Where the widget goes when it is added back and no layout says otherwise.
    pub fn default_frame(self) -> Frame {
        match self {
            Self::Tree => Frame::new(0.0, 0.0, 0.40, 1.0),
            Self::Summary => Frame::new(0.40, 0.0, 0.30, 0.20),
            Self::Extensions => Frame::new(0.70, 0.0, 0.30, 0.20),
            Self::Treemap => Frame::new(0.40, 0.20, 0.60, 0.50),
            Self::Sunburst => Frame::new(0.40, 0.70, 0.30, 0.30),
            Self::Pie => Frame::new(0.70, 0.70, 0.30, 0.30),
            Self::Duplicates => Frame::new(0.70, 0.20, 0.30, 0.50),
            Self::Compare => Frame::new(0.40, 0.20, 0.60, 0.50),
            Self::Archive => Frame::new(0.20, 0.20, 0.40, 0.60),
            Self::DevStorage => Frame::new(0.70, 0.20, 0.30, 0.50),
            Self::SliceDice => Frame::new(0.40, 0.20, 0.60, 0.50),
            Self::BinaryTreemap => Frame::new(0.40, 0.20, 0.60, 0.50),
            Self::Icicle => Frame::new(0.40, 0.20, 0.60, 0.50),
            Self::CirclePacking => Frame::new(0.40, 0.20, 0.60, 0.50),
            Self::Heatmap => Frame::new(0.40, 0.20, 0.60, 0.50),
            Self::Timeline => Frame::new(0.70, 0.20, 0.30, 0.50),
            Self::Composition => Frame::new(0.70, 0.20, 0.30, 0.50),
            Self::LargestFiles => Frame::new(0.40, 0.20, 0.60, 0.50),
        }
    }
}

/// A rectangle as fractions of the workspace: `x` and `y` are the top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Where a dragged widget is dropped inside the target widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropZone {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

impl DropZone {
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Center => "center",
        }
    }
}

/// Which sides of a frame a resize drag moves. A corner moves two sides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    pub const LEFT: Self = Self {
        left: true,
        right: false,
        top: false,
        bottom: false,
    };
    pub const RIGHT: Self = Self {
        left: false,
        right: true,
        top: false,
        bottom: false,
    };
    pub const TOP: Self = Self {
        left: false,
        right: false,
        top: true,
        bottom: false,
    };
    pub const BOTTOM: Self = Self {
        left: false,
        right: false,
        top: false,
        bottom: true,
    };
}

impl Frame {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Moves the frame by a fraction of the workspace, keeping it inside.
    pub fn moved(self, dx: f32, dy: f32) -> Self {
        let x = (self.x + dx).max(0.0).min(1.0 - self.w);
        let y = (self.y + dy).max(0.0).min(1.0 - self.h);
        Self { x, y, ..self }
    }

    /// Moves the sides named in `edges` by a fraction of the workspace. A side stops at the
    /// workspace border and at `min_w` or `min_h` from the opposite side.
    pub fn resized(self, edges: Edges, dx: f32, dy: f32, min_w: f32, min_h: f32) -> Self {
        let (mut left, mut right) = (self.x, self.x + self.w);
        let (mut top, mut bottom) = (self.y, self.y + self.h);
        if edges.left {
            left = (left + dx).max(0.0).min(right - min_w);
        }
        if edges.right {
            right = (right + dx).max(left + min_w).min(1.0);
        }
        if edges.top {
            top = (top + dy).max(0.0).min(bottom - min_h);
        }
        if edges.bottom {
            bottom = (bottom + dy).max(top + min_h).min(1.0);
        }
        Self {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        }
    }

    /// Returns the frame pulled inside the workspace, with each side at least `MIN_SIZE`.
    /// A non-finite value falls back to `fallback`.
    fn sanitized(self, fallback: Frame) -> Self {
        let finite = [self.x, self.y, self.w, self.h]
            .iter()
            .all(|value| value.is_finite());
        if !finite {
            return fallback;
        }
        let w = self.w.clamp(MIN_SIZE, 1.0);
        let h = self.h.clamp(MIN_SIZE, 1.0);
        Self {
            x: keep_inside(self.x, w),
            y: keep_inside(self.y, h),
            w,
            h,
        }
    }
}

/// Moves `start` back so that `start + size` does not pass the workspace edge. A start that is
/// already inside is returned unchanged, so a value stored exactly stays exact.
fn keep_inside(start: f32, size: f32) -> f32 {
    let limit = 1.0 - size;
    if start > limit + 1e-6 {
        limit.max(0.0)
    } else {
        start.max(0.0)
    }
}

/// One shown widget and its frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub kind: WidgetKind,
    pub frame: Frame,
}

/// The shown widgets, in stacking order (last is in front).
///
/// Deserialization drops entries whose kind this build does not know, keeps only the first
/// entry for each kind, and pulls every frame inside the workspace. A file written by a newer
/// build therefore loads with the widgets this build understands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawLayout")]
pub struct WorkspaceLayout {
    pub widgets: Vec<Placement>,
}

#[derive(Deserialize)]
struct RawLayout {
    widgets: Vec<RawPlacement>,
}

#[derive(Deserialize)]
struct RawPlacement {
    kind: String,
    frame: Frame,
}

impl From<RawLayout> for WorkspaceLayout {
    fn from(raw: RawLayout) -> Self {
        let mut widgets: Vec<Placement> = Vec::new();
        for entry in raw.widgets {
            let Some(kind) = kind_from_name(&entry.kind) else {
                continue;
            };
            if widgets.iter().any(|placed| placed.kind == kind) {
                continue;
            }
            widgets.push(Placement {
                kind,
                frame: entry.frame.sanitized(kind.default_frame()),
            });
        }
        // A saved layout may overlap (older builds did not prevent it). Push apart; if that
        // cannot fit, use the default layout.
        crate::layout_resize::settle(&Self { widgets }).unwrap_or_default()
    }
}

fn kind_from_name(name: &str) -> Option<WidgetKind> {
    WidgetKind::ALL.into_iter().find(|kind| kind.name() == name)
}

impl Default for WorkspaceLayout {
    /// The folder tree on the left, the summary at the top right and the treemap below it.
    fn default() -> Self {
        let place = |kind, frame| Placement { kind, frame };
        Self {
            widgets: vec![
                place(WidgetKind::Tree, WidgetKind::Tree.default_frame()),
                place(WidgetKind::Summary, Frame::new(0.40, 0.0, 0.60, 0.30)),
                place(WidgetKind::Treemap, Frame::new(0.40, 0.30, 0.60, 0.70)),
            ],
        }
    }
}

impl WorkspaceLayout {
    /// The tree, summary, extensions and three charts, tiled: a busy layout for the tests.
    #[cfg(test)]
    pub(crate) fn six_panels() -> Self {
        let kinds = [
            WidgetKind::Tree,
            WidgetKind::Summary,
            WidgetKind::Extensions,
            WidgetKind::Treemap,
            WidgetKind::Sunburst,
            WidgetKind::Pie,
        ];
        Self {
            widgets: kinds
                .into_iter()
                .map(|kind| Placement {
                    kind,
                    frame: kind.default_frame(),
                })
                .collect(),
        }
    }

    /// The frame of a shown widget, or `None` if it is hidden.
    pub fn frame(&self, kind: WidgetKind) -> Option<Frame> {
        self.widgets
            .iter()
            .find(|placed| placed.kind == kind)
            .map(|placed| placed.frame)
    }

    pub fn is_shown(&self, kind: WidgetKind) -> bool {
        self.frame(kind).is_some()
    }

    /// Adds a hidden widget by splitting the largest shown widget. Returns false if it was shown.
    pub fn show(&mut self, kind: WidgetKind) -> bool {
        if self.is_shown(kind) {
            return false;
        }
        *self = crate::layout_resize::add_widget(self, kind);
        true
    }

    /// Removes a widget and gives its space to its neighbours. Returns false if it was hidden.
    pub fn hide(&mut self, kind: WidgetKind) -> bool {
        if !self.is_shown(kind) {
            return false;
        }
        *self = crate::layout_resize::remove_widget(self, kind);
        true
    }

    /// Brings a shown widget to the front.
    pub fn raise(&mut self, kind: WidgetKind) {
        if let Some(index) = self.widgets.iter().position(|placed| placed.kind == kind) {
            let placed = self.widgets.remove(index);
            self.widgets.push(placed);
        }
    }

    /// Sets the frame of a shown widget. Hidden widgets are left alone.
    pub fn set_frame(&mut self, kind: WidgetKind, frame: Frame) {
        if let Some(placed) = self.widgets.iter_mut().find(|placed| placed.kind == kind) {
            placed.frame = frame.sanitized(kind.default_frame());
        }
    }

    /// Puts every widget back at its default frame, all shown, in the default order.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests;
