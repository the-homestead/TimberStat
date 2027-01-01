//! The keyboard shortcut editor inside Settings (`?`, or Tools → Keyboard shortcuts…).
//!
//! Commands are listed in groups, one line each: the command, then its key as keycaps. Clicking
//! the key starts a capture: the next key combination pressed becomes the new key. While a
//! capture waits, Clear leaves the command without a key and Esc or Cancel stops. Default drops a
//! change. Changes are saved to `shortcuts` in config.json and take effect the next time
//! TimberStat starts, because GPUI can only drop all key bindings at once (text editing keys
//! included).
//!
//! Each row has one button (the key) plus Default when the key was changed, so the page stays
//! light: about thirty buttons instead of three per command.

use std::collections::BTreeMap;

use gpui_kit::component::{
    button::{Button, ButtonVariants},
    kbd::Kbd,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_core::config;

use super::{
    Shell,
    keymap::{Command, commands, conflicts, keys_for, keys_parse},
    widgets::Palette,
};

/// The groups the Shortcuts page lists, in order, with the command ids in each.
pub(super) const GROUPS: [(&str, &[&str]); 5] = [
    (
        "General",
        &[
            "command_palette",
            "show_shortcuts",
            "find_files",
            "focus_search",
            "open_settings",
        ],
    ),
    (
        "Scanning",
        &[
            "open_scan_folder",
            "refresh",
            "refresh_f5",
            "stop_scan",
            "find_duplicates",
        ],
    ),
    ("Navigation", &["go_back", "go_forward", "go_up", "places"]),
    (
        "Marks and files",
        &[
            "mark",
            "mark_all",
            "invert_marks",
            "clear_marks",
            "delete",
            "properties",
            "reveal",
        ],
    ),
    (
        "View",
        &[
            "cycle_colors",
            "cycle_legend",
            "toggle_basis",
            "toggle_hidden",
            "depth_less",
            "depth_more",
            "zoom_reset",
            "toggle_dark_theme",
        ],
    ),
];

#[derive(Default)]
pub struct ShortcutsUi {
    /// The id whose new key is being captured.
    pub(super) capturing: Option<&'static str>,
    /// `shortcuts` as saved in config.json.
    pub(super) overrides: BTreeMap<String, String>,
    /// The overrides the running window was started with, to tell what needs a restart.
    started_with: BTreeMap<String, String>,
    pub(super) note: Option<String>,
    /// Takes the keys while a capture waits. Created the first time Settings opens.
    focus: Option<FocusHandle>,
}

impl ShortcutsUi {
    pub(super) fn new(overrides: BTreeMap<String, String>) -> Self {
        Self {
            started_with: overrides.clone(),
            overrides,
            ..Self::default()
        }
    }

    fn pending_restart(&self) -> bool {
        self.overrides != self.started_with
    }
}

impl Shell {
    pub(super) fn open_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.open_settings_at(super::settings::PAGE_SHORTCUTS, window, cx);
    }

    /// Creates the focus handle a key capture listens on. Without it, a capture never hears a key.
    pub(super) fn ensure_shortcut_focus(&mut self, cx: &mut Context<Self>) {
        if self.shortcuts.focus.is_none() {
            self.shortcuts.focus = Some(cx.focus_handle());
        }
    }

    fn start_capture(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_shortcut_focus(cx);
        self.shortcuts.capturing = Some(id);
        self.shortcuts.note = None;
        if let Some(focus) = &self.shortcuts.focus {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn cancel_capture(&mut self, cx: &mut Context<Self>) {
        self.shortcuts.capturing = None;
        cx.notify();
    }

    /// A key pressed while a capture waits. Escape cancels it.
    fn shortcut_key(
        &mut self,
        keystroke: &Keystroke,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.shortcuts.capturing else {
            return;
        };
        if keystroke.key == "escape" {
            self.cancel_capture(cx);
            return;
        }
        // A bare modifier is the start of a combination, not the combination.
        if matches!(
            keystroke.key.as_str(),
            "shift" | "control" | "alt" | "platform" | "function" | ""
        ) {
            return;
        }
        let keys = keys_text(keystroke);
        if !keys_parse(&keys) {
            self.shortcuts.note = Some(format!("{keys} is not a key TimberStat can bind."));
        } else {
            self.set_override(id, keys);
        }
        self.shortcuts.capturing = None;
        cx.notify();
    }

    fn set_override(&mut self, id: &'static str, keys: String) {
        let default = commands()
            .into_iter()
            .find(|c| c.id == id)
            .map(|c| c.default_keys)
            .unwrap_or_default();
        if keys == default {
            self.shortcuts.overrides.remove(id);
        } else {
            self.shortcuts.overrides.insert(id.to_owned(), keys);
        }
        self.save_shortcuts();
    }

    fn reset_shortcut(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.shortcuts.overrides.remove(id);
        self.save_shortcuts();
        cx.notify();
    }

    /// Leaves the command without a key, and ends the capture.
    fn remove_shortcut(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.shortcuts.capturing = None;
        self.shortcuts
            .overrides
            .insert(id.to_owned(), String::new());
        self.save_shortcuts();
        cx.notify();
    }

    fn save_shortcuts(&mut self) {
        let saved = config::default_config_path()
            .and_then(|path| config::store_shortcuts(&path, self.shortcuts.overrides.clone()));
        self.shortcuts.note = Some(match saved {
            Ok(()) => "Saved. New keys apply the next time TimberStat starts.".to_owned(),
            Err(error) => format!("Could not save: {error}"),
        });
    }
}

/// A keystroke as binding text: `ctrl-shift-k`, `alt-enter`, `?`.
fn keys_text(keystroke: &Keystroke) -> String {
    let m = keystroke.modifiers;
    let mut out = String::new();
    if m.control {
        out.push_str("ctrl-");
    }
    if m.alt {
        out.push_str("alt-");
    }
    // Shift is part of a typed symbol (`?`), so it is written only for named keys and letters.
    if m.shift && keystroke.key.chars().count() > 1
        || m.shift && keystroke.key.chars().all(char::is_alphabetic)
    {
        out.push_str("shift-");
    }
    if m.platform {
        out.push_str("cmd-");
    }
    out.push_str(&keystroke.key);
    out
}

/// Binding text as words a screen reader says well: `ctrl-shift-p` is `Ctrl+Shift+P`, and a
/// sequence `ctrl-k ctrl-s` is `Ctrl+K, then Ctrl+S`.
pub(super) fn keys_words(keys: &str) -> String {
    if keys.trim().is_empty() {
        return "no key".to_owned();
    }
    keys.split_whitespace()
        .map(stroke_words)
        .collect::<Vec<_>>()
        .join(", then ")
}

fn stroke_words(part: &str) -> String {
    let mut words = Vec::new();
    let mut rest = part;
    loop {
        match rest.split_once('-') {
            Some((head, tail)) if !tail.is_empty() => match modifier_word(head) {
                Some(word) => {
                    words.push(word.to_owned());
                    rest = tail;
                }
                None => break,
            },
            _ => break,
        }
    }
    words.push(key_word(rest));
    words.join("+")
}

fn modifier_word(text: &str) -> Option<&'static str> {
    Some(match text {
        "ctrl" => "Ctrl",
        "alt" => "Alt",
        "shift" => "Shift",
        "cmd" => "Cmd",
        "super" | "win" => "Win",
        "fn" => "Fn",
        _ => return None,
    })
}

fn key_word(key: &str) -> String {
    match key {
        "left" => "Left arrow".to_owned(),
        "right" => "Right arrow".to_owned(),
        "up" => "Up arrow".to_owned(),
        "down" => "Down arrow".to_owned(),
        "escape" => "Esc".to_owned(),
        _ => {
            let mut chars = key.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

/// The operating system keycaps are drawn for.
fn host_os() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    }
}

/// Keycaps for binding text. A part GPUI cannot read is shown as it is written.
fn keycaps(keys: &str) -> Div {
    let mut caps = div().h_flex().gap_1().items_center();
    for (index, part) in keys.split_whitespace().enumerate() {
        if index > 0 {
            caps = caps.child(div().text_xs().child("then"));
        }
        caps = caps.child(match Keystroke::parse_with_os(part, host_os()).ok() {
            Some(stroke) => Kbd::new(stroke),
            None => Kbd::label(part.to_owned()),
        });
    }
    caps
}

/// What the Shortcuts page says above the list: clashes, the save result, or that a restart
/// is needed. `None` when there is nothing to say.
pub(super) fn status(shell: &Shell, p: Palette) -> Option<AnyElement> {
    let ui = &shell.shortcuts;
    let clashes = conflicts(&ui.overrides);
    let mut lines: Vec<AnyElement> = Vec::new();
    if !clashes.is_empty() {
        let list: Vec<String> = clashes
            .iter()
            .map(|(keys, ids)| format!("{}: {}", keys_words(keys), ids.join(", ")))
            .collect();
        lines.push(
            div()
                .text_sm()
                .text_color(p.danger)
                .child(format!(
                    "The same key is on two commands ({}). The later one wins.",
                    list.join("; ")
                ))
                .into_any_element(),
        );
    }
    if let Some(note) = &ui.note {
        lines.push(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child(note.clone())
                .into_any_element(),
        );
    } else if ui.pending_restart() {
        lines.push(
            div()
                .text_sm()
                .text_color(p.warning)
                .child("Changed keys apply the next time TimberStat starts.")
                .into_any_element(),
        );
    }
    (!lines.is_empty()).then(|| {
        div()
            .id("shortcut-status")
            .v_flex()
            .gap_1()
            .children(lines)
            .into_any_element()
    })
}

/// One group of the Shortcuts page, as compact rows.
pub(super) fn group_panel(
    shell: &Shell,
    p: Palette,
    handle: Entity<Shell>,
    group: usize,
) -> AnyElement {
    let ui = &shell.shortcuts;
    let clashes = conflicts(&ui.overrides);
    let ids: &[&str] = GROUPS.get(group).map_or(&[], |(_, ids)| *ids);
    let all = commands();
    let mut rows = div()
        .id(("shortcut-group", group))
        .debug_selector(move || format!("shortcut-group-{group}"))
        .v_flex()
        .gap_0p5();
    for (index, command) in all.iter().enumerate() {
        if !ids.contains(&command.id) {
            continue;
        }
        let clash = clashes.iter().any(|(_, ids)| ids.contains(&command.id));
        rows = rows.child(row(command, index, ui, clash, p, &handle));
    }
    rows.into_any_element()
}

/// One command: its name (and whether it is off while typing), its key, and Default when the
/// key was changed. While its key is captured, Clear and Cancel stand in for Default.
fn row(
    command: &Command,
    index: usize,
    ui: &ShortcutsUi,
    clash: bool,
    p: Palette,
    handle: &Entity<Shell>,
) -> AnyElement {
    let id = command.id;
    let label = command.label;
    let keys = keys_for(&ui.overrides, command).to_owned();
    let capturing = ui.capturing == Some(id);
    let changed = ui.overrides.contains_key(id);

    let spoken = if capturing {
        format!("{label}: press the new keys, or Escape to cancel")
    } else if clash {
        format!(
            "Change the key for {label}. Now {}, which another command also uses",
            keys_words(&keys)
        )
    } else {
        format!("Change the key for {label}. Now {}", keys_words(&keys))
    };

    let key_button = {
        let change = handle.clone();
        let shown: AnyElement = if capturing {
            div().text_xs().child("Press keys…").into_any_element()
        } else if keys.is_empty() {
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("Not set")
                .into_any_element()
        } else {
            keycaps(&keys).into_any_element()
        };
        let mut button = Button::new(("shortcut-change", index))
            .debug_selector(move || format!("shortcut-change-{index}"))
            .small()
            .accessibility_label(spoken)
            .child(shown)
            .on_click(move |_, window, cx| {
                change.update(cx, |shell, cx| shell.start_capture(id, window, cx))
            });
        button = if capturing {
            button.primary()
        } else if clash {
            button.danger()
        } else {
            button.ghost()
        };
        button
    };

    let actions: AnyElement = if capturing {
        let clear = handle.clone();
        let cancel = handle.clone();
        div()
            .h_flex()
            .gap_1()
            .child(
                Button::new(("shortcut-clear", index))
                    .xsmall()
                    .ghost()
                    .label("Clear")
                    .accessibility_label(format!("Leave {label} without a key"))
                    .on_click(move |_, _, cx| {
                        clear.update(cx, |shell, cx| shell.remove_shortcut(id, cx))
                    }),
            )
            .child(
                Button::new(("shortcut-cancel", index))
                    .xsmall()
                    .ghost()
                    .label("Cancel")
                    .on_click(move |_, _, cx| {
                        cancel.update(cx, |shell, cx| shell.cancel_capture(cx))
                    }),
            )
            .into_any_element()
    } else if changed {
        let reset = handle.clone();
        Button::new(("shortcut-reset", index))
            .xsmall()
            .ghost()
            .label("Default")
            .accessibility_label(format!("Restore the default key for {label}"))
            .on_click(move |_, _, cx| reset.update(cx, |shell, cx| shell.reset_shortcut(id, cx)))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let mut line = div()
        .id(("shortcut-row", index))
        .h_flex()
        .items_center()
        .gap_3()
        .px_2()
        .py_1()
        .rounded(p.radius_sm)
        .hover(|style| style.bg(p.border.opacity(0.25)))
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().truncate().child(label))
                .when(command.browse, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child("Off while typing in a field"),
                    )
                }),
        )
        .child(key_button)
        .child(div().w(px(112.)).h_flex().justify_end().child(actions));

    // Only the row being captured listens for keys, so one element at a time tracks the handle.
    if capturing && let Some(focus) = &ui.focus {
        let keys = handle.clone();
        line = line
            .track_focus(focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let keystroke = event.keystroke.clone();
                keys.update(cx, |shell, cx| shell.shortcut_key(&keystroke, window, cx));
                cx.stop_propagation();
            });
    }
    line.into_any_element()
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
