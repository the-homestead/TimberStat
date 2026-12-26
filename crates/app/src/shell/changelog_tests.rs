use gpui_kit::component::WindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, Pixels, TestAppContext, px};

use super::super::render_tests::{new_shell, open, press, settle};
use super::{CHANGELOG, ChangelogDialog, releases};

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
fn releases_are_split_into_groups_and_changes() {
    let text = "# Changelog\n\nAbout.\n\n\
        ## [Unreleased]\n\n\
        ## [1.0.0] - 2026-01-02\n\n\
        ### Added\n\n\
        - **app:** [**breaking**] Rename it (ab2b112)\n\
        - Keep (this) note\n";
    let found = releases(text);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].date, None);
    assert_eq!(found[1].version, "1.0.0");
    assert_eq!(found[1].date.as_deref(), Some("2026-01-02"));
    let changes = &found[1].groups[0].changes;
    assert_eq!(changes[0].scope.as_deref(), Some("app"));
    assert!(changes[0].breaking);
    assert_eq!(changes[0].text, "Rename it");
    assert_eq!(changes[1].text, "Keep (this) note");
}

#[test]
fn every_change_in_the_changelog_is_shown() {
    let shown: usize = releases(CHANGELOG)
        .iter()
        .flat_map(|release| &release.groups)
        .map(|group| group.changes.len())
        .sum();
    let written = CHANGELOG
        .lines()
        .filter(|line| line.starts_with("- "))
        .count();
    assert_eq!(shown, written);
}
