use super::*;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn move_stops_at_the_workspace_border() {
    let frame = Frame::new(0.5, 0.5, 0.4, 0.4).moved(0.3, -0.9);
    assert!(close(frame.x, 0.6), "x {}", frame.x);
    assert!(close(frame.y, 0.0), "y {}", frame.y);
    assert!(close(frame.w, 0.4) && close(frame.h, 0.4));
}

#[test]
fn right_and_bottom_edges_grow_and_stop_at_the_border() {
    let frame = Frame::new(0.1, 0.1, 0.3, 0.3);
    let grown = frame.resized(Edges::RIGHT, 0.2, 0.2, MIN_SIZE, MIN_SIZE);
    assert!(close(grown.w, 0.5) && close(grown.h, 0.3), "{grown:?}");
    let clipped = frame.resized(Edges::BOTTOM, 0.0, 5.0, MIN_SIZE, MIN_SIZE);
    assert!(close(clipped.y, 0.1) && close(clipped.h, 0.9));
}

#[test]
fn left_edge_keeps_the_minimum_width_and_the_right_side_in_place() {
    let frame = Frame::new(0.2, 0.0, 0.3, 1.0);
    let shrunk = frame.resized(Edges::LEFT, 0.5, 0.0, 0.1, MIN_SIZE);
    assert!(close(shrunk.x + shrunk.w, 0.5), "right side moved");
    assert!(close(shrunk.w, 0.1), "width {}", shrunk.w);
}

#[test]
fn corner_moves_two_sides_at_once() {
    let corner = Edges {
        left: false,
        right: true,
        top: false,
        bottom: true,
    };
    let frame = Frame::new(0.0, 0.0, 0.5, 0.5).resized(corner, 0.1, -0.2, MIN_SIZE, MIN_SIZE);
    assert!(close(frame.x, 0.0) && close(frame.y, 0.0));
    assert!(close(frame.w, 0.6) && close(frame.h, 0.3));
}

#[test]
fn show_hide_and_raise_keep_one_entry_per_kind() {
    let mut layout = WorkspaceLayout::six_panels();
    assert!(layout.hide(WidgetKind::Pie));
    assert!(!layout.hide(WidgetKind::Pie));
    assert!(!layout.is_shown(WidgetKind::Pie));
    assert!(layout.show(WidgetKind::Pie));
    assert!(!layout.show(WidgetKind::Pie));
    layout.raise(WidgetKind::Tree);
    assert_eq!(
        layout.widgets.last().map(|p| p.kind),
        Some(WidgetKind::Tree)
    );
    let mut shown: Vec<&str> = layout.widgets.iter().map(|p| p.kind.name()).collect();
    shown.sort_unstable();
    assert_eq!(
        shown,
        [
            "extensions",
            "pie",
            "summary",
            "sunburst",
            "tree",
            "treemap"
        ]
    );
}

#[test]
fn the_default_layout_is_tree_left_summary_top_right_and_treemap_below() {
    let layout = WorkspaceLayout::default();
    assert_eq!(layout.widgets.len(), 3);
    let frame = |kind| layout.frame(kind).expect("shown by default");
    let (tree, summary, treemap) = (
        frame(WidgetKind::Tree),
        frame(WidgetKind::Summary),
        frame(WidgetKind::Treemap),
    );
    assert!(close(tree.x, 0.0) && close(tree.h, 1.0));
    assert!(close(summary.x, tree.w) && close(summary.y, 0.0));
    assert!(close(treemap.x, tree.w) && close(treemap.y, summary.h));
    assert!(close(summary.x + summary.w, 1.0) && close(treemap.y + treemap.h, 1.0));
}

#[test]
fn plain_names_match_what_serde_writes() {
    for kind in WidgetKind::ALL {
        let written = serde_json::to_string(&kind).expect("serialize kind");
        assert_eq!(written, format!("\"{}\"", kind.name()));
    }
}

#[test]
fn round_trip_through_json_keeps_the_layout() {
    let layout = WorkspaceLayout::default();
    let json = serde_json::to_string(&layout).expect("serialize");
    let back: WorkspaceLayout = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, layout);
}

#[test]
fn loading_drops_unknown_and_duplicate_kinds_and_fixes_frames() {
    let json = r#"{"widgets":[
        {"kind":"future_panel","frame":{"x":0,"y":0,"w":0.5,"h":0.5}},
        {"kind":"pie","frame":{"x":0.9,"y":0.9,"w":0.5,"h":0.5}},
        {"kind":"pie","frame":{"x":0,"y":0,"w":0.1,"h":0.1}},
        {"kind":"tree","frame":{"x":0,"y":0,"w":0.01,"h":0.2}}
    ]}"#;
    let layout: WorkspaceLayout = serde_json::from_str(json).expect("deserialize");
    assert_eq!(layout.widgets.len(), 2);
    assert!(layout.is_shown(WidgetKind::Pie) && layout.is_shown(WidgetKind::Tree));
    // Frames are clamped inside, then settled: the two widgets tile the workspace.
    assert!(
        crate::layout_resize::is_tiled(&layout),
        "not tiled: {layout:?}"
    );
}

#[test]
fn non_finite_frame_falls_back_to_the_default() {
    let frame = Frame::new(f32::NAN, 0.0, 0.5, 0.5);
    let mut layout = WorkspaceLayout::default();
    layout.set_frame(WidgetKind::Treemap, frame);
    assert_eq!(
        layout.frame(WidgetKind::Treemap),
        Some(WidgetKind::Treemap.default_frame())
    );
}
