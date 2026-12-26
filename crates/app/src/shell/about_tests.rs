use gpui_kit::component::WindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, TestAppContext};

use super::super::render_tests::{new_shell, open, press, settle, with_window};
use super::{REPOSITORY, details};

fn about(cx: &mut TestAppContext) -> AnyWindowHandle {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    settle(cx, window);
    with_window(cx, window, &shell, |s, w, cx| s.open_about(w, cx));
    window
}

fn dialog_open(cx: &mut TestAppContext, window: AnyWindowHandle) -> bool {
    cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
        .unwrap()
}

#[gpui_kit::test]
fn enter_opens_the_repository_and_keeps_the_dialog(cx: &mut TestAppContext) {
    let window = about(cx);
    press(cx, window, "enter");
    assert_eq!(cx.opened_url().as_deref(), Some(REPOSITORY));
    assert!(dialog_open(cx, window));
}

#[gpui_kit::test]
fn escape_closes_about(cx: &mut TestAppContext) {
    let window = about(cx);
    press(cx, window, "escape");
    assert!(!dialog_open(cx, window));
}

#[test]
fn it_states_the_version_license_and_publisher() {
    assert_eq!(
        details(),
        [
            ("Version", env!("CARGO_PKG_VERSION")),
            ("License", "GPL-3.0-only"),
            ("Publisher", "Homestead Systems"),
        ]
    );
}
