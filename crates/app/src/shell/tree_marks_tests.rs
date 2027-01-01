//! Multi-select in the Files tree, driven with real clicks and keys.

use gpui_kit::{AnyWindowHandle, Entity, Modifiers, TestAppContext, VisualTestContext};
use timberstat_filesystem::NodeId;

use super::Shell;
use super::render_tests::{load, new_shell, node, open, settle};

struct Tree {
    shell: Entity<Shell>,
    window: AnyWindowHandle,
    _tmp: tempfile::TempDir,
}

impl Tree {
    fn new(cx: &mut TestAppContext) -> Self {
        let shell = new_shell(cx);
        let window = open(cx, &shell);
        let tmp = load(cx, &shell);
        settle(cx, window);
        Self {
            shell,
            window,
            _tmp: tmp,
        }
    }

    fn click(&self, cx: &mut TestAppContext, node: NodeId, modifiers: Modifiers) {
        let mut view = VisualTestContext::from_window(self.window, cx);
        let selector: &'static str = format!("tree-row-{}", node.index()).leak();
        let bounds = view.debug_bounds(selector).expect("row on screen");
        view.simulate_click(bounds.center(), modifiers);
        settle(cx, self.window);
    }

    fn key(&self, cx: &mut TestAppContext, keys: &str) {
        VisualTestContext::from_window(self.window, cx).simulate_keystrokes(keys);
        settle(cx, self.window);
    }

    fn marked(&self, cx: &mut TestAppContext) -> Vec<NodeId> {
        cx.read(|cx| self.shell.read(cx).nav.marked.iter().copied().collect())
    }

    fn open_folders(&self, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| self.shell.read(cx).tree_expanded.len())
    }
}

fn sorted(mut nodes: Vec<NodeId>) -> Vec<NodeId> {
    nodes.sort();
    nodes
}

#[gpui_kit::test]
fn ctrl_click_marks_folders_without_opening_them(cx: &mut TestAppContext) {
    let tree = Tree::new(cx);
    let code = node(&tree.shell, cx, "code");
    let media = node(&tree.shell, cx, "media");

    tree.click(cx, code, Modifiers::default());
    let open = tree.open_folders(cx);
    tree.click(cx, media, Modifiers::control());
    assert_eq!(tree.marked(cx), sorted(vec![code, media]));
    assert_eq!(tree.open_folders(cx), open, "no folder opened or closed");

    tree.click(cx, media, Modifiers::control());
    assert_eq!(tree.marked(cx), vec![code]);
    assert_eq!(tree.open_folders(cx), open);
}

#[gpui_kit::test]
fn shift_click_marks_the_rows_between_and_escape_clears_them(cx: &mut TestAppContext) {
    let tree = Tree::new(cx);
    // Largest first: code, media, docs.
    let code = node(&tree.shell, cx, "code");
    let media = node(&tree.shell, cx, "media");
    let docs = node(&tree.shell, cx, "docs");

    tree.click(cx, media, Modifiers::control());
    tree.click(cx, media, Modifiers::control());
    let open = tree.open_folders(cx);
    tree.click(cx, docs, Modifiers::shift());
    let marked = tree.marked(cx);
    assert!(
        marked.contains(&media) && marked.contains(&docs),
        "{marked:?}"
    );
    assert_eq!(tree.open_folders(cx), open);

    // The anchor stays, so a second Shift+click replaces the range.
    tree.click(cx, code, Modifiers::shift());
    assert!(tree.marked(cx).contains(&code));
    assert!(!tree.marked(cx).contains(&docs) || code > docs);

    tree.key(cx, "escape");
    assert!(tree.marked(cx).is_empty());
}

#[gpui_kit::test]
fn shift_arrows_grow_and_shrink_the_marks(cx: &mut TestAppContext) {
    let tree = Tree::new(cx);
    let first = node(&tree.shell, cx, "code");

    // Ctrl+click twice leaves the keyboard on the row with nothing marked.
    tree.click(cx, first, Modifiers::control());
    tree.click(cx, first, Modifiers::control());
    tree.key(cx, "shift-down");
    assert_eq!(tree.marked(cx).len(), 2);
    tree.key(cx, "shift-down");
    assert_eq!(tree.marked(cx).len(), 3);
    tree.key(cx, "shift-up");
    assert_eq!(tree.marked(cx).len(), 2);
    assert!(tree.marked(cx).contains(&first));
}
