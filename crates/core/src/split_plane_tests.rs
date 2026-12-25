use super::*;
use crate::layout_resize::is_tiled;
use crate::workspace::WorkspaceLayout;

fn default_layout() -> WorkspaceLayout {
    WorkspaceLayout::six_panels()
}

fn tiled(tree: &SplitTree) -> bool {
    let layout = WorkspaceLayout {
        widgets: tree.to_placements(),
    };
    is_tiled(&layout)
}

#[test]
fn a_rebuilt_tree_tiles_the_workspace() {
    let base = default_layout();
    let tree = SplitTree::from_placements(&base.widgets).expect("a tree");
    let out = tree.to_placements();
    assert_eq!(out.len(), base.widgets.len());
    let layout = WorkspaceLayout { widgets: out };
    assert!(is_tiled(&layout), "{layout:?}");
}

/// True when two frames share an edge and overlap along the other axis.
fn touches(a: Frame, b: Frame) -> bool {
    let vertical = (a.x + a.w - b.x).abs() < 1e-3 || (b.x + b.w - a.x).abs() < 1e-3;
    let horizontal = (a.y + a.h - b.y).abs() < 1e-3 || (b.y + b.h - a.y).abs() < 1e-3;
    let overlap_y = a.y < b.y + b.h - 1e-3 && b.y < a.y + a.h - 1e-3;
    let overlap_x = a.x < b.x + b.w - 1e-3 && b.x < a.x + a.w - 1e-3;
    (vertical && overlap_y) || (horizontal && overlap_x)
}

fn frame_of(tree: &SplitTree, kind: WidgetKind) -> Frame {
    tree.to_placements()
        .iter()
        .find(|placed| placed.kind == kind)
        .expect("widget is placed")
        .frame
}

#[test]
fn splitting_a_pane_keeps_the_workspace_tiled_and_puts_the_widget_beside_it() {
    let base = default_layout();
    let mut tree = SplitTree::from_placements(&base.widgets).expect("a tree");
    assert!(tree.split_pane(WidgetKind::Pie, WidgetKind::Summary, DropZone::Left));
    assert!(tiled(&tree));
    let pie = frame_of(&tree, WidgetKind::Pie);
    let summary = frame_of(&tree, WidgetKind::Summary);
    assert!(
        touches(pie, summary),
        "pie {pie:?} is not beside {summary:?}"
    );
}

#[test]
fn no_drop_ever_duplicates_a_widget() {
    let base = default_layout();
    for dragged in WidgetKind::ALL {
        if base.frame(dragged).is_none() {
            continue;
        }
        for target in WidgetKind::ALL {
            if dragged == target || base.frame(target).is_none() {
                continue;
            }
            for zone in [
                DropZone::Left,
                DropZone::Right,
                DropZone::Top,
                DropZone::Bottom,
            ] {
                let mut tree = SplitTree::from_placements(&base.widgets).expect("a tree");
                assert!(
                    tree.split_pane(dragged, target, zone),
                    "{dragged:?} onto {target:?} {zone:?} failed: {:?}",
                    tree.to_placements()
                );
                let out = tree.to_placements();
                assert_eq!(
                    out.len(),
                    base.widgets.len(),
                    "{dragged:?} onto {target:?} {zone:?} changed the widget count"
                );
                let mut kinds: Vec<WidgetKind> = out.iter().map(|placed| placed.kind).collect();
                kinds.sort_by_key(|kind| kind.name());
                let mut unique = kinds.clone();
                unique.dedup();
                assert_eq!(
                    kinds, unique,
                    "{dragged:?} onto {target:?} {zone:?} duplicated a widget"
                );
            }
        }
    }
}

#[test]
fn the_vacated_pane_collapses_into_its_sibling() {
    let base = default_layout();
    let mut tree = SplitTree::from_placements(&base.widgets).expect("a tree");
    let before = frame_of(&tree, WidgetKind::Pie);
    assert!(tree.split_pane(WidgetKind::Pie, WidgetKind::Summary, DropZone::Top));
    assert!(tiled(&tree));
    let after = frame_of(&tree, WidgetKind::Pie);
    assert!(
        (after.y - before.y).abs() > 1e-3 || (after.x - before.x).abs() > 1e-3,
        "the pie still sits in its old pane"
    );
}
