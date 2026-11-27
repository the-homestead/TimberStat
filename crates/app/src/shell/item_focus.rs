//! Keyboard focus for graph items: treemap tiles and sunburst legend rows. Each item gets a
//! focus handle that outlives a frame, so focus stays on the same item when the view redraws.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::*;
use timberstat_filesystem::NodeId;

/// Which view an item belongs to. A folder can be a tile and a legend row at once, and each
/// needs its own focus handle.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    Tile,
    Legend,
}

/// Past this many handles the cache starts over. Each frame refills it with what is on screen.
const MAX_HANDLES: usize = 4096;

/// Focus handles by item. Held by the shell, so the handles persist across renders.
#[derive(Default)]
pub struct ItemFocus(RefCell<HashMap<(NodeId, Item), FocusHandle>>);

impl ItemFocus {
    /// The handle for an item, created the first time the item is drawn.
    pub fn handle(&self, node: NodeId, item: Item, cx: &App) -> FocusHandle {
        let mut handles = self.0.borrow_mut();
        if handles.len() >= MAX_HANDLES {
            handles.clear();
        }
        handles
            .entry((node, item))
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }
}

/// Keys that activate a focused item. Enter enters a folder (a double click); Space selects.
/// Returns the click count to hand to the shell, or `None` for any other key.
pub fn activation_clicks(key: &str) -> Option<usize> {
    match key {
        "enter" => Some(2),
        "space" => Some(1),
        _ => None,
    }
}
