//! The toolbar under the menu row. Three zones on one 44 px line:
//! - left: the app mark, the drive picker, Places and Uninstall
//! - center: the query field, with its errors in a popover under it so the bar never grows
//! - right: the size basis
//!
//! Drives, modes and sizes are segmented groups, so the active choice reads at a glance. Layout,
//! theme, settings and every other action live in the menu row above.

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{
    IconName,
    button::{Button, ButtonGroup, ButtonVariants},
    input::Input,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::scanning::drive_letter;
use super::{
    Shell,
    menubar::{OpenPlaces, UninstallPrograms},
    tour,
    widgets::*,
};
use crate::{explore, explore::Basis, platform, search::Query};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use timberstat_core::scan_mode::ScanModeChoice;

/// Height of the bar in pixels. The menu row sits above it; overlays open under both.
pub(super) const BAR_PX: f32 = 44.0;

/// Below this width, in rem, Places and Uninstall show only their icons, so the search field
/// keeps its room.
const COMPACT_REM: f32 = 62.0;

/// The whole bar.
pub(super) fn bar(shell: &Shell, p: Palette, handle: Entity<Shell>, window: &Window) -> Div {
    let compact = window.viewport_size().width < window.rem_size() * COMPACT_REM;
    div()
        .h(px(BAR_PX))
        .flex_shrink_0()
        .h_flex()
        .items_center()
        .gap_3()
        .px_3()
        .border_b_1()
        .border_color(p.border)
        .bg(p.surface)
        .child(brand(p))
        .child(
            drives(shell, handle.clone())
                .relative()
                .children(tour::anchor(shell, tour::Target::Drives)),
        )
        .child(
            div()
                .h_flex()
                .flex_shrink_0()
                .gap_1()
                .child(places(shell, compact))
                .when(platform::UNINSTALL_AVAILABLE, |group| {
                    group.child(uninstall(shell, compact))
                }),
        )
        .child(divider(p))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_flex()
                .justify_center()
                .child(search(shell, p, handle.clone())),
        )
        .child(basis(shell, handle.clone()))
}

fn brand(p: Palette) -> Div {
    div()
        .h_flex()
        .flex_shrink_0()
        .gap_2()
        .items_center()
        .child(Icon::new(IconName::HardDrive).text_color(p.chart[0]))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(timberstat_core::config::APP_NAME),
        )
}

/// Opens Places. It sends the menu's action, so the tooltip shows the key it is bound to.
fn places(shell: &Shell, compact: bool) -> Div {
    div()
        .relative()
        .flex_shrink_0()
        .child(
            Button::new("open-places")
                .ghost()
                .small()
                .icon(Glyph::Bookmark)
                .when(!compact, |button| button.label("Places"))
                .accessibility_label("Places")
                .tooltip_with_action(
                    "Bookmarks and recent folders",
                    &OpenPlaces,
                    Some(super::keymap::ROOT_CONTEXT),
                )
                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenPlaces), cx)),
        )
        .children(tour::anchor(shell, tour::Target::Places))
}

/// Opens the uninstaller. Off while something else runs, as the menu item is.
fn uninstall(shell: &Shell, compact: bool) -> Div {
    div()
        .relative()
        .flex_shrink_0()
        .child(
            Button::new("open-uninstall")
                .ghost()
                .small()
                .icon(Glyph::PackageX)
                .when(!compact, |button| button.label("Uninstall"))
                .accessibility_label("Uninstall programs")
                .tooltip("Uninstall programs and find what they leave behind")
                .disabled(shell.is_busy())
                .on_click(|_, window, cx| window.dispatch_action(Box::new(UninstallPrograms), cx)),
        )
        .children(tour::anchor(shell, tour::Target::Uninstall))
}

fn divider(p: Palette) -> Div {
    div().flex_shrink_0().w(px(1.)).h(px(20.)).bg(p.border)
}

/// One segment per drive. The drive that holds the current scan is selected; clicking any
/// drive scans it with the chosen mode.
/// One button per drive. Left-click scans it with the drive's mode. Right-click shows that mode
/// and lets it be changed; the choice is saved for next time.
fn drives(shell: &Shell, handle: Entity<Shell>) -> Div {
    let busy = shell.is_busy();
    let current = shell.scan_root.clone();
    let mut row = div().h_flex().gap_1();
    for (index, drive) in shell.volumes.iter().enumerate() {
        let letter = drive_letter(drive);
        let selected = current.as_ref().is_some_and(|root| root.starts_with(drive));
        let choice = shell.drive_mode(letter);
        let label = drive.display().to_string();
        let pick = drive.clone();
        let click_handle = handle.clone();
        let menu_handle = handle.clone();
        row = row.child(
            div()
                .id(("drive", index))
                .context_menu(move |menu, _, _| {
                    let mut menu = menu.label(format!("Scan mode for {letter}:"));
                    if !platform::FAST_NTFS_AVAILABLE {
                        menu = menu.label(platform::FAST_NTFS_UNAVAILABLE);
                    }
                    for (name, option) in [
                        ("Auto (file table for hard disks)", ScanModeChoice::Auto),
                        ("Fast NTFS (file table)", ScanModeChoice::Fast),
                        ("Walk (folders)", ScanModeChoice::Walk),
                    ] {
                        let target = menu_handle.clone();
                        menu =
                            menu.item(PopupMenuItem::new(name).checked(choice == option).on_click(
                                move |_, _, cx| {
                                    target.update(cx, |shell, cx| {
                                        shell.set_drive_mode(letter, option, cx)
                                    });
                                },
                            ));
                    }
                    menu
                })
                .child(
                    Button::new(("drive-button", index))
                        .outline()
                        .small()
                        .compact()
                        .label(label.trim_end_matches('\\').to_string())
                        .tooltip(format!(
                            "Scan {label}. Right-click to change its scan mode."
                        ))
                        .selected(selected)
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            click_handle
                                .update(cx, |shell, cx| shell.choose_volume(pick.clone(), cx));
                        }),
                ),
        );
    }
    row
}

/// The query field. Errors and warnings float under it instead of pushing the bar taller.
fn search(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let mut field = div().relative().w_full().max_w(px(520.)).min_w(px(160.));
    if let Some(input) = shell.search_input.as_ref() {
        field = field.child(
            Input::new(input)
                .small()
                .cleanable(true)
                .prefix(Icon::new(IconName::Search).text_color(p.muted_foreground)),
        );
    }
    let toggle = handle.clone();
    let menu_button = Button::new("searches-menu")
        .small()
        .ghost()
        .label("Searches")
        .selected(shell.searches.open)
        .on_click(move |_, _, cx| toggle.update(cx, |shell, cx| shell.toggle_searches_menu(cx)));
    let back = handle.clone();
    let forward = handle.clone();
    let row = div()
        .h_flex()
        .gap_1()
        .items_center()
        .w_full()
        .max_w(px(680.))
        .child(
            Button::new("nav-back")
                .small()
                .ghost()
                .label("‹")
                .tooltip("Back (Alt+Left)")
                .disabled(!shell.nav.can_go_back())
                .on_click(move |_, _, cx| back.update(cx, |shell, cx| shell.go_back(cx))),
        )
        .child(
            Button::new("nav-forward")
                .small()
                .ghost()
                .label("›")
                .tooltip("Forward (Alt+Right)")
                .disabled(!shell.nav.can_go_forward())
                .on_click(move |_, _, cx| forward.update(cx, |shell, cx| shell.go_forward(cx))),
        );
    if shell.searches.open {
        return row.child(field).child(
            div()
                .relative()
                .child(menu_button)
                .child(deferred(searches_menu(shell, p, handle)).with_priority(2)),
        );
    }
    let field = match notes(&shell.query, shell.hash_search.note.as_deref(), p) {
        Some(notes) => field.child(deferred(notes).with_priority(1)),
        None => field,
    };
    row.child(field).child(menu_button)
}

/// Saved searches and recent ones. Clicking a row puts it in the search box.
fn searches_menu(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let saved = &shell.searches.saved;
    let history = &shell.searches.history;
    let current = shell.query.text().trim().to_string();
    let save = handle.clone();
    let mut menu = div()
        .absolute()
        .top(px(30.))
        .right_0()
        .w(px(360.))
        .v_flex()
        .gap_1()
        .p_2()
        .text_sm()
        .rounded(p.radius)
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .occlude()
        .child(
            Button::new("searches-save")
                .small()
                .outline()
                .label("Save this search")
                .disabled(current.is_empty() || saved.iter().any(|s| s.query == current))
                .on_click(move |_, _, cx| {
                    save.update(cx, |shell, cx| shell.save_current_search(cx))
                }),
        )
        .child(
            div()
                .pt_1()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("Saved"),
        );
    if saved.is_empty() {
        menu = menu.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("None yet."),
        );
    }
    for (index, item) in saved.iter().enumerate() {
        let apply = handle.clone();
        let remove = handle.clone();
        let query = item.query.clone();
        menu = menu.child(
            div()
                .h_flex()
                .gap_1()
                .items_center()
                .child(
                    div()
                        .id(("saved-search", index))
                        .flex_1()
                        .min_w_0()
                        .px_1()
                        .rounded(p.radius_sm)
                        .truncate()
                        .cursor_pointer()
                        .hover(|style| style.bg(p.background))
                        .child(item.name.clone())
                        .on_click(move |_, window, cx| {
                            let query = query.clone();
                            apply.update(cx, |shell, cx| shell.apply_search(query, window, cx))
                        }),
                )
                .child(
                    Button::new(("saved-search-delete", index))
                        .xsmall()
                        .ghost()
                        .label("Remove")
                        .on_click(move |_, _, cx| {
                            remove.update(cx, |shell, cx| shell.delete_saved_search(index, cx))
                        }),
                ),
        );
    }
    menu = menu.child(
        div()
            .pt_1()
            .text_xs()
            .text_color(p.muted_foreground)
            .child("Recent"),
    );
    if history.is_empty() {
        menu = menu.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("Press Enter in the search box to keep a search here."),
        );
    }
    for (index, query) in history.iter().enumerate() {
        let apply = handle.clone();
        let text = query.clone();
        menu = menu.child(
            div()
                .id(("recent-search", index))
                .px_1()
                .rounded(p.radius_sm)
                .truncate()
                .cursor_pointer()
                .hover(|style| style.bg(p.background))
                .child(query.clone())
                .on_click(move |_, window, cx| {
                    let text = text.clone();
                    apply.update(cx, |shell, cx| shell.apply_search(text, window, cx))
                }),
        );
    }
    if !history.is_empty() {
        let clear = handle;
        menu = menu.child(
            Button::new("searches-clear-history")
                .xsmall()
                .ghost()
                .label("Clear recent")
                .on_click(move |_, _, cx| {
                    clear.update(cx, |shell, cx| shell.clear_search_history(cx))
                }),
        );
    }
    menu
}

fn notes(query: &Query, hash_note: Option<&str>, p: Palette) -> Option<Div> {
    let mut lines: Vec<Div> = Vec::new();
    if let Some(note) = hash_note {
        lines.push(div().text_color(p.muted_foreground).child(note.to_string()));
    }
    if let Some(error) = query.error() {
        lines.push(div().text_color(p.danger).child(error.to_string()));
    }
    for warning in query.warnings() {
        lines.push(div().text_color(p.warning).child(warning.clone()));
    }
    if lines.is_empty() {
        return None;
    }
    Some(
        div()
            .absolute()
            .top(px(30.))
            .left_0()
            .right_0()
            .v_flex()
            .gap_1()
            .px_2()
            .py_1()
            .text_xs()
            .rounded(p.radius)
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .shadow_md()
            .children(lines),
    )
}

/// Logical or on-disk sizes. On-disk is disabled, with the reason in its tooltip, when the
/// scan did not record allocated sizes.
fn basis(shell: &Shell, handle: Entity<Shell>) -> ButtonGroup {
    let available = shell.tree.as_deref().is_some_and(explore::allocated_known);
    let current = shell.basis;
    ButtonGroup::new("basis")
        .outline()
        .small()
        .compact()
        .child(
            Button::new("basis-logical")
                .label("Logical")
                .tooltip("Sizes as files report them")
                .selected(current == Basis::Logical),
        )
        .child(
            Button::new("basis-allocated")
                .label("On-disk")
                .tooltip(if available {
                    "Space the files take on disk"
                } else {
                    "On-disk sizes need a Fast NTFS scan"
                })
                .selected(current == Basis::Allocated)
                .disabled(!available),
        )
        .on_click(move |clicked, _, cx| {
            let basis = if clicked.first() == Some(&1) {
                Basis::Allocated
            } else {
                Basis::Logical
            };
            handle.update(cx, |shell, cx| shell.set_basis(basis, cx));
        })
}
