//! The Themes page: the palettes the app can wear, their colours and their corners.
//!
//! The design follows the web customizer: a grid of palette tiles (the application look, the
//! shadcn families, then the four Catppuccin flavours with their accent swatches), a row of
//! primary-colour presets, and a row of corner radii. Every tile is live: clicking it applies
//! the palette at once through [`crate::theme::set_theme_selection`].

use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_core::theme_palette::{self, Palette, Token};
use timberstat_core::theme_selection::{RADII, ThemeSelection};

use super::Shell;

/// The Themes page.
pub(super) fn themes_page(shell: Entity<Shell>) -> SettingPage {
    SettingPage::new("Themes")
        .description("Palettes, colours and corners.")
        .groups(vec![
            SettingGroup::new()
                .title("Palette")
                .items(vec![SettingItem::render({
                    let shell = shell.clone();
                    move |_, _, cx| palette_grid(&shell, cx)
                })]),
            SettingGroup::new()
                .title("Colour")
                .items(vec![SettingItem::render({
                    let shell = shell.clone();
                    move |_, _, cx| colour_row(&shell, cx)
                })]),
            SettingGroup::new()
                .title("Corners")
                .items(vec![SettingItem::render({
                    let shell = shell.clone();
                    move |_, _, cx| radius_row(&shell, cx)
                })]),
        ])
}

/// The colour a token carries: the palette's own, or the live theme's when there is no palette
/// (the "Application" tile).
fn token_colour(token: Token, palette: Option<Palette>, cx: &App) -> Hsla {
    match palette {
        Some(palette) => rgba(palette.get(token)).into(),
        None => match token {
            Token::Primary => cx.theme().primary,
            Token::Accent => cx.theme().accent,
            Token::Muted => cx.theme().muted,
            _ => cx.theme().background,
        },
    }
}

/// The palette picker grid: the application look, the shadcn families, then Catppuccin.
fn palette_grid(_shell: &Entity<Shell>, cx: &App) -> AnyElement {
    let selection = crate::theme::current_selection(cx);
    let active_family = selection.family.clone();

    let mut tiles: Vec<AnyElement> = Vec::new();

    // The "keep the application look" tile.
    tiles.push(theme_tile(
        "theme-default".into(),
        "Application",
        None,
        active_family.is_none(),
        ThemeSelection::default(),
        cx,
    ));

    // Shadcn families: one tile each, in the mode the family ships (dark families show dark).
    for family in theme_palette::FAMILIES.iter() {
        let family = *family;
        let dark = family.dark.is_dark();
        let palette = if dark { family.dark } else { family.light };
        let is_active = selection.family.as_deref() == Some(family.id);

        tiles.push(theme_tile(
            format!("family-{}", family.id).into(),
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

    // Catppuccin flavours: the base tile, then one swatch per accent.
    for flavour in theme_palette::CATPPUCCIN.iter() {
        let flavour = *flavour;
        let id = flavour.id;
        let is_active = selection.family.as_deref() == Some(id);

        tiles.push(theme_tile(
            format!("flavour-{}", id).into(),
            flavour.label,
            Some(flavour.base),
            is_active,
            ThemeSelection {
                family: Some(format!("catppuccin-{}", id)),
                ..ThemeSelection::default()
            },
            cx,
        ));

        for (accent_id, accent_rgb) in flavour.accents.iter().copied() {
            let is_accent_active = selection.family.as_deref() == Some(id)
                && selection.accent.as_deref() == Some(accent_id);

            tiles.push(accent_tile(
                format!("accent-{}-{}", id, accent_id).into(),
                accent_id,
                accent_rgb,
                is_accent_active,
                id,
                cx,
            ));
        }
    }

    div().flex_wrap().gap_2().children(tiles).into_any_element()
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
    let background = token_colour(Token::Background, palette, cx);
    let primary = token_colour(Token::Primary, palette, cx);
    let muted = token_colour(Token::Muted, palette, cx);
    let accent = token_colour(Token::Accent, palette, cx);
    let border = if is_active {
        cx.theme().primary
    } else {
        cx.theme().border
    };
    let check = cx.theme().primary;
    let radius = cx.theme().radius;

    div()
        .id(id)
        .p_3()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .cursor_pointer()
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
                    h_flex()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .child(div().h(px(6.)).w(relative(0.75)).rounded_sm().bg(primary)),
                )
                .when(palette.is_some(), |this| {
                    this.child(
                        v_flex()
                            .gap_1p5()
                            .p_1()
                            .overflow_hidden()
                            .rounded_sm()
                            .bg(muted)
                            .child(
                                h_flex().gap_1p5().child(
                                    div().h(px(16.)).w(relative(0.5)).rounded_sm().bg(accent),
                                ),
                            ),
                    )
                }),
        )
        .into_any_element()
}

/// One Catppuccin accent swatch: a chip painted in the accent colour.
fn accent_tile(
    id: SharedString,
    label: &str,
    accent_rgb: u32,
    is_active: bool,
    flavour_id: &str,
    cx: &App,
) -> AnyElement {
    let swatch: Hsla = rgba(accent_rgb).into();
    let border = if is_active {
        cx.theme().primary
    } else {
        cx.theme().border
    };
    let radius = cx.theme().radius;
    let flavour_id = flavour_id.to_string();
    let label = label.to_string();
    let click_label = label.clone();

    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let mut sel = crate::theme::current_selection(cx);
            sel.family = Some(format!("catppuccin-{}", flavour_id));
            sel.accent = Some(click_label.clone());
            crate::theme::set_theme_selection(sel, cx);
        })
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(swatch)
                .child(label),
        )
        .into_any_element()
}

/// The colour row: the primary-colour presets the shadcn families expose.
fn colour_row(_shell: &Entity<Shell>, cx: &App) -> AnyElement {
    let selection = crate::theme::current_selection(cx);
    let radius = cx.theme().radius;
    let active = cx.theme().primary;

    v_flex()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child("Primary overrides"),
        )
        .child(
            div()
                .flex_wrap()
                .gap_2()
                .children(theme_palette::PRIMARIES.iter().map(|primary| {
                    let id = primary.id;
                    let label = primary.label;
                    let bg: Hsla = rgba(primary.primary).into();
                    let fg: Hsla = rgba(primary.primary_foreground).into();
                    let ring: Hsla = rgba(primary.ring).into();
                    let is_selected = selection.primary.as_deref() == Some(id);
                    let border = if is_selected { active } else { ring };

                    div()
                        .id(SharedString::from(format!("primary-{}", id)))
                        .p_2()
                        .rounded(radius)
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let mut sel = crate::theme::current_selection(cx);
                            sel.primary = Some(id.to_string());
                            crate::theme::set_theme_selection(sel, cx);
                        })
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg)
                                        .child(label),
                                )
                                .when(is_selected, |this| {
                                    this.child(div().text_xs().text_color(fg).child("✓"))
                                }),
                        )
                })),
        )
        .into_any_element()
}

/// The radius row: the corner radii the picker offers.
fn radius_row(_shell: &Entity<Shell>, cx: &App) -> AnyElement {
    let selection = crate::theme::current_selection(cx);
    let active = cx.theme().primary;
    let idle = cx.theme().border;

    v_flex()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child("Radius"),
        )
        .child(
            div()
                .flex_wrap()
                .gap_2()
                .children(RADII.iter().map(|&radius| {
                    let is_selected = selection.radius == Some(radius);
                    let border = if is_selected { active } else { idle };

                    div()
                        .id(SharedString::from(format!("radius-{}", radius)))
                        .p_2()
                        .rounded_md()
                        .bg(rgba(0xf0f0f0))
                        .border_1()
                        .border_color(border)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let mut sel = crate::theme::current_selection(cx);
                            sel.radius = Some(radius);
                            crate::theme::set_theme_selection(sel, cx);
                        })
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .child(format!("{radius}px")),
                        )
                })),
        )
        .into_any_element()
}
