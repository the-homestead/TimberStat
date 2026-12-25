// Well-known editor color schemes, each with a light and a dark palette. Unlike
// `theme_palette_data.rs` this file is written by hand. Some text and primary colors are a step
// stronger than the original scheme's, so they stay readable at the app's small text sizes (see
// the contrast test).

/// The colors one mode of a scheme is built from, as `0xRRGGBB`.
struct Seed {
    background: u32,
    /// Cards, lists and the sidebar.
    surface: u32,
    /// Hover, selection and quiet fills.
    raised: u32,
    border: u32,
    text: u32,
    quiet_text: u32,
    primary: u32,
    danger: u32,
}

const fn seeded(seed: Seed) -> Palette {
    const fn opaque(rgb: u32) -> u32 {
        (rgb << 8) | 0xff
    }
    let background = opaque(seed.background);
    let surface = opaque(seed.surface);
    let raised = opaque(seed.raised);
    let border = opaque(seed.border);
    let text = opaque(seed.text);
    let primary = opaque(seed.primary);
    Palette {
        tokens: [
            background,
            text,
            surface,
            text,
            surface,
            text,
            primary,
            background,
            raised,
            text,
            raised,
            opaque(seed.quiet_text),
            raised,
            text,
            opaque(seed.danger),
            border,
            border,
            primary,
            surface,
            text,
            primary,
            background,
            raised,
            text,
            border,
        ],
        radius: 8.0,
    }
}

/// Editor color schemes, offered after the generated families.
pub const EDITOR_FAMILIES: &[ThemeFamily] = &[
    ThemeFamily {
        id: "nord",
        label: "Nord",
        light: seeded(Seed {
            background: 0x00ec_eff4,
            surface: 0x00e5_e9f0,
            raised: 0x00d8_dee9,
            border: 0x00c2_cad8,
            text: 0x002e_3440,
            quiet_text: 0x004c_566a,
            primary: 0x0045_648d,
            danger: 0x00a8_434d,
        }),
        dark: seeded(Seed {
            background: 0x002e_3440,
            surface: 0x003b_4252,
            raised: 0x0043_4c5e,
            border: 0x004c_566a,
            text: 0x00ec_eff4,
            quiet_text: 0x00c3_ccdb,
            primary: 0x0088_c0d0,
            danger: 0x00e0_8a91,
        }),
    },
    ThemeFamily {
        id: "dracula",
        label: "Dracula",
        light: seeded(Seed {
            background: 0x00ff_fbeb,
            surface: 0x00f5_f0dc,
            raised: 0x00eb_e5cf,
            border: 0x00d6_cfb5,
            text: 0x001f_1f1f,
            quiet_text: 0x0062_5c43,
            primary: 0x0064_4ac9,
            danger: 0x00c0_352b,
        }),
        dark: seeded(Seed {
            background: 0x0028_2a36,
            surface: 0x0031_3442,
            raised: 0x0044_475a,
            border: 0x0056_5a73,
            text: 0x00f8_f8f2,
            quiet_text: 0x00bc_c1da,
            primary: 0x00bd_93f9,
            danger: 0x00ff_6e6e,
        }),
    },
    ThemeFamily {
        id: "gruvbox",
        label: "Gruvbox",
        light: seeded(Seed {
            background: 0x00fb_f1c7,
            surface: 0x00f2_e5bc,
            raised: 0x00eb_dbb2,
            border: 0x00d5_c4a1,
            text: 0x003c_3836,
            quiet_text: 0x005f_554e,
            primary: 0x00af_3a03,
            danger: 0x009d_0006,
        }),
        dark: seeded(Seed {
            background: 0x0028_2828,
            surface: 0x0032_302f,
            raised: 0x003c_3836,
            border: 0x0050_4945,
            text: 0x00eb_dbb2,
            quiet_text: 0x00bd_ae93,
            primary: 0x00fa_bd2f,
            danger: 0x00ff_6a55,
        }),
    },
    ThemeFamily {
        id: "solarized",
        label: "Solarized",
        light: seeded(Seed {
            background: 0x00fd_f6e3,
            surface: 0x00ee_e8d5,
            raised: 0x00e6_dfca,
            border: 0x00d3_cbb3,
            text: 0x0007_3642,
            quiet_text: 0x004c_6067,
            primary: 0x001a_6aa0,
            danger: 0x00c2_2b28,
        }),
        dark: seeded(Seed {
            background: 0x0000_2b36,
            surface: 0x0007_3642,
            raised: 0x000d_4452,
            border: 0x001f_5663,
            text: 0x00ee_e8d5,
            quiet_text: 0x00a3_b1b1,
            primary: 0x002f_b0a6,
            danger: 0x00f0_7068,
        }),
    },
    ThemeFamily {
        id: "tokyo-night",
        label: "Tokyo Night",
        light: seeded(Seed {
            background: 0x00e6_e7ed,
            surface: 0x00dc_dde3,
            raised: 0x00cd_cfda,
            border: 0x00b4_b7c7,
            text: 0x0034_3b58,
            quiet_text: 0x004c_5372,
            primary: 0x002a_56ad,
            danger: 0x00a8_324a,
        }),
        dark: seeded(Seed {
            background: 0x001a_1b26,
            surface: 0x001f_2335,
            raised: 0x0029_2e42,
            border: 0x003b_4261,
            text: 0x00c0_caf5,
            quiet_text: 0x009a_a5ce,
            primary: 0x007a_a2f7,
            danger: 0x00f7_768e,
        }),
    },
    ThemeFamily {
        id: "one",
        label: "One",
        light: seeded(Seed {
            background: 0x00fa_fafa,
            surface: 0x00f0_f0f1,
            raised: 0x00e5_e5e6,
            border: 0x00d0_d0d3,
            text: 0x0038_3a42,
            quiet_text: 0x005c_5e67,
            primary: 0x003a_62d8,
            danger: 0x00ca_1243,
        }),
        dark: seeded(Seed {
            background: 0x0028_2c34,
            surface: 0x002f_343e,
            raised: 0x003a_404c,
            border: 0x004b_5263,
            text: 0x00d7_dae0,
            quiet_text: 0x00ab_b2bf,
            primary: 0x0061_afef,
            danger: 0x00e8_808a,
        }),
    },
    ThemeFamily {
        id: "rose-pine",
        label: "Rosé Pine",
        light: seeded(Seed {
            background: 0x00fa_f4ed,
            surface: 0x00ff_faf3,
            raised: 0x00f2_e9e1,
            border: 0x00df_dad9,
            text: 0x0046_4261,
            quiet_text: 0x0062_5e7b,
            primary: 0x0076_568f,
            danger: 0x00a8_476a,
        }),
        dark: seeded(Seed {
            background: 0x0019_1724,
            surface: 0x001f_1d2e,
            raised: 0x0026_233a,
            border: 0x0040_3d52,
            text: 0x00e0_def4,
            quiet_text: 0x00a0_9cba,
            primary: 0x00c4_a7e7,
            danger: 0x00eb_6f92,
        }),
    },
    ThemeFamily {
        id: "everforest",
        label: "Everforest",
        light: seeded(Seed {
            background: 0x00fd_f6e3,
            surface: 0x00f4_f0d9,
            raised: 0x00ef_ebd4,
            border: 0x00dd_d8be,
            text: 0x004a_555b,
            quiet_text: 0x005a_655e,
            primary: 0x0058_6800,
            danger: 0x00c0_392f,
        }),
        dark: seeded(Seed {
            background: 0x002d_353b,
            surface: 0x0034_3f44,
            raised: 0x003d_484d,
            border: 0x004f_585e,
            text: 0x00d9_cdb2,
            quiet_text: 0x00b4_beb1,
            primary: 0x00a7_c080,
            danger: 0x00e6_7e80,
        }),
    },
];
