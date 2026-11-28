//! The keyboard shortcut list and editor (`?`, or Tools → Keyboard shortcuts…).
//!
//! Every bindable command is listed with its key. Change captures the next key combination
//! pressed; Remove leaves the command without a key; Default drops the override. Changes are
//! saved to `shortcuts` in config.json and take effect the next time TimberStat starts, because
//! GPUI can only drop all key bindings at once (text editing keys included).

use std::collections::BTreeMap;

use gpui_kit::component::{
    button::{Button, ButtonVariants},
    scroll::*,
    tag::Tag,
    *,
};
use gpui_kit::*;
use timberstat_core::config;

use super::{
    Shell,
    keymap::{commands, conflicts, keys_for, keys_parse},
    widgets::Palette,
};

#[derive(Default)]
pub struct ShortcutsUi {
    pub(super) open: bool,
    /// The id whose new key is being captured.
    pub(super) capturing: Option<&'static str>,
    /// `shortcuts` as saved in config.json.
    pub(super) overrides: BTreeMap<String, String>,
    /// The overrides the running window was started with, to tell what needs a restart.
    started_with: BTreeMap<String, String>,
    pub(super) note: Option<String>,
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
        self.shortcuts.open = true;
        self.shortcuts.capturing = None;
        self.shortcuts.note = None;
        let focus = self
            .shortcuts
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcuts.open = false;
        self.shortcuts.capturing = None;
        self.key_focus.focus(window, cx);
        cx.notify();
    }

    fn start_capture(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcuts.capturing = Some(id);
        self.shortcuts.note = None;
        if let Some(focus) = &self.shortcuts.focus {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// A key pressed while the editor has focus. Escape cancels a capture, or closes the list.
    fn shortcut_key(&mut self, keystroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.shortcuts.capturing else {
            if keystroke.key == "escape" {
                self.close_shortcuts(window, cx);
            }
            return;
        };
        if keystroke.key == "escape" {
            self.shortcuts.capturing = None;
            cx.notify();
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

    fn remove_shortcut(&mut self, id: &'static str, cx: &mut Context<Self>) {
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

/// The shortcut list, when open.
pub(super) fn overlay(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Option<Div> {
    let ui = &shell.shortcuts;
    if !ui.open {
        return None;
    }
    let clashes = conflicts(&ui.overrides);
    let mut rows = div().v_flex().gap_1();
    for (index, command) in commands().into_iter().enumerate() {
        let id = command.id;
        let keys = keys_for(&ui.overrides, &command).to_owned();
        let clash = clashes.iter().any(|(_, ids)| ids.contains(&id));
        let capturing = ui.capturing == Some(id);
        let shown = if capturing {
            "Press keys… (Esc cancels)".to_owned()
        } else if keys.is_empty() {
            "—".to_owned()
        } else {
            keys.clone()
        };
        let changed = ui.overrides.contains_key(id);
        let change = handle.clone();
        let remove = handle.clone();
        let reset = handle.clone();
        rows = rows.child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .text_sm()
                .child(div().flex_1().min_w_0().truncate().child(command.label))
                .children(command.browse.then(|| {
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child("not while typing")
                }))
                .child(
                    div()
                        .w(px(170.))
                        .flex_shrink_0()
                        .px_2()
                        .rounded_sm()
                        .border_1()
                        .border_color(if clash { p.danger } else { p.border })
                        .text_color(if capturing { p.warning } else { p.foreground })
                        .font_family("monospace")
                        .child(shown),
                )
                .child(
                    Button::new(("shortcut-change", index))
                        .xsmall()
                        .outline()
                        .label("Change")
                        .on_click(move |_, window, cx| {
                            change.update(cx, |shell, cx| shell.start_capture(id, window, cx))
                        }),
                )
                .child(
                    Button::new(("shortcut-remove", index))
                        .xsmall()
                        .ghost()
                        .label("Remove")
                        .disabled(keys.is_empty())
                        .on_click(move |_, _, cx| {
                            remove.update(cx, |shell, cx| shell.remove_shortcut(id, cx))
                        }),
                )
                .child(
                    Button::new(("shortcut-reset", index))
                        .xsmall()
                        .ghost()
                        .label("Default")
                        .disabled(!changed)
                        .on_click(move |_, _, cx| {
                            reset.update(cx, |shell, cx| shell.reset_shortcut(id, cx))
                        }),
                ),
        );
    }
    let mut body = div().v_flex().gap_3();
    if !clashes.is_empty() {
        let list: Vec<String> = clashes
            .iter()
            .map(|(keys, ids)| format!("{keys}: {}", ids.join(", ")))
            .collect();
        body = body.child(div().text_sm().text_color(p.danger).child(format!(
            "Same key on two commands ({}). The later one wins.",
            list.join("; ")
        )));
    }
    if let Some(note) = &ui.note {
        body = body.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child(note.clone()),
        );
    } else if ui.pending_restart() {
        body = body.child(
            div()
                .text_sm()
                .text_color(p.warning)
                .child("Changed keys apply the next time TimberStat starts."),
        );
    }
    body = body.child(
        div()
            .h(px(420.))
            .w_full()
            .child(div().size_full().overflow_y_scrollbar().pr_2().child(rows)),
    );
    let close = handle.clone();
    body = body.child(
        div().h_flex().justify_end().child(
            Button::new("shortcuts-close")
                .outline()
                .label("Close")
                .on_click(move |_, window, cx| {
                    close.update(cx, |shell, cx| shell.close_shortcuts(window, cx))
                }),
        ),
    );
    let mut frame =
        super::fileops_ui::dialog_frame("Keyboard shortcuts", Tag::secondary().child("?"), body, p);
    if let Some(focus) = &ui.focus {
        let keys = handle;
        frame = frame
            .track_focus(focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let keystroke = event.keystroke.clone();
                keys.update(cx, |shell, cx| shell.shortcut_key(&keystroke, window, cx));
                cx.stop_propagation();
            });
    }
    Some(frame)
}
