//! The About dialog (Help → About TimberStat…): what this program is, its version and license,
//! who publishes it and its links. Tab moves between the links, Enter opens one and Escape
//! closes.

use gpui_kit::component::{
    WindowExt,
    button::{Button, ButtonVariants},
    *,
};
use gpui_kit::*;

use super::{Shell, widgets::*};

// The same as `publisher` and `copyright` in Cargo.toml, under `package.metadata.packager`.
const PUBLISHER: &str = "Homestead Systems";
const COPYRIGHT: &str = "Copyright (C) 2026 ItzDabbzz (Homestead Systems)";
// The opening words of https://homestead.systems/.
const ABOUT_US: &str = "Homestead is a relaxed, welcoming community for playing games, \
    meeting people, and enjoying time together. We provide tools and services for gamers, and we host events and tournaments for our members.";

const WEBSITE: &str = "https://homestead.systems/";

/// Each link's label, address and what a screen reader says for it.
const LINKS: [(&str, &str, &str); 4] = [
    ("Website", WEBSITE, "Open the Homestead Systems website"),
    (
        "TimberStat",
        "https://homestead.systems/timberstat",
        "Open the TimberStat web page",
    ),
    (
        "M.U.L.E.",
        "https://homestead.systems/mule",
        "Open the M.U.L.E. Discord bot web page",
    ),
    (
        "Source",
        "https://github.com/the-homestead/TimberStat",
        "Open the TimberStat source repository",
    ),
];

/// The labelled lines of the dialog.
fn details() -> [(&'static str, &'static str); 3] {
    [
        ("Version", env!("CARGO_PKG_VERSION")),
        ("License", env!("CARGO_PKG_LICENSE")),
        ("Publisher", PUBLISHER),
    ]
}

impl Shell {
    /// Opens the dialog with the keyboard on the website link.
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
        let line = |label: &'static str| {
            div()
                .h_flex()
                .gap_3()
                .text_sm()
                .child(div().w(px(80.)).text_color(p.muted_foreground).child(label))
        };
        let mut list = div().v_flex().gap_1();
        for (label, value) in details() {
            list = list.child(line(label).child(value));
        }
        let mut links = div().v_flex().gap_1();
        for (index, (label, url, spoken)) in LINKS.into_iter().enumerate() {
            let mut link = Button::new(("about-link", index))
                .link()
                .label(url)
                .accessibility_label(spoken)
                .on_click(move |_, _, cx| cx.open_url(url));
            if index == 0 {
                link = link.track_focus(&self.link);
            }
            links = links.child(line(label).child(link));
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
                div()
                    .v_flex()
                    .gap_1()
                    .child(section_heading("Homestead Systems", p))
                    .child(div().text_sm().child(ABOUT_US)),
            )
            .child(links)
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
