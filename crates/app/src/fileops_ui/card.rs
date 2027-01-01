//! The corner card for a running delete and its short result. It covers only its own corner,
//! so the rest of the window stays usable while files are removed.

use gpui_kit::component::{
    button::{Button, ButtonVariants},
    progress::Progress,
    tag::Tag,
    *,
};
use gpui_kit::*;

use super::{DeleteStage, Shell, mode_tag, result_tag, view_model};
use crate::{scan::format_bytes, shell::widgets::Palette};
use timberstat_core::config::CardCorner;

const WIDTH_PX: f32 = 360.;
const INSET_PX: f32 = 16.;

pub(in crate::shell) fn delete_card(
    shell: &Shell,
    p: Palette,
    handle: Entity<Shell>,
) -> Option<Div> {
    let (title, tag, body) = match shell.delete.stage {
        DeleteStage::Running => (
            "Deleting",
            mode_tag(shell.delete.mode),
            running(shell, p, handle.clone()),
        ),
        DeleteStage::Result if !shell.delete.details => (
            "Delete result",
            result_tag(shell),
            finished(shell, p, handle.clone()),
        ),
        _ => return None,
    };
    Some(frame(shell.delete_card_corner, title, tag, body, p, handle))
}

fn frame(
    corner: CardCorner,
    title: &'static str,
    tag: Tag,
    body: Div,
    p: Palette,
    handle: Entity<Shell>,
) -> Div {
    let card = div()
        .absolute()
        .w(px(WIDTH_PX))
        .v_flex()
        .gap_3()
        .p_3()
        .rounded(p.radius_lg)
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .text_color(p.foreground)
        .text_size(px(13.))
        .shadow_lg()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
    let inset = px(INSET_PX);
    let card = match corner {
        CardCorner::BottomRight => card.bottom(inset).right(inset),
        CardCorner::BottomLeft => card.bottom(inset).left(inset),
        CardCorner::TopLeft => card.top(inset).left(inset),
        CardCorner::TopRight => card.top(inset).right(inset),
    };
    let next = corner.next();
    card.child(
        div()
            .h_flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(tag)
            .child(
                Button::new("delete-card-move")
                    .ghost()
                    .small()
                    .label("Move")
                    .tooltip(format!("Move to the {}", next.label().to_lowercase()))
                    .on_click(move |_, _, cx| {
                        handle.update(cx, |shell, cx| shell.set_delete_card_corner(next, cx));
                    }),
            ),
    )
    .child(body)
}

fn running(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let Some(control) = shell.delete.control.as_ref() else {
        return div().child("Delete progress is unavailable.");
    };
    let done = control.done();
    let total = control.total();
    let cancelled = control.is_cancelled();
    let mut bar = Progress::new("delete-progress").accessibility_label("Deleting selected entries");
    if let Some(fraction) = view_model::progress_fraction(done, total) {
        bar = bar.value(fraction);
    } else {
        bar = bar.loading(true);
    }

    let mut body = div().v_flex().gap_2().child(bar).child(
        div()
            .text_sm()
            .child(view_model::progress_text(done, total)),
    );
    if cancelled {
        body = body.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("Cancellation requested. Entries already removed stay removed."),
        );
    }
    body.child(
        div().h_flex().justify_end().child(
            Button::new("delete-running-cancel")
                .outline()
                .small()
                .label(if cancelled { "Cancelling…" } else { "Cancel" })
                .disabled(cancelled)
                .on_click(move |_, _, cx| {
                    handle.update(cx, |shell, cx| shell.cancel_delete(cx));
                }),
        ),
    )
}

fn finished(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let Some(report) = shell.delete.report.as_ref() else {
        return div().child("No delete report is available.");
    };
    let details = handle.clone();
    div()
        .v_flex()
        .gap_2()
        .child(div().text_sm().child(view_model::result_headline(report)))
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(format!(
                    "{} removed · {} failed · {} not attempted",
                    format_bytes(report.removed_logical),
                    report.failures.len(),
                    report.not_attempted
                )),
        )
        .child(
            div()
                .h_flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("delete-card-details")
                        .outline()
                        .small()
                        .label("Details")
                        .on_click(move |_, _, cx| {
                            details.update(cx, |shell, cx| shell.show_delete_details(cx));
                        }),
                )
                .child(
                    Button::new("delete-card-close")
                        .outline()
                        .small()
                        .label("Close")
                        .on_click(move |_, _, cx| {
                            handle.update(cx, |shell, cx| shell.close_delete(cx));
                        }),
                ),
        )
}
