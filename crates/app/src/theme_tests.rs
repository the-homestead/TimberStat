use gpui_kit::TestAppContext;
use gpui_kit::component::ActiveTheme as _;
use timberstat_core::config::ThemePreference;
use timberstat_core::theme_selection::ThemeSelection;

use super::{apply_theme, current_selection};

#[test]
fn no_family_leaves_the_theme_alone() {
    assert!(
        ThemeSelection::default()
            .resolve(ThemePreference::Dark, true)
            .is_none()
    );
}

/// The radius has to apply to the Application look as well. It used to live only on the
/// palette, so with no family picked the picker changed nothing at all.
#[gpui_kit::test]
fn the_radius_applies_without_a_theme_family(cx: &mut TestAppContext) {
    cx.update(|cx| gpui_kit::init(cx));
    let selection = ThemeSelection {
        radius: Some(12),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Dark, &selection, None, cx));
    cx.read(|cx| {
        assert_eq!(f32::from(cx.theme().radius), 12.);
        assert_eq!(f32::from(cx.theme().radius_lg), 12.);
    });
}

#[gpui_kit::test]
fn the_radius_applies_with_a_theme_family(cx: &mut TestAppContext) {
    cx.update(|cx| gpui_kit::init(cx));
    let selection = ThemeSelection {
        family: Some("ghibli".into()),
        radius: Some(4),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Light, &selection, None, cx));
    cx.read(|cx| {
        assert_eq!(f32::from(cx.theme().radius), 4.);
    });
}

/// Zero is a real choice — square corners — and must survive the palette's own radius.
#[gpui_kit::test]
fn a_zero_radius_survives_a_theme_family(cx: &mut TestAppContext) {
    cx.update(|cx| gpui_kit::init(cx));
    let selection = ThemeSelection {
        family: Some("ghibli".into()),
        radius: Some(0),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Light, &selection, None, cx));
    cx.read(|cx| {
        assert_eq!(f32::from(cx.theme().radius), 0.);
    });
}

#[gpui_kit::test]
fn the_selection_is_remembered_for_the_picker(cx: &mut TestAppContext) {
    cx.update(|cx| gpui_kit::init(cx));
    let selection = ThemeSelection {
        family: Some("catppuccin-mocha".into()),
        accent: Some("mauve".into()),
        radius: Some(16),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Dark, &selection, None, cx));
    cx.read(|cx| {
        let current = current_selection(cx);
        assert_eq!(current.family.as_deref(), Some("catppuccin-mocha"));
        assert_eq!(current.accent.as_deref(), Some("mauve"));
        assert_eq!(current.radius, Some(16));
    });
}
