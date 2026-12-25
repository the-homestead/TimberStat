use std::path::{Path, PathBuf};

use gpui_kit::component::WindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};

use super::super::render_tests::{close_dialogs, new_shell, open, press, settle};
use super::{Group, PlacesDialog, Shell, place_name, spoken};

/// Opens Places over two bookmarks and one recent folder. Only `here` exists.
fn places(
    cx: &mut TestAppContext,
) -> (
    tempfile::TempDir,
    Entity<Shell>,
    AnyWindowHandle,
    Entity<PlacesDialog>,
) {
    let tmp = tempfile::tempdir().unwrap();
    let here = tmp.path().join("here");
    std::fs::create_dir(&here).unwrap();
    let shell = new_shell(cx);
    shell.update(cx, |shell, _| {
        shell.nav.bookmarks = vec![here.clone(), tmp.path().join("gone")];
        shell.nav.recent = vec![tmp.path().join("recent")];
    });
    let window = open(cx, &shell);
    settle(cx, window);
    let view = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_places(window, cx))
        })
        .unwrap();
    settle(cx, window);
    (tmp, shell, window, view)
}

fn focused(cx: &mut TestAppContext, window: AnyWindowHandle, view: &Entity<PlacesDialog>) -> usize {
    cx.update_window(window, |_, window, cx| {
        let rows = &view.read(cx).rows;
        rows.iter()
            .position(|row| row.is_focused(window))
            .expect("a row has focus")
    })
    .unwrap()
}

fn dialog_open(cx: &mut TestAppContext, window: AnyWindowHandle) -> bool {
    cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
        .unwrap()
}

#[gpui_kit::test]
fn arrows_move_through_both_lists_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let (_tmp, _shell, window, view) = places(cx);
    assert_eq!(focused(cx, window, &view), 0);
    press(cx, window, "up");
    assert_eq!(focused(cx, window, &view), 0);
    press(cx, window, "down");
    press(cx, window, "down");
    assert_eq!(focused(cx, window, &view), 2);
    press(cx, window, "down");
    assert_eq!(focused(cx, window, &view), 2);
    press(cx, window, "home");
    assert_eq!(focused(cx, window, &view), 0);
    press(cx, window, "end");
    assert_eq!(focused(cx, window, &view), 2);
}

#[gpui_kit::test]
fn a_missing_folder_is_marked_and_choosing_it_keeps_the_dialog_open(cx: &mut TestAppContext) {
    let (tmp, shell, window, view) = places(cx);
    let missing = cx.read(|cx| view.read(cx).missing.clone());
    assert!(missing.contains(&tmp.path().join("gone")));
    assert!(!missing.contains(&tmp.path().join("here")));

    press(cx, window, "down");
    press(cx, window, "enter");
    assert!(dialog_open(cx, window));
    assert!(cx.read(|cx| view.read(cx).note.as_ref().unwrap().contains("not found")));
    assert_eq!(cx.read(|cx| shell.read(cx).nav.bookmarks.len()), 2);
}

#[gpui_kit::test]
fn enter_scans_the_row_and_closes(cx: &mut TestAppContext) {
    let (tmp, shell, window, _view) = places(cx);
    press(cx, window, "enter");
    assert!(!dialog_open(cx, window));
    let root = cx.read(|cx| shell.read(cx).scan_root.clone());
    assert_eq!(root, Some(tmp.path().join("here")));
}

#[gpui_kit::test]
fn the_key_that_opens_places_closes_it(cx: &mut TestAppContext) {
    let (_tmp, _shell, window, _view) = places(cx);
    press(cx, window, "ctrl-b");
    assert!(!dialog_open(cx, window));
    press(cx, window, "ctrl-b");
    assert!(dialog_open(cx, window));
}

#[gpui_kit::test]
fn escape_closes_without_scanning(cx: &mut TestAppContext) {
    let (_tmp, shell, window, _view) = places(cx);
    press(cx, window, "escape");
    assert!(!dialog_open(cx, window));
    assert_eq!(cx.read(|cx| shell.read(cx).scan_root.clone()), None);
}

#[gpui_kit::test]
fn removing_a_row_moves_the_keyboard_to_the_next_one(cx: &mut TestAppContext) {
    let (tmp, shell, window, view) = places(cx);
    let remove = |cx: &mut TestAppContext, group, index| {
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| view.remove(group, index, window, cx));
        })
        .unwrap();
        settle(cx, window);
    };
    remove(cx, Group::Recent, 0);
    assert!(cx.read(|cx| shell.read(cx).nav.recent.is_empty()));
    assert_eq!(focused(cx, window, &view), 1);
    remove(cx, Group::Bookmarks, 0);
    assert_eq!(
        cx.read(|cx| shell.read(cx).nav.bookmarks.clone()),
        [tmp.path().join("gone")]
    );
    assert_eq!(focused(cx, window, &view), 0);
    // The last row goes too. Escape must still reach the dialog.
    remove(cx, Group::Bookmarks, 0);
    press(cx, window, "escape");
    assert!(!dialog_open(cx, window));
}

#[gpui_kit::test]
fn a_recent_folder_can_be_bookmarked_and_the_bookmark_taken_off(cx: &mut TestAppContext) {
    let (tmp, shell, window, view) = places(cx);
    let recent = tmp.path().join("recent");
    let toggle = |cx: &mut TestAppContext, path: PathBuf| {
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| view.toggle_bookmark(&path, window, cx));
        })
        .unwrap();
        settle(cx, window);
    };
    toggle(cx, recent.clone());
    assert_eq!(
        cx.read(|cx| shell.read(cx).nav.bookmarks.last().cloned()),
        Some(recent.clone())
    );
    toggle(cx, recent);
    assert_eq!(cx.read(|cx| shell.read(cx).nav.bookmarks.len()), 2);
    assert_eq!(cx.read(|cx| shell.read(cx).nav.recent.len()), 1);
    close_dialogs(cx, window);
}

#[test]
fn rows_say_the_name_the_path_and_whether_the_folder_is_there() {
    let path = Path::new("base").join("Games");
    assert_eq!(place_name(&path), "Games");
    assert_eq!(spoken("Games", "C:\\Games", false), "Scan Games, C:\\Games");
    assert_eq!(
        spoken("Games", "C:\\Games", true),
        "Scan Games, C:\\Games, not found"
    );
    assert_eq!(spoken("D:\\", "D:\\", false), "Scan D:\\");
}
