//! The workspace switcher in the bottom status bar. A ghost xsmall button shows the active
//! workspace and opens a dropdown of the built-in workspaces, then the custom ones, with a check
//! on the active one. "Manage workspaces…" opens the management dialog.

use gpui_kit::component::{
    button::{Button, ButtonVariants, DropdownButton},
    menu::PopupMenuItem,
    *,
};
use gpui_kit::*;
use timberstat_core::workspace::saved::WORKSPACE_PRESETS;

use super::Shell;

/// The switcher button. It is rebuilt with the status bar, so its label is always current.
pub(super) fn switcher(shell: &Shell, handle: Entity<Shell>) -> DropdownButton {
    let document = shell.workspaces.document();
    let active = document.active.clone();
    let label = if document.is_modified() {
        format!("{active} · modified")
    } else {
        active.clone()
    };
    let custom: Vec<String> = document
        .custom
        .iter()
        .map(|saved| saved.name.clone())
        .collect();

    DropdownButton::new("workspace-switch")
        .button(
            Button::new("workspace-switch-trigger")
                .ghost()
                .xsmall()
                .label(label),
        )
        .dropdown_menu(move |mut menu, _, _| {
            for preset in WORKSPACE_PRESETS {
                menu = menu.item(item(preset.name(), &active, &handle));
            }
            // The user's own layouts come after the built-in ones, under their own heading.
            if !custom.is_empty() {
                menu = menu.separator().label("Custom layouts");
                for name in &custom {
                    menu = menu.item(item(name, &active, &handle));
                }
            }
            let manage = handle.clone();
            menu.separator()
                .item(
                    PopupMenuItem::new("Manage workspaces…").on_click(move |_, window, cx| {
                        manage.update(cx, |shell, cx| shell.open_manage_workspaces(window, cx));
                    }),
                )
        })
}

fn item(name: &str, active: &str, handle: &Entity<Shell>) -> PopupMenuItem {
    let handle = handle.clone();
    let target = name.to_string();
    PopupMenuItem::new(name.to_string())
        .checked(name == active)
        .on_click(move |_, _, cx| {
            handle.update(cx, |shell, cx| shell.switch_workspace(&target, cx));
        })
}
