#!/usr/bin/env python3
"""Generate TimberStat's theme palettes from Homestead's web UI CSS.

This is a faithful port of `crates/homestead-desktop/build.rs` in the Homestead
source tree: the same 25 tokens, the same oklch/hsl conversion, the same
fallback cascade, the same sources. The web's theme CSS is the single source of
truth, so the desktop app offers exactly the web customizer's palettes.

    python3 tools/generate_theme_palettes.py

Writes `crates/core/src/theme_palette_data.rs`.
"""

from __future__ import annotations

import math
import sys
from pathlib import Path

UI = Path("A:/Homestead/source/packages/ui/src")
OUT = Path(__file__).resolve().parent.parent / "crates/core/src/theme_palette_data.rs"

# Colour tokens copied from each theme block, in `Palette` field order.
TOKENS = [
    "background",
    "foreground",
    "card",
    "card-foreground",
    "popover",
    "popover-foreground",
    "primary",
    "primary-foreground",
    "secondary",
    "secondary-foreground",
    "muted",
    "muted-foreground",
    "accent",
    "accent-foreground",
    "destructive",
    "border",
    "input",
    "ring",
    "sidebar",
    "sidebar-foreground",
    "sidebar-primary",
    "sidebar-primary-foreground",
    "sidebar-accent",
    "sidebar-accent-foreground",
    "sidebar-border",
]

# Theme id, CSS file, class prefix.
SHADCN = [
    ("neutral", "shadcn-neutral.css", "neutral"),
    ("slate", "shadcn-slate.css", "slate"),
    ("stone", "shadcn-stone.css", "stone"),
    ("zinc", "shadcn-zinc.css", "zinc"),
    ("gray", "shadcn-gray.css", "gray"),
    ("ghibli", "shadcn-ghibli-studio.css", "ghibli"),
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


def read(path: Path) -> str:
    if not path.is_file():
        sys.exit(f"missing {path}")
    return path.read_text(encoding="utf-8")


def block(css: str, selector: str) -> str | None:
    """The body of the rule whose selector is exactly `selector`, at line start."""
    opening = f"{selector} {{"
    start = 0
    while True:
        at = css.find(opening, start)
        if at < 0:
            return None
        if at == 0 or css[at - 1] == "\n":
            body = at + len(opening)
            end = css.find("}", body)
            return css[body:end]
        start = at + len(opening)


def declaration(rules: str, name: str) -> str | None:
    """The value of `--name:` inside a block, without a comment or `!important`."""
    key = f"--{name}:"
    for line in rules.splitlines():
        line = line.strip()
        if line.startswith(key):
            value = line[len(key):].split("/*")[0]
            return value.strip().rstrip(";").strip().removesuffix("!important").strip()
    return None


def length(value: str) -> float:
    if value.endswith("rem"):
        return float(value[:-3].strip()) * 16.0
    return float(value.strip().removesuffix("px").strip())


def byte(channel: float) -> int:
    return round(max(0.0, min(1.0, channel)) * 255.0)


def oklch_to_srgb(lightness: float, chroma: float, hue: float) -> list[int]:
    green_red = chroma * math.cos(math.radians(hue))
    blue_yellow = chroma * math.sin(math.radians(hue))
    long = (lightness + 0.396_337_777_4 * green_red + 0.215_803_757_3 * blue_yellow) ** 3
    medium = (lightness - 0.105_561_345_8 * green_red - 0.063_854_172_8 * blue_yellow) ** 3
    short = (lightness - 0.089_484_177_5 * green_red - 1.291_485_548 * blue_yellow) ** 3
    linear = [
        4.076_741_662_1 * long - 3.307_711_591_3 * medium + 0.230_969_929_2 * short,
        -1.268_438_004_6 * long + 2.609_757_401_1 * medium - 0.341_319_396_5 * short,
        -0.004_196_086_3 * long - 0.703_418_614_7 * medium + 1.707_614_701 * short,
    ]
    out = []
    for channel in linear:
        channel = max(0.0, min(1.0, channel))
        out.append(byte(12.92 * channel if channel <= 0.003_130_8 else 1.055 * channel ** (1 / 2.4) - 0.055))
    return out


def hsl_to_srgb(hue: float, saturation: float, lightness: float) -> list[int]:
    amplitude = saturation * min(lightness, 1.0 - lightness)
    out = []
    for offset in (0.0, 8.0, 4.0):
        position = (offset + hue / 30.0) % 12.0
        value = lightness - amplitude * max(-1.0, min(1.0, min(position - 3.0, 9.0 - position)))
        out.append(byte(value))
    return out


def fraction(value: str) -> float:
    if value.endswith("%"):
        return float(value[:-1]) / 100.0
    return float(value)


def color(value: str) -> list[int]:
    """`oklch(L C H [/ A])` or `hsl(H S% L% [/ A])` as 8-bit RGBA."""
    if not value.endswith(")"):
        raise ValueError(value)
    function, inner = value[:-1].split("(", 1)
    if "/" in inner:
        channels, alpha = inner.split("/", 1)
        alpha = fraction(alpha.strip())
    else:
        channels, alpha = inner, 1.0
    parts = channels.split()
    first, second, third = parts[0], parts[1], parts[2]
    function = function.strip()
    if function == "oklch":
        rgb = oklch_to_srgb(fraction(first), float(second), float(third))
    elif function == "hsl":
        rgb = hsl_to_srgb(
            float(first.removesuffix("deg")),
            float(second.removesuffix("%")) / 100.0,
            float(third.removesuffix("%")) / 100.0,
        )
    else:
        raise ValueError(value)
    return rgb + [byte(alpha)]


def hex_(value: str) -> str:
    red, green, blue, alpha = color(value)
    return f"0x{red:02x}{green:02x}{blue:02x}{alpha:02x}"


def palette(rules: str, fallback: str, file: str) -> str:
    parts = []
    for token in TOKENS:
        value = declaration(rules, token) or declaration(fallback, token)
        if value is None:
            sys.exit(f"`--{token}` is missing from {file} and from the base theme")
        parts.append(hex_(value))
    radius = declaration(rules, "radius") or declaration(fallback, "radius")
    radius = length(radius) if radius else 10.0
    return f"Palette {{ tokens: [{', '.join(parts)}], radius: {radius!r} }}"


def primary_overrides(constants: str) -> list[tuple[str, str, str, str, str]]:
    start = constants.find("THEME_PRIMARY_PALETTES = [")
    if start < 0:
        sys.exit("no THEME_PRIMARY_PALETTES in constants.ts")
    rest = constants[start:]
    end = rest.find("] as const")
    if end < 0:
        sys.exit("THEME_PRIMARY_PALETTES is not closed")
    out = []
    for obj in rest[:end].split("{")[1:]:

        def field(name: str) -> str | None:
            key = f"{name}: '"
            at = obj.find(key)
            if at < 0:
                return None
            from_ = at + len(key)
            to = obj.find("'", from_)
            return obj[from_:to]

        values = (field("id"), field("label"), field("primary"), field("primaryForeground"), field("ring"))
        if all(values):
            out.append(values)
    return out


def title(text: str) -> str:
    return " ".join(word.capitalize() for word in text.replace("-", " ").split())


def main() -> None:
    base_css = read(UI / "styles/global/shadcn.css")
    light_base = block(base_css, ":root")
    dark_base = block(base_css, ".dark")
    if light_base is None or dark_base is None:
        sys.exit("no `:root`/`.dark` block in shadcn.css")

    out = [
        "// Generated by tools/generate_theme_palettes.py from Homestead's web UI CSS.",
        "//",
        "// The same 25 tokens, conversion and sources as the source tree's build.rs.",
        "",
        "pub const FAMILIES: &[ThemeFamily] = &[",
    ]
    for ident, file, cls in SHADCN:
        css = read(UI / "styles/themes" / file)
        light = block(css, f".{cls}-base")
        dark = block(css, f".{cls}-dark")
        if light is None or dark is None:
            sys.exit(f"no `.{cls}-base`/`.{cls}-dark` block in {file}")
        out.append(
            f'    ThemeFamily {{ id: "{ident}", label: "{title(ident)}", '
            f"light: {palette(light, light_base, file)}, dark: {palette(dark, dark_base, file)} }},"
        )
    out.append("];")
    out.append("")

    catppuccin = read(UI / "styles/themes/catppuccin.css")
    out.append("pub const CATPPUCCIN: &[CatppuccinFlavor] = &[")
    for flavor in FLAVORS:
        base = block(catppuccin, f".{flavor}-base")
        if base is None:
            sys.exit(f"no `.{flavor}-base` block in catppuccin.css")
        fallback = light_base if flavor == "latte" else dark_base
        accents = []
        for accent in ACCENTS:
            rules = block(catppuccin, f".{flavor}-{accent}")
            value = declaration(rules, "primary") if rules else None
            if value is None:
                sys.exit(f"`.{flavor}-{accent}` has no `--primary`")
            accents.append(f'("{accent}", {hex_(value)})')
        out.append(
            f'    CatppuccinFlavor {{ id: "{flavor}", label: "{title(flavor)}", '
            f"base: {palette(base, fallback, 'catppuccin.css')}, accents: &[{', '.join(accents)}] }},"
        )
    out.append("];")
    out.append("")

    constants = read(UI / "components/themes/constants.ts")
    out.append("pub const PRIMARIES: &[PrimaryOverride] = &[")
    for ident, label, primary, foreground, ring in primary_overrides(constants):
        out.append(
            f'    PrimaryOverride {{ id: "{ident}", label: "{label}", '
            f"primary: {hex_(primary)}, primary_foreground: {hex_(foreground)}, ring: {hex_(ring)} }},"
        )
    out.append("];")

    OUT.write_text("\n".join(out) + "\n", encoding="utf-8")
    print(f"wrote {OUT}: {len(SHADCN)} families, {len(FLAVORS)} flavours, {len(ACCENTS)} accents each")


if __name__ == "__main__":
    main()