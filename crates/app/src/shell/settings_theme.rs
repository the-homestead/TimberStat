//! The Themes page: the palette the app wears, its accent and its corners.
//!
//! One grid of palette tiles (the shadcn families, the Neutral default first, then Catppuccin
//! flavours). Then the Accent group: a custom `#RRGGBB` field, then swatches that follow the
//! chosen palette (a Catppuccin flavour's accents, or a shadcn family's primaries). A
//! corner-radius row ends the page. Every tile is live: clicking it applies the palette at once
//! through [`crate::theme::set_theme_selection`].

use gpui_kit::component::button::Button;
use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_core::config::ThemePreference;
use timberstat_core::theme_palette::{self, Palette, Token};
use timberstat_core::theme_selection::{RADII, ThemeSelection};

use super::{
    Shell,
    color_pickers::{ColorPickers, sync_color_pickers},
};

/// The Themes page: palette, accent and corner radius.
pub(super) fn themes_page(shell: Entity<Shell>, pickers: ColorPickers) -> SettingPage {
    SettingPage::new("Themes")
        .description("Light, dark or high contrast, the palette, its accent and the corners.")
        .groups(vec![
            SettingGroup::new()
                .title("Theme")
                .items(vec![theme_mode_item()]),
            SettingGroup::new()
                .title("Palette")
                .items(vec![SettingItem::render({
                    let shell = shell.clone();
                    move |_, _, cx| palette_grid(&shell, cx)
                })]),
            SettingGroup::new().title("Accent").items(vec![
                accent_item(&shell, &pickers),
                SettingItem::render({
                    let shell = shell.clone();
                    move |_, _, cx| color_section(&shell, cx)
                }),
            ]),
            SettingGroup::new()
                .title("Radius")
                .items(vec![SettingItem::render({
                    let shell = shell.clone();
                    move |_, _, cx| radius_row(&shell, cx)
                })]),
        ])
}

/// The color a token carries: the palette's own, or the live theme's when there is no palette
/// (the Application look with no family chosen).
fn token_color(token: Token, palette: Option<Palette>, cx: &App) -> Hsla {
    match palette {
        Some(palette) => rgba(palette.get(token)).into(),
        None => match token {
            Token::Primary => cx.theme().primary,
            Token::Accent => cx.theme().accent,
            Token::Muted => cx.theme().muted,
            Token::Border => cx.theme().border,
            Token::Foreground => cx.theme().foreground,
            _ => cx.theme().background,
        },
    }
}

/// The palette picker grid: the shadcn families (Neutral first), the editor schemes,
/// then Catppuccin.
fn palette_grid(_shell: &Entity<Shell>, cx: &App) -> AnyElement {
    let selection = crate::theme::current_selection(cx);

    let mut tiles: Vec<AnyElement> = Vec::new();

    // Shadcn families: one tile each, in the mode the family ships (dark families show dark).
    // Neutral is the application default, so it is also the active tile when no family is set.
    for family in theme_palette::families() {
        let family = *family;
        let dark = family.dark.is_dark();
        let palette = if dark { family.dark } else { family.light };
        let is_default = family.id == theme_palette::DEFAULT_FAMILY && selection.family.is_none();
        let is_active = is_default || selection.family.as_deref() == Some(family.id);

        tiles.push(theme_tile(
            format!("family-{}{}", family.id, family.label).into(),
            family.label,
            Some(palette),
            is_active,
            ThemeSelection {
                family: Some(family.id.to_string()),
                ..ThemeSelection::default()
            },
            cx,
        ));
    }

    // Catppuccin flavours: one tile each. The accent swatches for the chosen flavour live in
    // the Color section below, not inline here.
    for flavour in theme_palette::CATPPUCCIN.iter() {
        let flavour = *flavour;
        let flavour_id = theme_palette::catppuccin_id(&flavour);
        let is_active = selection.family.as_deref() == Some(flavour_id.as_str());

        tiles.push(theme_tile(
            format!("flavour-{}{}", flavour.id, flavour.label).into(),
            flavour.label,
            Some(flavour.base),
            is_active,
            ThemeSelection {
                family: Some(flavour_id),
                ..ThemeSelection::default()
            },
            cx,
        ));
    }

    div()
        .grid()
        .grid_cols(4)
        .gap_3()
        .children(tiles)
        .into_any_element()
}

/// One palette tile: its label, a check when it is the active one, and a small preview.
fn theme_tile(
    id: SharedString,
    label: &str,
    palette: Option<Palette>,
    is_active: bool,
    sel: ThemeSelection,
    cx: &App,
) -> AnyElement {
    let background = token_color(Token::Background, palette, cx);
    let primary = token_color(Token::Primary, palette, cx);
    let muted = token_color(Token::Muted, palette, cx);
    let accent = token_color(Token::Accent, palette, cx);
    // The edge belongs to the palette being previewed, not to whatever theme happens to be
    // live. Slate, Stone, Zinc and Gray all draw a 10%-white edge; taking the live theme's
    // edge instead drew them with a hard white outline.
    let border = if is_active {
        cx.theme().primary
    } else {
        token_color(Token::Border, palette, cx)
    };
    let check = cx.theme().primary;
    let ring = cx.theme().ring;
    let radius = cx.theme().radius;

    div()
        .id(id)
        .p_3()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .tab_index(0)
        .role(Role::Button)
        .aria_label(format!("{label} palette"))
        .aria_toggled(if is_active {
            Toggled::True
        } else {
            Toggled::False
        })
        .focus_visible(|style| style.border_color(ring).border_2())
        .on_click(move |_, _, cx| crate::theme::set_theme_selection(sel.clone(), cx))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(label.to_string()),
                )
                .when(is_active, |this| {
                    this.child(div().text_xs().text_color(check).child("✓"))
                }),
        )
        .child(
            v_flex()
                .gap_2()
                .p_2()
                .overflow_hidden()
                .rounded(radius)
                .bg(background)
                .child(
                    h_flex().gap_2().items_center().justify_between().child(
                        div()
                            .h(px(6.))
                            .w(relative(0.75))
                            .rounded(radius)
                            .bg(primary),
                    ),
                )
                .when(palette.is_some(), |this| {
                    this.child(
                        v_flex()
                            .gap_1p5()
                            .p_1()
                            .overflow_hidden()
                            .rounded(radius)
                            .bg(muted)
                            .child(h_flex().gap_1p5().child(
                                div().h(px(16.)).w(relative(0.5)).rounded(radius).bg(accent),
                            )),
                    )
                }),
        )
        .into_any_element()
}

/// One Catppuccin accent swatch: the color itself over its name.
///
/// The color has to *be* the color — a filled circle — not its name painted in that color,
/// which reads as a label rather than a choice.
fn accent_tile(
    id: SharedString,
    label: &str,
    accent_rgb: u32,
    is_active: bool,
    flavour_id: &str,
    cx: &App,
) -> AnyElement {
    let swatch: Hsla = rgba(accent_rgb).into();
    let ring = if is_active {
        cx.theme().primary
    } else {
        cx.theme().border
    };
    let muted = cx.theme().muted_foreground;
    let radius = cx.theme().radius;
    let flavour_id = flavour_id.to_string();
    let label = label.to_string();
    let click_label = label.clone();

    h_flex()
        .id(id)
        .w(px(116.))
        .p_2()
        .gap_2()
        .items_center()
        .cursor_pointer()
        .rounded(radius)
        .border_1()
        .border_color(ring)
        .when(is_active, |this| this.bg(cx.theme().muted.opacity(0.5)))
        .on_click(move |_, _, cx| {
            let mut sel = crate::theme::current_selection(cx);
            sel.family = Some(format!("catppuccin-{}", flavour_id));
            sel.accent = Some(click_label.clone());
            crate::theme::set_palette_accent(sel, cx);
        })
        .child(
            div()
                .size_6()
                .flex_shrink_0()
                .rounded_full()
                .bg(swatch)
                .border_2()
                .border_color(ring),
        )
        .child(div().text_xs().text_color(muted).truncate().child(label))
        .into_any_element()
}

/// One primary-color swatch: the color itself over its name.
///
/// The name is always painted in the theme's muted foreground. Painting it in the swatch's
/// own `primary-foreground` made Emerald and Amber unreadable — their foreground is near
/// black, which vanishes against a dark theme.
fn primary_tile(
    id: SharedString,
    label: &str,
    bg: Hsla,
    ring: Hsla,
    is_selected: bool,
    cx: &App,
) -> AnyElement {
    let label = label.to_string();
    let click_label = label.clone();
    let swatch_ring = if is_selected { ring } else { cx.theme().border };
    let label_color = if is_selected {
        cx.theme().foreground
    } else {
        cx.theme().muted_foreground
    };
    let radius = cx.theme().radius;

    h_flex()
        .id(id)
        .w(px(116.))
        .p_2()
        .gap_2()
        .items_center()
        .cursor_pointer()
        .rounded(radius)
        .border_1()
        .border_color(if is_selected {
            cx.theme().primary
        } else {
            cx.theme().border
        })
        .when(is_selected, |this| this.bg(cx.theme().muted.opacity(0.5)))
        .on_click(move |_, _, cx| {
            let mut sel = crate::theme::current_selection(cx);
            sel.primary = Some(click_label.clone());
            crate::theme::set_palette_accent(sel, cx);
        })
        .child(
            div()
                .size_6()
                .flex_shrink_0()
                .rounded_full()
                .bg(bg)
                .border_2()
                .border_color(swatch_ring),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(label_color)
                .truncate()
                .child(label),
        )
        .into_any_element()
}

/// The theme mode: follow the system, light, dark or high contrast.
fn theme_mode_item() -> SettingItem {
    SettingItem::new(
        "Theme mode",
        SettingField::dropdown(
            vec![
                ("system".into(), "Follow the system".into()),
                ("light".into(), "Light".into()),
                ("dark".into(), "Dark".into()),
                ("high_contrast".into(), "High contrast".into()),
            ],
            |cx: &App| {
                match crate::theme::current_preference(cx) {
                    ThemePreference::System => "system",
                    ThemePreference::Light => "light",
                    ThemePreference::Dark => "dark",
                    ThemePreference::HighContrast => "high_contrast",
                }
                .into()
            },
            |value: SharedString, cx: &mut App| {
                let preference = match value.as_ref() {
                    "light" => ThemePreference::Light,
                    "dark" => ThemePreference::Dark,
                    "high_contrast" => ThemePreference::HighContrast,
                    _ => ThemePreference::System,
                };
                crate::theme::set_theme_preference(preference, cx);
            },
        ),
    )
    .description(
        "Follow the system switches with Windows or the desktop. High contrast uses solid colors \
         and a bright focus ring.",
    )
}

/// The custom accent: a color picker. The button returns the accent to the palette's own.
fn accent_item(shell: &Entity<Shell>, pickers: &ColorPickers) -> SettingItem {
    let shell = shell.clone();
    let pickers = pickers.clone();
    let accent = pickers.accent.clone();
    SettingItem::new(
        "Custom accent",
        SettingField::render(move |_, _, _| {
            let shell = shell.clone();
            let pickers = pickers.clone();
            h_flex()
                .gap_2()
                .items_center()
                .child(ColorPicker::new(&accent).accessibility_label("Custom accent"))
                .child(
                    Button::new("use-palette-accent")
                        .outline()
                        .small()
                        .label("Use the palette's accent")
                        .on_click(move |_, window, cx| {
                            crate::theme::set_accent_color(None, cx);
                            sync_color_pickers(&shell, &pickers, window, cx);
                        }),
                )
        }),
    )
    .description(
        "Shows the accent in use. Pick a color to override the palette's accent; use the button \
         to return to the palette's own.",
    )
}

/// The color section: one section whose contents follow the chosen theme.
///
/// A Catppuccin flavour shows its accent swatches; a shadcn family shows its primary
/// presets; no theme (the Application look) offers nothing to recolor here.
fn color_section(_shell: &Entity<Shell>, cx: &App) -> AnyElement {
    let selection = crate::theme::current_selection(cx);
    let family = selection.family.as_deref();

    // Catppuccin flavour: show its accent swatches.
    if let Some(family_id) = family {
        if let Some(flavour) = theme_palette::catppuccin(family_id) {
            let active = selection.accent.as_deref();
            let tiles: Vec<AnyElement> = flavour
                .accents
                .iter()
                .copied()
                .map(|(accent_id, accent_rgb)| {
                    let is_active = active == Some(accent_id);
                    accent_tile(
                        format!("accent-{}-{}", flavour.id, accent_id).into(),
                        accent_id,
                        accent_rgb,
                        is_active,
                        flavour.id,
                        cx,
                    )
                })
                .collect();
            return div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(tiles)
                .into_any_element();
        }

        // Shadcn family: show its primary presets.
        if theme_palette::families().any(|f| f.id == family_id) {
            let active = selection.primary.as_deref();
            let tiles: Vec<AnyElement> = theme_palette::PRIMARIES
                .iter()
                .map(|primary| {
                    let is_selected = active == Some(primary.id);
                    let bg: Hsla = rgba(primary.primary).into();
                    let ring: Hsla = rgba(primary.ring).into();
                    primary_tile(primary.id.into(), primary.label, bg, ring, is_selected, cx)
                })
                .collect();
            return div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(tiles)
                .into_any_element();
        }
    }

    // Application look: no palette, so no accent swatches. The custom accent field above still works.
    let radius = cx.theme().radius;
    div()
        .p_3()
        .gap_1()
        .rounded(radius)
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().muted.opacity(0.1))
        .child(div().text_sm().child("No theme selected"))
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Pick a palette above to choose its colors."),
        )
        .into_any_element()
}

/// The radius row: the corner radii the picker offers.
///
/// A horizontal row of compact cards, each a live preview — a box drawn at the radius it
/// offers — so the choice is read at a glance instead of being a number in a box. The label
/// uses the theme's own foregrounds, so it stays legible in both light and dark.
fn radius_row(_shell: &Entity<Shell>, cx: &App) -> AnyElement {
    let selection = crate::theme::current_selection(cx);
    let primary = cx.theme().primary;
    let border = cx.theme().border;
    let muted = cx.theme().muted;
    let foreground = cx.theme().foreground;
    let muted_foreground = cx.theme().muted_foreground;
    let radius = cx.theme().radius;

    h_flex()
        .gap_3()
        .children(RADII.iter().map(|&option| {
            let is_selected = selection.radius == Some(option);
            let ring = if is_selected { primary } else { border };
            let label_color = if is_selected {
                foreground
            } else {
                muted_foreground
            };

            v_flex()
                .id(SharedString::from(format!("radius-{option}")))
                .w(px(72.))
                .p_2()
                .items_center()
                .gap_1p5()
                .cursor_pointer()
                .rounded(radius)
                .border_1()
                .border_color(ring)
                .when(is_selected, |this| this.bg(muted.opacity(0.5)))
                .on_click(move |_, _, cx| {
                    let mut sel = crate::theme::current_selection(cx);
                    sel.radius = Some(option);
                    crate::theme::set_theme_selection(sel, cx);
                })
                .child(
                    // The preview: a square drawn at the radius being offered.
                    div()
                        .size_8()
                        .flex_shrink_0()
                        .rounded(px(f32::from(option)))
                        .bg(muted)
                        .border_1()
                        .border_color(ring)
                        .child(div().size_2().rounded_full().bg(primary)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(label_color)
                        .child(format!("{option}px")),
                )
        }))
        .into_any_element()
}
