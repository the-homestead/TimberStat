use gpui_kit::component::theme::ThemeColor;
use gpui_kit::rgba;
use timberstat_core::config::ThemePreference;
use timberstat_core::theme_palette::{self, Palette, Token};
use timberstat_core::theme_selection::ThemeSelection;

use super::paint_palette;

fn painted(palette: Palette) -> ThemeColor {
    let mut colors = ThemeColor::default();
    paint_palette(&mut colors, palette);
    colors
}

#[test]
fn a_palette_paints_the_colour_slots() {
    let palette = theme_palette::family("ghibli").expect("ghibli").light;
    let colors = painted(palette);
    assert_eq!(
        colors.background,
        rgba(palette.get(Token::Background)).into()
    );
    assert_eq!(
        colors.foreground,
        rgba(palette.get(Token::Foreground)).into()
    );
    assert_eq!(colors.primary, rgba(palette.get(Token::Primary)).into());
    assert_eq!(colors.border, rgba(palette.get(Token::Border)).into());
    assert_eq!(colors.chart_1, rgba(palette.get(Token::Chart1)).into());
}

#[test]
fn a_dark_palette_paints_a_dark_surface() {
    let palette = theme_palette::family("ghibli").expect("ghibli").dark;
    let colors = painted(palette);
    assert!(
        colors.background.l < colors.foreground.l,
        "the dark surface is dimmer than its text"
    );
}

#[test]
fn a_selection_resolves_to_the_palette_the_picker_shows() {
    let selection = ThemeSelection {
        family: Some("catppuccin-mocha".into()),
        ..ThemeSelection::default()
    };
    let resolved = selection
        .resolve(ThemePreference::Light, false)
        .expect("mocha resolves");
    assert!(resolved.dark);
    let flavour = theme_palette::catppuccin("mocha").expect("mocha");
    assert_eq!(
        resolved.palette.get(Token::Background),
        flavour.base.get(Token::Background)
    );
}

#[test]
fn no_family_leaves_the_theme_alone() {
    assert!(
        ThemeSelection::default()
            .resolve(ThemePreference::Dark, true)
            .is_none()
    );
}
