//! The workspace as a recursive split plane.
//!
//! The panes form a binary tree: every split node cuts its rectangle in two, and every leaf
//! is one widget. Building the tree from a flat set of frames uses guillotine cuts, so the
//! tree can rebuild any tiled layout.
//!
//! Dropping a widget on a pane splits that pane in two and puts the widget in the new half.
//! The widget's old pane collapses, and its space flows into the sibling it leaves behind —
//! the recursive reshuffle a split plane needs.

use crate::workspace::{DropZone, Frame, Placement, WidgetKind};

/// Which way a split cuts its rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    /// Left and right.
    X,
    /// Top and bottom.
    Y,
}

/// A widget and the rectangle it fills.
type Item = (WidgetKind, Frame);
/// The widgets a cut divides.
type Items = Vec<Item>;

/// One node of the split tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A widget filling this rectangle.
    Leaf(WidgetKind),
    /// Two children sharing this rectangle, cut at `ratio`.
    Split {
        axis: SplitAxis,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

/// A workspace as a tree of splits.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitTree {
    pub root: Node,
}

impl SplitTree {
    /// Builds a tree from flat frames. The frames must tile the workspace without gaps.
    pub fn from_placements(placed: &[Placement]) -> Option<SplitTree> {
        if placed.is_empty() {
            return None;
        }
        let mut bounds = Frame::new(1.0, 1.0, 0.0, 0.0);
        for item in placed {
            bounds.x = bounds.x.min(item.frame.x);
            bounds.y = bounds.y.min(item.frame.y);
            bounds.w = bounds.w.max(item.frame.x + item.frame.w);
            bounds.h = bounds.h.max(item.frame.y + item.frame.h);
        }
        bounds.w -= bounds.x;
        bounds.h -= bounds.y;
        let items: Vec<(WidgetKind, Frame)> =
            placed.iter().map(|item| (item.kind, item.frame)).collect();
        Some(SplitTree {
            root: build(items, bounds),
        })
    }

    /// The frames this tree describes, leaves in draw order.
    pub fn to_placements(&self) -> Vec<Placement> {
        let mut out = Vec::new();
        flatten(&self.root, Frame::new(0.0, 0.0, 1.0, 1.0), &mut out);
        out
    }

    /// Puts `dragged` beside `target` by splitting the target's pane in two. The dragged
    /// widget's old pane collapses into its sibling first, so the result still tiles.
    pub fn split_pane(&mut self, dragged: WidgetKind, target: WidgetKind, zone: DropZone) -> bool {
        let Some(root) = remove_leaf(&self.root, dragged) else {
            return false;
        };
        let Ok(root) = insert_beside(root, target, dragged, zone) else {
            return false;
        };
        self.root = root;
        true
    }
}

/// Removes the leaf for `kind`, collapsing the split it leaves empty.
fn remove_leaf(node: &Node, kind: WidgetKind) -> Option<Node> {
    match node {
        Node::Leaf(leaf) => (*leaf != kind).then(|| node.clone()),
        Node::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let first = remove_leaf(first, kind);
            let second = remove_leaf(second, kind);
            match (first, second) {
                (Some(first), Some(second)) => Some(Node::Split {
                    axis: *axis,
                    ratio: *ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                // One side lost its only leaf: the survivor takes the whole rectangle.
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

/// Replaces the leaf for `target` with a split holding the target and `dragged`.
fn insert_beside(
    node: Node,
    target: WidgetKind,
    dragged: WidgetKind,
    zone: DropZone,
) -> Result<Node, ()> {
    match node {
        Node::Leaf(leaf) if leaf == target => {
            let (axis, dragged_first) = match zone {
                DropZone::Left => (SplitAxis::X, true),
                DropZone::Right => (SplitAxis::X, false),
                DropZone::Top => (SplitAxis::Y, true),
                DropZone::Bottom => (SplitAxis::Y, false),
                DropZone::Center => return Err(()),
            };
            let (first, second) = if dragged_first {
                (Node::Leaf(dragged), Node::Leaf(target))
            } else {
                (Node::Leaf(target), Node::Leaf(dragged))
            };
            Ok(Node::Split {
                axis,
                ratio: 0.5,
                first: Box::new(first),
                second: Box::new(second),
            })
        }
        Node::Leaf(_) => Err(()),
        Node::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let first_node = (*first).clone();
            let second_node = (*second).clone();
            if let Ok(new_first) = insert_beside(first_node.clone(), target, dragged, zone) {
                return Ok(Node::Split {
                    axis,
                    ratio,
                    first: Box::new(new_first),
                    second: Box::new(second_node),
                });
            }
            if let Ok(new_second) = insert_beside(second_node, target, dragged, zone) {
                return Ok(Node::Split {
                    axis,
                    ratio,
                    first: Box::new(first_node),
                    second: Box::new(new_second),
                });
            }
            Err(())
        }
    }
}

/// Builds a tree from rectangles by cutting them apart along guillotine lines.
///
/// The frames only choose the cuts — the leaves are what matter, because `to_placements`
/// rebuilds every frame from the tree. So a layout with no clean guillotine cut (a pinwheel,
/// say) still has to keep every widget: the fallback splits the list in half instead.
fn build(items: Vec<(WidgetKind, Frame)>, bounds: Frame) -> Node {
    if items.len() == 1 {
        return Node::Leaf(items[0].0);
    }
    let (axis, line, ratio, first, second) = match best_cut(&items, bounds) {
        Some((axis, line, ratio)) => {
            let mut first = Vec::new();
            let mut second = Vec::new();
            for (kind, frame) in &items {
                let centre = match axis {
                    SplitAxis::X => frame.x + frame.w / 2.0,
                    SplitAxis::Y => frame.y + frame.h / 2.0,
                };
                if centre < line {
                    first.push((*kind, *frame));
                } else {
                    second.push((*kind, *frame));
                }
            }
            (axis, line, ratio, first, second)
        }
        // No clean cut: keep every widget by halving the list.
        None => {
            let (first, second) = halves(&items);
            (SplitAxis::Y, bounds.y + bounds.h / 2.0, 0.5, first, second)
        }
    };
    // A cut that leaves one side empty would drop widgets; halve the list instead.
    let (first, second) = if first.is_empty() || second.is_empty() {
        halves(&items)
    } else {
        (first, second)
    };
    let (first_bounds, second_bounds) = match axis {
        SplitAxis::X => (
            Frame::new(bounds.x, bounds.y, line - bounds.x, bounds.h),
            Frame::new(line, bounds.y, bounds.x + bounds.w - line, bounds.h),
        ),
        SplitAxis::Y => (
            Frame::new(bounds.x, bounds.y, bounds.w, line - bounds.y),
            Frame::new(bounds.x, line, bounds.w, bounds.y + bounds.h - line),
        ),
    };
    Node::Split {
        axis,
        ratio,
        first: Box::new(build(first, first_bounds)),
        second: Box::new(build(second, second_bounds)),
    }
}

/// Splits a list into two non-empty halves, keeping the order.
fn halves(items: &[(WidgetKind, Frame)]) -> (Items, Items) {
    let middle = items.len() / 2;
    (items[..middle].to_vec(), items[middle..].to_vec())
}

/// The clean cut that divides the items most evenly, or `None` when no cut exists.
fn best_cut(items: &[(WidgetKind, Frame)], bounds: Frame) -> Option<(SplitAxis, f32, f32)> {
    let mut best: Option<(SplitAxis, f32, f32, f32)> = None;
    for axis in [SplitAxis::X, SplitAxis::Y] {
        let mut lines: Vec<f32> = items
            .iter()
            .flat_map(|(_, frame)| {
                let (low, high) = match axis {
                    SplitAxis::X => (frame.x, frame.x + frame.w),
                    SplitAxis::Y => (frame.y, frame.y + frame.h),
                };
                [low, high]
            })
            .collect();
        lines.sort_by(f32::total_cmp);
        lines.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        for line in lines {
            let (low, high) = match axis {
                SplitAxis::X => (bounds.x, bounds.x + bounds.w),
                SplitAxis::Y => (bounds.y, bounds.y + bounds.h),
            };
            if line <= low + 1e-4 || line >= high - 1e-4 {
                continue;
            }
            // A cut may not run through the middle of a rectangle.
            let straddles = items.iter().any(|(_, frame)| {
                let (start, end) = match axis {
                    SplitAxis::X => (frame.x, frame.x + frame.w),
                    SplitAxis::Y => (frame.y, frame.y + frame.h),
                };
                start + 1e-4 < line && line < end - 1e-4
            });
            if straddles {
                continue;
            }
            let count = items
                .iter()
                .filter(|(_, frame)| {
                    let centre = match axis {
                        SplitAxis::X => frame.x + frame.w / 2.0,
                        SplitAxis::Y => frame.y + frame.h / 2.0,
                    };
                    centre < line
                })
                .count();
            if count == 0 || count == items.len() {
                continue;
            }
            let balance = count as f32 / items.len() as f32;
            let score = (balance - 0.5).abs();
            if best.as_ref().is_none_or(|(_, _, _, s)| score < *s) {
                let ratio = match axis {
                    SplitAxis::X => (line - bounds.x) / bounds.w,
                    SplitAxis::Y => (line - bounds.y) / bounds.h,
                };
                best = Some((axis, line, ratio, score));
            }
        }
    }
    best.map(|(axis, line, ratio, _)| (axis, line, ratio))
}

/// Writes each leaf's frame as it walks the tree.
fn flatten(node: &Node, bounds: Frame, out: &mut Vec<Placement>) {
    match node {
        Node::Leaf(kind) => out.push(Placement {
            kind: *kind,
            frame: bounds,
        }),
        Node::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let (first_bounds, second_bounds) = match axis {
                SplitAxis::X => (
                    Frame::new(bounds.x, bounds.y, bounds.w * ratio, bounds.h),
                    Frame::new(
                        bounds.x + bounds.w * ratio,
                        bounds.y,
                        bounds.w * (1.0 - ratio),
                        bounds.h,
                    ),
                ),
                SplitAxis::Y => (
                    Frame::new(bounds.x, bounds.y, bounds.w, bounds.h * ratio),
                    Frame::new(
                        bounds.x,
                        bounds.y + bounds.h * ratio,
                        bounds.w,
                        bounds.h * (1.0 - ratio),
                    ),
                ),
            };
            flatten(first, first_bounds, out);
            flatten(second, second_bounds, out);
        }
    }
}

#[cfg(test)]
#[path = "split_plane_tests.rs"]
mod tests;
