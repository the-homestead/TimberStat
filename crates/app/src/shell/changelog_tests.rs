use gpui_kit::component::WindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, Pixels, TestAppContext, px};

use super::super::render_tests::{new_shell, open, press, settle};
use super::{CHANGELOG, ChangelogDialog, release_notes};

fn changelog(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<ChangelogDialog>) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    settle(cx, window);
    let view = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_changelog(window, cx))
        })
        .unwrap();
    settle(cx, window);
    (window, view)
}

fn offset(cx: &mut TestAppContext, view: &Entity<ChangelogDialog>) -> Pixels {
    cx.read(|cx| view.read(cx).scroll.offset().y)
}

#[gpui_kit::test]
fn keys_scroll_the_notes_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let (window, view) = changelog(cx);
    press(cx, window, "up");
    assert_eq!(offset(cx, &view), px(0.));
    press(cx, window, "down");
    assert!(offset(cx, &view) < px(0.));
    press(cx, window, "home");
    assert_eq!(offset(cx, &view), px(0.));
    press(cx, window, "end");
    let end = offset(cx, &view);
    assert!(end < px(0.));
    press(cx, window, "pagedown");
    assert_eq!(offset(cx, &view), end);
    press(cx, window, "pageup");
    assert!(offset(cx, &view) > end);
}

#[gpui_kit::test]
fn escape_closes_the_changelog(cx: &mut TestAppContext) {
    let (window, _view) = changelog(cx);
    press(cx, window, "escape");
    let open = cx
        .update_window(window, |_, window, cx| window.has_active_dialog(cx))
        .unwrap();
    assert!(!open);
}

#[test]
fn the_notes_start_at_the_newest_release() {
    assert!(release_notes(CHANGELOG).starts_with("## ["));
    assert_eq!(
        release_notes("# Changelog\n\nAbout.\n\n## [1.0.0]\n"),
        "## [1.0.0]\n"
    );
    assert_eq!(release_notes("no releases"), "no releases");
}
