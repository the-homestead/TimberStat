//! The Changelog dialog (Help → Changelog…): the release notes of this build and the ones
//! before it. Up, Down, Page Up, Page Down, Home and End scroll; Escape closes.
//!
//! The text is `CHANGELOG.md`, built into the program. cargo-release writes that file before the
//! release commit (see `crates/app/Cargo.toml`), so a release carries its own notes and they can
//! be read offline. Builds between releases show the notes up to the last release.

use gpui_kit::component::{WindowExt, text::TextView, *};
use gpui_kit::*;

use super::{Shell, widgets::*};

const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// How far Up and Down move.
const LINE: Pixels = px(48.);

/// The releases, without the file's own title and its note about being generated.
fn release_notes(changelog: &str) -> &str {
    changelog
        .find("\n## ")
        .map_or(changelog, |at| &changelog[at + 1..])
}

impl Shell {
    /// Opens the dialog with the keyboard on the notes.
    pub(super) fn open_changelog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ChangelogDialog> {
        self.menu = None;
        let view = cx.new(|cx| ChangelogDialog {
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
        });
        let content = view.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title("Changelog").w(px(640.)).child(content.clone())
        });
        view.read(cx).focus.clone().focus(window, cx);
        view
    }
}

pub(super) struct ChangelogDialog {
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl ChangelogDialog {
    /// Scrolls for a navigation key. Returns whether `key` was one.
    fn scroll_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let page = self.scroll.bounds().size.height * 0.9;
        let end = self.scroll.max_offset().y;
        let offset = self.scroll.offset();
        // The offset is negative: it is how far the content moved up.
        let y = match key {
            "up" => offset.y + LINE,
            "down" => offset.y - LINE,
            "pageup" => offset.y + page,
            "pagedown" => offset.y - page,
            "home" => px(0.),
            "end" => -end,
            _ => return false,
        };
        self.scroll
            .set_offset(point(offset.x, y.min(px(0.)).max(-end)));
        cx.notify();
        true
    }
}

impl Render for ChangelogDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::from_app(cx);
        // Short enough that the dialog itself never has to scroll in a small window.
        let height = (window.viewport_size().height * 0.55).min(px(480.));
        div()
            .v_flex()
            .gap_2()
            .child(
                div()
                    .id("changelog-notes")
                    .role(Role::Group)
                    .aria_label("Release notes")
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                        if view.scroll_key(&event.keystroke.key, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .h(height)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pr_2()
                    .text_sm()
                    .child(TextView::markdown(
                        "changelog-text",
                        release_notes(CHANGELOG),
                    )),
            )
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(p.border)
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child("↑↓ PgUp PgDn scroll  ·  Esc close"),
            )
    }
}

#[cfg(test)]
#[path = "changelog_tests.rs"]
mod tests;
