//! The body of the Workspaces dialog: a tile with a picture of the layout for every built-in
//! workspace, then the user's own layouts as smaller tiles below. The actions call the
//! timberstat-core document operations through Shell.

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    input::Input,
    live_region::LiveRegion,
    menu::{DropdownMenu, PopupMenuItem},
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_core::workspace::{WidgetKind, WorkspaceLayout, saved::WORKSPACE_PRESETS};

use super::{Shell, widgets::*, workspace_manager::Naming};

pub(super) fn section(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let document = shell.workspaces.document();
    let builtin = div()
        .id("workspaces-builtin")
        .role(Role::Group)
        .aria_label("Built-in workspaces")
        .grid()
        .grid_cols(4)
        .gap_2()
        .children(WORKSPACE_PRESETS.into_iter().map(|preset| {
            let selected = document.active == preset.name();
            tile(
                ("workspace-preset", preset as usize),
                preset.name(),
                &preset.layout(),
                selected,
                Size::Large,
                p,
                handle.clone(),
            )
            .accessibility_label(format!("{}. {}", preset.name(), preset.description()))
            .tooltip(preset.description())
        }));
    let mut body = div().v_flex().gap_4();
    if let Some(focus) = shell.workspaces.body() {
        body = body.track_focus(focus);
    }
    body.key_context(super::keymap::DIALOG_CONTEXT)
        .child(builtin)
        .when(document.is_modified(), |body| {
            body.child(changes(shell, p, handle.clone()))
        })
        .child(custom_layouts(shell, p, handle))
}

/// Shown only while the layout on screen differs from the saved one: the ways to settle that.
fn changes(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let document = shell.workspaces.document();
    div()
        .h_flex()
        .items_center()
        .gap_1()
        .pl_3()
        .pr_2()
        .py_1()
        .rounded(p.radius)
        .border_1()
        .border_color(p.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .child(format!("You changed {}", document.active)),
        )
        .child(action(
            Button::new("workspace-restore")
                .ghost()
                .label("Undo changes")
                .tooltip("Put this workspace back as it was"),
            handle.clone(),
            Shell::restore_workspace,
        ))
        .when(document.is_active_custom(), |bar| {
            bar.child(action(
                Button::new("workspace-update")
                    .outline()
                    .label("Save changes")
                    .disabled(!shell.workspaces.can_write()),
                handle,
                Shell::update_workspace,
            ))
        })
}

/// The user's own layouts: smaller tiles, each with a menu to rename or delete it.
fn custom_layouts(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Stateful<Div> {
    let workspaces = &shell.workspaces;
    let document = workspaces.document();
    let writable = workspaces.can_write();
    let add = handle.clone();
    let mut list = div()
        .id("workspaces-custom")
        .role(Role::Group)
        .aria_label("Custom layouts")
        .v_flex()
        .gap_2()
        .pt_3()
        .border_t_1()
        .border_color(p.border)
        .child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .child(section_heading("Custom layouts", p))
                .child(
                    Button::new("workspace-save-as")
                        .ghost()
                        .small()
                        .icon(Glyph::Plus)
                        .label("Save current layout")
                        .disabled(!writable || workspaces.naming().is_some())
                        .on_click(move |_, window, cx| {
                            add.update(cx, |shell, cx| {
                                shell.start_naming(Naming::New, window, cx);
                            });
                        }),
                ),
        );
    if let Some(naming) = workspaces.naming() {
        list = list.children(name_field(shell, naming, handle.clone()));
    }
    if document.custom.is_empty() {
        list = list.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("None yet. Arrange the widgets the way you like, then save the layout."),
        );
    } else {
        list = list.child(div().grid().grid_cols(4).gap_2().children(
            document.custom.iter().enumerate().map(|(index, saved)| {
                let selected = document.active == saved.name;
                div()
                    .relative()
                    .min_w_0()
                    .child(
                        tile(
                            ("workspace-custom", index),
                            &saved.name,
                            &saved.layout,
                            selected,
                            Size::Small,
                            p,
                            handle.clone(),
                        )
                        .accessibility_label(saved.name.clone())
                        .tooltip(saved.name.clone()),
                    )
                    .child(div().absolute().right_1().bottom_1().child(more(
                        index,
                        &saved.name,
                        writable,
                        handle.clone(),
                    )))
            }),
        ));
    }

    let (note, color) = match (workspaces.error(), workspaces.notice()) {
        (Some(error), _) => (error, p.danger),
        (None, notice) => (notice.unwrap_or_default(), p.muted_foreground),
    };
    list.child(
        LiveRegion::new("workspace-note", note.to_string())
            .text_xs()
            .text_color(color),
    )
}

/// The menu of one custom layout.
fn more(index: usize, name: &str, writable: bool, handle: Entity<Shell>) -> impl IntoElement {
    let name = name.to_string();
    Button::new(("workspace-more", index))
        .ghost()
        .xsmall()
        .icon(Glyph::Ellipsis)
        .accessibility_label(format!("More for {name}"))
        .disabled(!writable)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let (rename, delete) = (handle.clone(), handle.clone());
            let (old, gone) = (name.clone(), name.clone());
            menu.item(
                PopupMenuItem::new("Rename…").on_click(move |_, window, cx| {
                    let naming = Naming::Rename(old.clone());
                    rename.update(cx, |shell, cx| shell.start_naming(naming, window, cx));
                }),
            )
            .item(PopupMenuItem::new("Delete").on_click(move |_, window, cx| {
                delete.update(cx, |shell, cx| shell.delete_workspace(&gone, cx));
                // The menu's button went with the layout.
                let shell = delete.clone();
                window.defer(cx, move |window, cx| {
                    shell.update(cx, |shell, cx| shell.workspaces.focus_body(window, cx));
                });
            }))
        })
}

/// The name field with its two buttons. Enter in the field does the same as the first one.
fn name_field(shell: &Shell, naming: &Naming, handle: Entity<Shell>) -> Option<Div> {
    let input = shell.workspaces.name_input()?;
    let (label, done) = match naming {
        Naming::New => ("Name for the new layout".to_string(), "Save"),
        Naming::Rename(name) => (format!("New name for {name}"), "Rename"),
    };
    let cancel = handle.clone();
    Some(
        div()
            .h_flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(input).small().aria_label(label)),
            )
            .child(
                Button::new("workspace-name-done")
                    .primary()
                    .small()
                    .label(done)
                    .on_click(move |_, window, cx| {
                        handle.update(cx, |shell, cx| shell.finish_naming(window, cx));
                    }),
            )
            .child(
                Button::new("workspace-name-cancel")
                    .ghost()
                    .small()
                    .label("Cancel")
                    .on_click(move |_, window, cx| {
                        cancel.update(cx, |shell, cx| shell.stop_naming(window, cx));
                    }),
            ),
    )
}

/// A small button that runs a workspace operation. The button is gone afterwards, so the
/// keyboard moves to the dialog.
fn action(
    button: Button,
    handle: Entity<Shell>,
    run: fn(&mut Shell, &mut Context<Shell>),
) -> Button {
    button.small().on_click(move |_, window, cx| {
        handle.update(cx, |shell, cx| {
            run(shell, cx);
            shell.workspaces.focus_body(window, cx);
        });
    })
}

/// Built-in workspaces get the large tile. The small one leaves room for its menu button.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Large,
    Small,
}

/// One workspace: a picture of its layout over its name, with a check when it is the active one.
fn tile(
    id: (&'static str, usize),
    name: &str,
    layout: &WorkspaceLayout,
    selected: bool,
    size: Size,
    p: Palette,
    handle: Entity<Shell>,
) -> Button {
    let target = name.to_string();
    let height = match size {
        Size::Large => px(84.),
        Size::Small => px(52.),
    };
    Button::new(id)
        .ghost()
        .h_auto()
        .w_full()
        .p_2()
        .toggled(selected)
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap_1p5()
                .child(picture(layout, selected, height, p))
                .child(
                    div()
                        .h_flex()
                        .h(px(20.))
                        .gap_1()
                        .items_center()
                        .text_sm()
                        .when(size == Size::Small, |line| line.pr_6())
                        .when(selected, |line| line.child(Icon::new(Glyph::Check).small()))
                        .child(div().min_w_0().truncate().child(name.to_string())),
                ),
        )
        .on_click(move |_, _, cx| {
            handle.update(cx, |shell, cx| shell.switch_workspace(&target, cx));
        })
}

/// A miniature of a layout: every widget at its place, with a hint of what it shows.
fn picture(layout: &WorkspaceLayout, selected: bool, height: Pixels, p: Palette) -> Div {
    div()
        .w_full()
        .h(height)
        .p(px(3.))
        .rounded(p.radius)
        .border_1()
        .border_color(if selected { p.foreground } else { p.border })
        .bg(p.background)
        .child(
            div()
                .relative()
                .size_full()
                .children(layout.widgets.iter().map(|widget| {
                    let frame = widget.frame;
                    div()
                        .absolute()
                        .left(relative(frame.x))
                        .top(relative(frame.y))
                        .w(relative(frame.w))
                        .h(relative(frame.h))
                        .p(px(1.5))
                        .child(
                            div()
                                .size_full()
                                .overflow_hidden()
                                .p(px(4.))
                                .rounded(px(3.))
                                .bg(p.muted_foreground.opacity(0.14))
                                .child(hint(widget.kind, p)),
                        )
                })),
        )
}

/// What a widget looks like from far away: blocks, a ring, or lines of text.
fn hint(kind: WidgetKind, p: Palette) -> Div {
    let block = |color: usize| {
        div()
            .rounded(px(2.))
            .bg(p.chart[color].opacity(0.75))
            .flex_1()
            .min_w_0()
            .min_h_0()
    };
    match kind {
        WidgetKind::Treemap
        | WidgetKind::SliceDice
        | WidgetKind::BinaryTreemap
        | WidgetKind::Icicle
        | WidgetKind::Heatmap => div()
            .flex()
            .size_full()
            .gap(px(2.))
            .child(block(0).flex_grow(2.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(2.))
                    .child(block(1))
                    .child(block(2)),
            ),
        WidgetKind::Sunburst | WidgetKind::Pie | WidgetKind::CirclePacking => div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_4()
                    .border_color(p.chart[0].opacity(0.75)),
            ),
        _ => div().flex().flex_col().size_full().gap(px(4.)).children(
            [0.8, 0.55, 0.7, 0.45, 0.6, 0.5, 0.65].map(|width| {
                div()
                    .h(px(3.))
                    .flex_shrink_0()
                    .w(relative(width))
                    .rounded_full()
                    .bg(p.muted_foreground.opacity(0.45))
            }),
        ),
    }
}
