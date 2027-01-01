# Accessibility

TimberStat is a disk analyzer, so much of what it shows is visual: a treemap, a sunburst,
a pie chart and color-coded folders. This document says what the app does today for people
who use a keyboard, a screen reader, high contrast, reduced motion, color customization or
larger text, what it does not do yet, how to test a screen reader setup, and how to report a
problem or contribute a fix.

Accessibility is part of the definition of done for this project. A change that adds a control
without a keyboard path, a focus state and a label is not finished.

## Status at a glance

| Area | Status |
|---|---|
| Keyboard navigation | Partial. The treemap, sunburst legend and shortcuts are covered. No full audit yet. See [Keyboard](#keyboard). |
| Visible focus | Yes. A focus ring is drawn on the focused control, and its color follows the accent color. |
| High contrast | Yes. `high_contrast` theme. |
| Text scaling | Yes. UI scale from 0.6 to 1.5. |
| Reduced motion | Yes. Live charts update without animation. |
| Color independence | Yes for the treemap. Color-by-kind has a legend with text labels, and the palette and every kind color can be changed in Settings. See [Color](#color). |
| Screen readers | Partial. The treemap board announces its folder, size, item count and the item the keyboard has reached. Not yet verified with NVDA, JAWS or Narrator. See [Screen readers](#screen-readers). |
| Automated tests | Label wording, color resolution, color settings and every Settings page. See [Tests](#tests). |

## Keyboard

- **Global shortcuts** can be changed. Press **?** for the full list. Defaults include
  `Ctrl+F` (find files), `Ctrl+,` (settings), `Ctrl+O` (open folder), `Ctrl+Shift+P` (command palette)
  and `Ctrl+Shift+X` (stop scan). Any shortcut can be remapped or removed in Settings, under
  Shortcuts, or in `config.json`.
- **Treemap:** Tab reaches the treemap board. Arrow keys then move between its items, Enter
  enters a folder or selects a file, Space selects, and Backspace goes back up.
- **Sunburst:** the disc itself is not focusable. Its legend rows are, and are the keyboard path.
- **Places** (`Ctrl+B`): opens with the first folder focused. Up, Down, Home and End move between
  folders, Enter scans one, and Tab reaches the bookmark and remove buttons beside it. Esc or
  `Ctrl+B` closes it.
- **Toolbar:** Places and Uninstall are buttons. In a narrow window they show only an icon and
  keep their names for screen readers. Uninstall is only there on Windows, and is also on the
  start screen, in the File menu and in the command palette.
- **Uninstall programs:** opens with the search box focused. The program list is one tab stop: Up,
  Down, Page Up, Page Down, Home and End choose a program, and its label reads the name, size and
  install date. Enter moves on to the buttons for that program and never removes anything by
  itself. The column titles are buttons that sort the list.
- **Workspaces:** every workspace in the dialog is a button, built-in ones first, then your own.
  The **...** button after one of your own renames or deletes it. Enter in the name field saves.
- **Largest files:** the list is one tab stop. Up, Down, Page Up, Page Down, Home and End move
  between files, and Enter opens the folder that holds the file. Its label reads the file reached.
- **Folder tree columns:** each column's right edge can be focused. Left and Right resize the
  column, and Enter puts its width back.
- **Extensions:** each file type is a toggle button. Enter highlights its files in the charts, and
  Enter again shows everything.
- **Developer storage:** each repository, build folder and cleanup candidate is a button that
  shows it in the charts.
- **Tour:** Enter or Right goes on, Left goes back, and Esc skips the rest. It opens by itself
  once, on the first start. Help > Take the tour opens it again.
- **Marking items:** Ctrl+click marks several items; the `x` key marks the focused item. In the
  Files tree, Shift+Up and Shift+Down (or Shift+click) mark a run of rows, and Esc clears.
- **Delete permanently:** you type to confirm, so the confirmation can be completed by keyboard.
- **Last scan:** when TimberStat opens the last scan at startup, **Catch up** is a button in the
  footer, reached with Tab. The footer text beside it names the drive and the age of the scan.
- **Back and forward:** Alt+Left and Alt+Right.

If you find a control that cannot be reached or operated with a keyboard, that is a bug. Please
report it using the accessibility issue template.

## Screen readers

### What the app says today

- **The treemap board** has one accessible label that changes as you move. With nothing reached
  it reads, for example: "Treemap of C:\Games, 2.0 GiB, 3 items. Use the arrow keys to move
  between items, Enter to open a folder." With an item reached it adds that item, whether it is a
  folder or a file, its size, and its share of the folder: "Reached: setup.exe, file, 1.0 GiB,
  50% of C:\Games."
- **Settings** lists every page, group and setting by its title, with its description. The
  settings use gpui-kit's setting controls. Their accessible names have not been audited yet.
- **Places** rows read the folder's name, its path, and "not found" when it is gone. Bookmarking
  or removing a folder is announced.
- **Workspaces** rows read the name, what it is for, and whether it is the active one.
- **The tour** announces each step: its number, title, text and any shortcuts.
- **Progress bars** for scanning, transfers, deletes, renames and duplicate searches carry a label,
  such as "Deleting selected entries".
- **Color-by-kind legend** rows are plain text, such as "Caches" or "Build output (reclaimable)",
  so the reader gets the same information as the sighted user.

### What it does not do yet

- The treemap tiles are not separate accessible items. A reader hears the board and the reached
  item, not every tile. Move through the tiles with the arrow keys to hear each one.
- The sunburst and pie chart have no text summary of their own beyond their legends.
- We have not checked whether scan progress is announced as it changes.
- Icon-only buttons have not been audited for labels.
- The app has not yet been tested with NVDA, JAWS or Narrator. Treat screen reader support as
  partial until a test pass is recorded in an issue or pull request.

### Setting up a screen reader to test

**Narrator** is built into Windows:

1. Press **Windows+Ctrl+Enter** to turn Narrator on. Press it again to turn it off.
2. Start TimberStat and open a folder scan.
3. Press **Tab** until the treemap board is focused. Narrator reads its label.
4. Use the **arrow keys** to move between items. Narrator reads each new label.

**NVDA** is free and open source. Download it from nvaccess.org, install or run it, then follow
the same steps: start TimberStat, Tab to the treemap board, and use the arrow keys.

Use the same steps with Windows High Contrast on and with UI scale at 150% to check the labels
at the sizes people use.

### Manual test script

Run this before a release, or when a change touches Settings, the treemap or the legend. Record
what was announced and what was missing in the pull request or issue.

1. Open Settings with **Ctrl+,**. Each page title is announced, starting with Display and motion.
2. Move through Display and motion, Themes, Treemap colors, Charts and scanning, Shortcuts and
   Diagnostics. Each setting announces its name and its current value.
3. On Treemap colors, change **Palette**. The new value is announced.
4. Open one kind's color picker and choose a color. The new value is announced.
5. Close Settings, scan a folder, and Tab to the treemap board. The label names the folder, its
   size and its item count.
6. Use the arrow keys. The label names each reached item, with its size and share.
7. Tab to the legend in Color by Kind. Each row names its kind, and reclaimable kinds say so.

## Visual settings

Most of these are in **Settings** (Ctrl+,). Each one is also saved in `config.json`, in
`%APPDATA%\TimberStat\config\config.json`, and can be overridden for one run with an environment
variable.

| Setting | Where in Settings | Values | Environment variable |
|---|---|---|---|
| Theme mode | Themes | `system`, `light`, `dark`, `high_contrast` | `HMSTD_THEME` |
| UI scale | Display and motion | `0.6` to `1.5` (default `0.85`) | `HMSTD_UI_SCALE` |
| Reduce motion | Display and motion | `true` or `false` | `HMSTD_REDUCED_MOTION` |
| Palette and accent | Themes | a palette, and an accent color picker for focus rings, selection and links | none |
| Color by | Treemap colors | `kind`, `age`, `folder` | `HMSTD_COLOR_MODE` |
| Palette and folder swatches | Treemap colors | `spectrum`, `colorblind`, `muted`, `warm`, or `custom` with a list | `HMSTD_TREEMAP_PALETTE`, `HMSTD_TREEMAP_COLORS` |
| Color of each kind | Treemap colors | a color picker per kind | none |

- **High contrast** uses black surfaces, white text, solid borders and a bright focus ring.
- **Text scaling** scales text and spacing together. We have not checked every layout at the
  largest scale in a small window; please report any content that is cut off.
- **Reduced motion** makes live charts jump to each new layout instead of animating.

## Color

- **Color by** chooses what the treemap's colors mean: the kind of data, the age of files, or
  each top folder. Press **T** on the treemap to switch.
- **Palette** chooses the colors for folders and, in Folder mode, for files. The
  **Colorblind-safe** palette uses the Okabe-Ito colors, which stay distinct under the common
  forms of color blindness.
- **Kind of data colors** each have a color picker, with a palette, sliders and a hex field.
  Changes apply at once and are saved to `treemap_colors` in `config.json`.
- **Restore defaults** on Treemap colors puts back the spectrum palette, the default kind colors and no folder colors.
- Color is never the only signal on the legend: each kind is listed by name.
- **Accent color** is set on the Themes page, in the Accent group, with a color picker. It is separate
  from the palette because it changes the focus ring, selection and links, not the treemap.

The palettes have not been tested with a color-vision simulator yet. Contributions of palette
tests or new colorblind-safe palettes are welcome.

## What we know is not done

- Screen reader support is partial and has not been tested with NVDA, JAWS or Narrator (see above).
- The treemap tiles, sunburst and pie chart are drawn graphics. Their data is in the tree and the
  summary views, but not every chart has a text equivalent yet.
- Color-vision testing of the built-in palettes has not been done.
- Focus order is documented only for the treemap and the sunburst legend. Other views need the
  same review.
- Dialogs have not been checked with scaled text at the highest and lowest UI scales.

## Tests

These run with `cargo test --workspace`. They check the words and the settings, not how a screen
reader speaks them. The manual test script covers that.

- **Screen reader labels** (`crates/app/src/a11y.rs`): the board label with and without a reached
  item, folder and file wording, shares, singular and plural counts, and empty folders.
- **Colors** (`crates/app/src/shell/treemap/color.rs`): the default spectrum, saved presets,
  custom swatches, the fallback for a broken list, environment overrides, and kind overrides.
- **Color settings** (`crates/core/src/config_a11y_tests.rs`): saved colors round-trip through
  `config.json`, a kind color is normalized to `#rrggbb`, bad text is refused, and an empty
  field restores the default.
- **Places** (`crates/app/src/shell/places_tests.rs`): moving by keyboard, Enter, Esc, what a row
  says, and where focus goes after a row is removed.
- **Tour** (`crates/app/src/shell/tour_tests.rs`): every step by keyboard, skipping from each step,
  and starting again.
- **Kinds** (`crates/app/src/kinds.rs`): every kind has a unique id that round-trips.
- **Settings pages** (`crates/app/src/shell/render_tests.rs`): every Settings page opens, including
  Treemap colors.

## Reporting an accessibility problem

Open an issue with the **Accessibility issue** template. Include:

- what you were trying to do,
- what happened, and what you expected,
- the assistive technology you used, if any (for example NVDA with a particular version, or
  Windows High Contrast),
- your TimberStat version and Windows version,
- and, if you can, a screenshot or a description of what you heard.

You do not need to describe the problem in a particular way. If something is hard for you to use,
that is enough to report it.

## Contributing an accessibility fix

- Each new control needs a keyboard path, a visible focus state and an accessible name.
- Do not use color alone to convey state. Pair it with text, an icon or a shape.
- Test with the keyboard only, at a high UI scale, and in the high-contrast theme.
- Keep reduced motion working: any new animation should respect `reduced_motion`.
- Add a test where the code makes it practical, such as a label or a setting, and say in the
  pull request what you tested by hand, including the screen reader and its version.

See [CONTRIBUTING.md](CONTRIBUTING.md) for the general process.

## Feedback and standards

We aim to meet WCAG 2.2 level AA where it applies to a desktop application. This is a goal, not a
claim of conformance: the current gaps are listed above. Please tell us if you think a part of the
app falls short of that goal.
