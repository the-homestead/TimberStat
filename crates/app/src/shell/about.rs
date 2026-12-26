//! The About dialog (Help → About TimberStat…): what this program is, its version and license,
//! who publishes it and where its source is. Enter opens the repository; Escape closes.

use gpui_kit::component::{
    WindowExt,
    button::{Button, ButtonVariants},
    *,
};
use gpui_kit::*;

use super::{Shell, widgets::*};

// The same as `publisher` and `copyright` in Cargo.toml, under `package.metadata.packager`.
const PUBLISHER: &str = "Homestead Systems";
const COPYRIGHT: &str = "Copyright (C) 2026 Homestead Systems";
const REPOSITORY: &str = "https://github.com/the-homestead/TimberStat";

/// The labelled lines of the dialog.
fn details() -> [(&'static str, &'static str); 3] {
    [
        ("Version", env!("CARGO_PKG_VERSION")),
        ("License", env!("CARGO_PKG_LICENSE")),
        ("Publisher", PUBLISHER),
    ]
}

impl Shell {
    /// Opens the dialog with the keyboard on the repository link.
    pub(super) fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let view = cx.new(|cx| AboutDialog {
            link: cx.focus_handle(),
        });
        let content = view.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title("About TimberStat")
                .w(px(480.))
                .child(content.clone())
        });
        view.read(cx).link.clone().focus(window, cx);
    }
}

struct AboutDialog {
    link: FocusHandle,
}

impl Render for AboutDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::from_app(cx);
        let mut list = div().v_flex().gap_1();
        for (label, value) in details() {
            list = list.child(
                div()
                    .h_flex()
                    .gap_3()
                    .text_sm()
                    .child(div().w(px(80.)).text_color(p.muted_foreground).child(label))
                    .child(value),
            );
        }
        div()
            .v_flex()
            .gap_3()
            .key_context(super::keymap::DIALOG_CONTEXT)
            .child(
                div()
                    .text_sm()
                    .child("Disk usage analyzer and file manager"),
            )
            .child(list)
            .child(
                div().h_flex().child(
                    Button::new("about-repository")
                        .link()
                        .label(REPOSITORY)
                        .accessibility_label("Open the TimberStat repository in the browser")
                        .track_focus(&self.link)
                        .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
                ),
            )
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(p.border)
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(COPYRIGHT),
            )
    }
}

#[cfg(test)]
#[path = "about_tests.rs"]
mod tests;
