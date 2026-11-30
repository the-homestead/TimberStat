#!/usr/bin/env python3
"""Generate TimberStat's theme palettes from the web UI's CSS.

The CSS in `@homestead/ui` is the source of truth for the palettes: the nine
shadcn families in light and dark, the four Catppuccin flavours with their
accents, and the primary-colour overrides. This script reads it and writes
`crates/core/src/theme_palette_data.rs`, so the desktop app offers the same
palettes as the web's theme customizer.

Run it after a colour changes on the web:

    python3 tools/generate_theme_palettes.py --styles A:/Homestead/source/packages/ui/src/styles
"""

from __future__ import annotations

import argparse
import math
import sys
from pathlib import Path

# The colour tokens, in the order the Rust `Token` enum stores them.
TOKENS = [
    "background",
    "foreground",
    "card",
    "card_foreground",
    "popover",
    "popover_foreground",
    "primary",
    "primary_foreground",
    "secondary",
    "secondary_foreground",
    "muted",
    "muted_foreground",
    "accent",
    "accent_foreground",
    "destructive",
    "border",
    "input",
    "ring",
    "chart_1",
    "chart_2",
    "chart_3",
    "chart_4",
    "chart_5",
    "sidebar",
    "sidebar_foreground",
    "sidebar_primary",
    "sidebar_primary_foreground",
    "sidebar_accent",
    "sidebar_accent_foreground",
    "sidebar_border",
]

# Theme id, CSS file, and the class prefix its light and dark blocks use.
SHADCN = [
    ("neutral", "shadcn-neutral.css", "neutral"),
    ("slate", "shadcn-slate.css", "slate"),
    ("stone", "shadcn-stone.css", "stone"),
    ("zinc", "shadcn-zinc.css", "zinc"),
    ("gray", "shadcn-gray.css", "gray"),
    ("ghibli", "shadcn-ghibli-studio.css", "ghibli"),
    ("neo-brutalism", "shadcn-neo-brutalism.css", "neo-brutalism"),
    ("summer", "shadcn-summer.css", "summer"),
    ("sunset-horizon", "shadcn-sunset-horizon.css", "sunset"),
]

FLAVORS = ["latte", "frappe", "macchiato", "mocha"]

ACCENTS = [
    "flamingo",
    "green",
    "lavender",
    "maroon",
    "mauve",
    "peach",
    "pink",
    "red",
    "rosewater",
    "sapphire",
    "sky",
    "teal",
    "yellow",
]

# The primary-colour overrides from the web's theme customizer.
PRIMARIES = [
    ("teal", "Teal", 0x0D9488, 0xFFFFFF, 0x0D9488),
    ("violet", "Violet", 0x7C3AED, 0xFFFFFF, 0x7C3AED),
    ("emerald", "Emerald", 0x059669, 0xFFFFFF, 0x059669),
    ("amber", "Amber", 0xD97706, 0xFFFFFF, 0xD97706),
    ("rose", "Rose", 0xE11D48, 0xFFFFFF, 0xE11D48),
]


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def block(css: str, selector: str) -> str:
    """The body of the rule whose selector is exactly `selector`."""
    opening = f"{selector} {{"
    from_index = 0
    while True:
        at = css.find(opening, from_index)
        if at < 0:
            raise SystemExit(f"no `{selector}` block")
        if at == 0 or css[at - 1] == "\n":
            start = at + len(opening)
            end = css.find("}", start)
            return css[start:end]
        from_index = at + len(opening)


def declaration(rules: str, name: str) -> str | None:
    """The value of `--name:` inside a block."""
    key = f"--{name}:"
    for line in rules.splitlines():
        line = line.strip()
        if line.startswith(key):
            value = line[len(key) :].split("/*")[0].strip()
            if value.endswith(";"):
                value = value[:-1].strip()
            if value.endswith("!important"):
                value = value[: -len("!important")].strip()
            return value
    return None


def fraction(value: str) -> float:
    value = value.strip()
    if value.endswith("%"):
        return float(value[:-1]) / 100.0
    return float(value)


def channel(value: float) -> int:
    return int(round(max(0.0, min(1.0, value)) * 255.0))


def oklch_to_srgb(lightness: float, chroma: float, hue: float) -> tuple[int, int, int]:
    """OKLCH to sRGB through OKLab and LMS (Björn Ottosson's matrices)."""
    green_red = chroma * math.cos(math.radians(hue))
    blue_yellow = chroma * math.sin(math.radians(hue))
    long_ = (lightness + 0.396_337_777_4 * green_red + 0.215_803_757_3 * blue_yellow) ** 3
    medium = (lightness - 0.105_561_345_8 * green_red - 0.063_854_172_8 * blue_yellow) ** 3
    short = (lightness - 0.089_484_177_5 * green_red - 1.291_485_548 * blue_yellow) ** 3
    linear = [
        4.076_741_662_1 * long_ - 3.307_711_591_3 * medium + 2.309_234_929_2 * short,
        -1.268_438_004_6 * long_ + 2.609_757_401_1 * medium - 0.341_319_396_5 * short,
        -0.004_196_086_3 * long_ - 0.703_418_614_7 * medium + 1.707_614_701 * short,
    ]

    def gamma(value: float) -> int:
        value = max(0.0, min(1.0, value))
        if value <= 0.003_130_8:
            return channel(12.92 * value)
        return channel(1.055 * (value ** (1 / 2.4)) - 0.055)

    return (gamma(linear[0]), gamma(linear[1]), gamma(linear[2]))


def hsl_to_srgb(hue: float, saturation: float, lightness: float) -> tuple[int, int, int]:
    amplitude = saturation * min(lightness, 1.0 - lightness)
    out = []
    for offset in (0.0, 8.0, 4.0):
        position = (offset + hue / 30.0) % 12.0
        value = lightness - amplitude * max(-1.0, min(1.0, position - 3.0, 9.0 - position))
        out.append(channel(value))
    return (out[0], out[1], out[2])


def parse_color(value: str) -> tuple[int, int, int, int]:
    """An `oklch(...)` or `hsl(...)` colour as RGBA bytes."""
    value = value.strip()
    if not value.endswith(")"):
        raise SystemExit(f"`{value}` is not a colour")
    function, inner = value[:-1].split("(", 1)
    if "/" in inner:
        channels, alpha = inner.split("/", 1)
        alpha_value = fraction(alpha)
    else:
        channels, alpha_value = inner, 1.0
    parts = channels.split()
    if len(parts) < 3:
        raise SystemExit(f"`{value}` has too few channels")
    first, second, third = parts[0], parts[1], parts[2]
    if function.strip() == "oklch":
        red, green, blue = oklch_to_srgb(
            fraction(first), float(second), float(third)
        )
    elif function.strip() == "hsl":
        red, green, blue = hsl_to_srgb(
            float(first.rstrip("deg")), fraction(second), fraction(third)
        )
    else:
        raise SystemExit(f"`{value}` uses an unsupported colour function")
    return (red, green, blue, channel(alpha_value))


def length(value: str) -> float:
    """A CSS length in pixels. `rem` is 16 pixels, as on the web."""
    value = value.strip()
    if value.endswith("rem"):
        return float(value[:-3].strip()) * 16.0
    return float(value.removesuffix("px").strip())


def palette(rules: str, fallback: str, source: str) -> tuple[list[int], float]:
    """A `Palette`'s tokens for one CSS block, falling back to the base theme."""
    values = []
    for token in TOKENS:
        # The CSS names its tokens with hyphens: `--card-foreground`, `--chart-1`.
        name = token.replace("_", "-")
        raw = declaration(rules, name) or declaration(fallback, name)
        if raw is None:
            raise SystemExit(f"`--{name}` is missing from {source}")
        red, green, blue, alpha = parse_color(raw)
        values.append((red << 24) | (green << 16) | (blue << 8) | alpha)
    raw_radius = declaration(rules, "radius") or declaration(fallback, "radius")
    radius = length(raw_radius) if raw_radius else 10.0
    return (values, radius)


def rust_palette(values: list[int], radius: float) -> str:
    tokens = ", ".join(f"0x{value:08x}" for value in values)
    return f"Palette {{ tokens: [{tokens}], radius: {radius:.1f} }}"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--styles",
        default="A:/Homestead/source/packages/ui/src/styles",
        help="the folder holding global/shadcn.css and themes/",
    )
    parser.add_argument(
        "--out",
        default="crates/core/src/theme_palette_data.rs",
        help="the Rust file to write",
    )
    args = parser.parse_args()

    styles = Path(args.styles)
    if not styles.is_dir():
        raise SystemExit(f"`{styles}` is not a folder")

    base_css = read(styles / "global" / "shadcn.css")
    light_base = block(base_css, ":root")
    dark_base = block(base_css, ".dark")

    lines = [
        "// Generated by tools/generate_theme_palettes.py from the web UI's CSS. Do not edit.",
        "//",
        "// Run the script again after a colour changes on the web.",
        "",
        "pub const FAMILIES: &[ThemeFamily] = &[",
    ]
    for theme_id, file_name, prefix in SHADCN:
        css = read(styles / "themes" / file_name)
        light = palette(block(css, f".{prefix}-base"), light_base, file_name)
        dark = palette(block(css, f".{prefix}-dark"), dark_base, file_name)
        label = theme_id.replace("-", " ").title()
        lines.append(
            "    ThemeFamily {"
            f' id: "{theme_id}", label: "{label}",'
            f" light: {rust_palette(*light)}, dark: {rust_palette(*dark)}"
            " },"
        )
    lines.append("];")
    lines.append("")

    catppuccin_css = read(styles / "themes" / "catppuccin.css")
    lines.append("pub const CATPPUCCIN: &[CatppuccinFlavor] = &[")
    for flavor in FLAVORS:
        base = palette(
            block(catppuccin_css, f".{flavor}-base"),
            light_base if flavor == "latte" else dark_base,
            "catppuccin.css",
        )
        accents = []
        for accent in ACCENTS:
            rules = block(catppuccin_css, f".{flavor}-{accent}")
            raw = declaration(rules, "primary")
            if raw is None:
                raise SystemExit(f"`.{flavor}-{accent}` has no `--primary`")
            red, green, blue, alpha = parse_color(raw)
            accents.append((accent, (red << 24) | (green << 16) | (blue << 8) | alpha))
        accent_text = ", ".join(
            f'("{name}", 0x{value:08x})' for name, value in accents
        )
        lines.append(
            "    CatppuccinFlavor {"
            f' id: "{flavor}", label: "{flavor.title()}",'
            f" base: {rust_palette(*base)},"
            f" accents: &[{accent_text}]"
            " },"
        )
    lines.append("];")
    lines.append("")

    lines.append("pub const PRIMARIES: &[PrimaryOverride] = &[")
    for theme_id, label, primary, foreground, ring in PRIMARIES:
        lines.append(
            "    PrimaryOverride {"
            f' id: "{theme_id}", label: "{label}",'
            f" primary: 0x{primary:08x}, primary_foreground: 0x{foreground:08x},"
            f" ring: 0x{ring:08x}"
            " },"
        )
    lines.append("];")
    lines.append("")

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines), encoding="utf-8")
    print(f"wrote {out} ({len(SHADCN)} families, {len(FLAVORS)} flavours)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
