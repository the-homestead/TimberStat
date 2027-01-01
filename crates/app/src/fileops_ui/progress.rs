//! Delete planning progress. Execution progress is in the corner card (`card.rs`).

use gpui_kit::component::{button::Button, progress::Progress, *};
use gpui_kit::*;

use super::Shell;
use crate::shell::widgets::{Palette, message_block};

pub(super) fn planning(p: Palette, handle: Entity<Shell>) -> Div {
    div()
        .v_flex()
        .gap_3()
        .child(message_block(
            "Building delete preview",
            "Reading only the in-memory tree. No files are being changed.",
            p,
        ))
        .child(
            Progress::new("delete-plan-progress")
                .loading(true)
                .accessibility_label("Building delete preview"),
        )
        .child(
            div().h_flex().justify_end().child(
                Button::new("delete-plan-cancel")
                    .outline()
                    .label("Cancel")
                    .on_click(move |_, _, cx| {
                        handle.update(cx, |shell, cx| shell.close_delete(cx));
                    }),
            ),
        )
}
