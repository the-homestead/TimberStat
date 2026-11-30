use super::*;

#[test]
fn every_family_ships_a_light_and_a_dark_palette() {
    let ids: Vec<_> = FAMILIES.iter().map(|family| family.id).collect();
    assert_eq!(
        ids,
        [
            "neutral",
            "slate",
            "stone",
            "zinc",
            "gray",
            "ghibli",
            "neo-brutalism",
            "summer",
            "sunset-horizon",
        ]
    );
    for family in FAMILIES {
        assert!(
            !family.light.is_dark(),
            "{} light palette is light",
            family.id
        );
        assert!(family.dark.is_dark(), "{} dark palette is dark", family.id);
        // Neo-brutalism is deliberately square, so zero is a real radius.
        assert!(family.light.radius >= 0.0, "{} has a radius", family.id);
    }
}

#[test]
fn catppuccin_ships_four_flavours_with_thirteen_accents_each() {
    let ids: Vec<_> = CATPPUCCIN.iter().map(|flavour| flavour.id).collect();
    assert_eq!(ids, ["latte", "frappe", "macchiato", "mocha"]);
    for flavour in CATPPUCCIN {
        assert_eq!(flavour.accents.len(), 13, "{}", flavour.id);
        assert_eq!(
            flavour.base.is_dark(),
            flavour.id != "latte",
            "{}",
            flavour.id
        );
    }
}

#[test]
fn the_primary_overrides_are_the_customizers_five() {
    let ids: Vec<_> = PRIMARIES.iter().map(|primary| primary.id).collect();
    assert_eq!(ids, ["teal", "violet", "emerald", "amber", "rose"]);
}

#[test]
fn a_palette_answers_for_every_token() {
    let palette = family("ghibli").expect("ghibli").light;
    for token in Token::ALL {
        // Every token is opaque, so the alpha byte is always 0xff.
        assert_eq!(palette.get(token) & 0xff, 0xff, "{token:?}");
    }
    assert_eq!(palette.get(Token::Background), palette.tokens[0]);
}

#[test]
fn ids_resolve_and_unknown_ones_do_not() {
    assert!(family("ghibli").is_some());
    assert!(family("ghibli-dark").is_none());
    assert!(catppuccin("mocha").is_some());
    assert!(catppuccin("catppuccin-mocha").is_some());
    assert!(catppuccin("catppuccin").is_none());
    assert!(is_known("catppuccin-latte"));
    assert!(!is_known("from-a-newer-build"));
    assert_eq!(catppuccin_id(&CATPPUCCIN[3]), "catppuccin-mocha");
    assert!(primary_override("teal").is_some());
    assert!(primary_override("chartreuse").is_none());
}

#[test]
fn hex_round_trips_and_rejects_junk() {
    assert_eq!(parse_hex("#1a2B3c"), Some(0x1a2b_3cff));
    assert_eq!(parse_hex("1a2b3c"), Some(0x1a2b_3cff));
    assert_eq!(to_hex(0x1a2b_3cff), "#1a2b3c");
    assert_eq!(parse_hex("#12345"), None);
    assert_eq!(parse_hex("zzzzzz"), None);
    assert_eq!(parse_hex(""), None);
}

#[test]
fn readable_text_is_black_on_light_and_white_on_dark() {
    assert_eq!(readable_on(0xffff_ffff), 0x0a0a_0aff);
    assert_eq!(readable_on(0x0a0a_0aff), 0xffff_ffff);
}
