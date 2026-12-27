//! The color pickers in Settings: the custom accent, each kind's treemap color, and the folder
//! swatch slots. They are gpui-kit's color picker, so each one has a palette, sliders and a hex
//! field. The pickers are created once and kept on the shell, so an open picker keeps its state
//! while Settings is open. Each picker's change event writes through to config.json.
//!
//! The picker's value and the saved value can drift (a Restore defaults click, or a config.json
//! edit). Each time Settings is built, [`sync_color_pickers`] moves every picker to the saved
//! value.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui_kit::*;
use timberstat_core::config::TreemapColors;

use super::{Shell, treemap::color};
use crate::kinds::Kind;

/// How many folder swatches the Settings page offers. The built-in palettes have at most eight.
pub const SWATCH_SLOTS: usize = 8;

/// The picker entities. Cloning copies the handles, not the pickers.
#[derive(Clone)]
pub struct ColorPickers {
    /// The custom accent. Empty when the palette's own accent is used.
    pub accent: Entity<ColorPickerState>,
    /// One picker per kind, in `Kind::ALL` order.
    pub kinds: Vec<(Kind, Entity<ColorPickerState>)>,
    /// Folder swatch slots, in order. An empty slot is not part of the custom list.
    pub swatches: Vec<Entity<ColorPickerState>>,
}

impl Shell {
    /// The pickers, created the first time Settings opens. Returns handles to them.
    pub(super) fn ensure_color_pickers(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ColorPickers {
        if let Some(pickers) = &self.color_pickers {
            return pickers.clone();
        }

        let mut subscriptions = Vec::new();

        let accent = cx.new(|cx| ColorPickerState::new(window, cx));
        subscriptions.push(cx.subscribe_in(
            &accent,
            window,
            |_shell, _, event: &ColorPickerEvent, _, cx| {
                let ColorPickerEvent::Change(value) = event;
                let accent = value.map(color::channels);
                crate::theme::set_accent_color(accent, cx);
            },
        ));

        let mut kinds = Vec::with_capacity(Kind::ALL.len());
        for kind in Kind::ALL {
            let picker = cx.new(|cx| ColorPickerState::new(window, cx));
            subscriptions.push(cx.subscribe_in(
                &picker,
                window,
                move |shell, _, event: &ColorPickerEvent, _, cx| {
                    if let ColorPickerEvent::Change(Some(value)) = event {
                        let hex = color::hex_of(*value);
                        shell.update_treemap_colors(cx, |colors| {
                            colors.set_kind_from_text(kind.id(), &hex)
                        });
                    }
                },
            ));
            kinds.push((kind, picker));
        }

        let mut swatches = Vec::with_capacity(SWATCH_SLOTS);
        for _ in 0..SWATCH_SLOTS {
            let picker = cx.new(|cx| ColorPickerState::new(window, cx));
            subscriptions.push(cx.subscribe_in(
                &picker,
                window,
                |shell, _, event: &ColorPickerEvent, _, cx| {
                    if let ColorPickerEvent::Change(Some(_)) = event {
                        shell.swatches_changed(cx);
                    }
                },
            ));
            swatches.push(picker);
        }

        let pickers = ColorPickers {
            accent,
            kinds,
            swatches,
        };
        self.color_pickers = Some(pickers.clone());
        self.color_subscriptions = subscriptions;
        pickers
    }

    /// Rewrites the folder swatches from every filled slot, in slot order.
    fn swatches_changed(&mut self, cx: &mut Context<Self>) {
        let Some(pickers) = self.color_pickers.clone() else {
            return;
        };
        let text = pickers
            .swatches
            .iter()
            .filter_map(|picker| picker.read(cx).value())
            .map(color::hex_of)
            .collect::<Vec<_>>()
            .join(", ");
        self.update_treemap_colors(cx, |colors| colors.set_swatches_from_text(&text));
    }
}

/// Moves every picker to the value the shell has saved. Called each time Settings is built, so
/// Restore defaults, or an edit to config.json, shows at once.
pub(super) fn sync_color_pickers(
    shell: &Entity<Shell>,
    pickers: &ColorPickers,
    window: &mut Window,
    cx: &mut App,
) {
    let colors: TreemapColors = shell.read(cx).treemap_colors.clone();

    // A custom accent wins; without one the picker shows the palette's primary, which is the
    // accent actually in use.
    let accent = crate::theme::current_accent(cx)
        .and_then(|(r, g, b)| color::hsla_from_hex(&format!("#{r:02x}{g:02x}{b:02x}")))
        .or_else(|| Some(cx.theme().primary));
    sync_one(&pickers.accent, accent, window, cx);

    for (kind, picker) in &pickers.kinds {
        let saved = colors
            .kinds
            .get(kind.id())
            .and_then(|hex| color::hsla_from_hex(hex))
            .unwrap_or_else(|| color::default_kind_color(*kind));
        sync_one(picker, Some(saved), window, cx);
    }

    for (index, picker) in pickers.swatches.iter().enumerate() {
        let saved = colors
            .custom
            .get(index)
            .and_then(|hex| color::hsla_from_hex(hex));
        sync_one(picker, saved, window, cx);
    }
}

/// Sets one picker to `wanted`, or clears it when `wanted` is `None`. Only changes the picker
/// when its color differs, compared as hex, so a picker the user is dragging is left alone.
fn sync_one(
    picker: &Entity<ColorPickerState>,
    wanted: Option<Hsla>,
    window: &mut Window,
    cx: &mut App,
) {
    let current = picker.read(cx).value().map(color::hex_of);
    let target = wanted.map(color::hex_of);
    if current == target {
        return;
    }
    picker.update(cx, |state, cx| match wanted {
        Some(color) => state.set_value(color, window, cx),
        None => state.clear_value(window, cx),
    });
}
