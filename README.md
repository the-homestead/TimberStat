<p align="center">
  <img src="./assets/readme/treemap.webp" width="100%" alt="TimberStat: see where your disk space went, then clean it up. A treemap of a 224 GiB game folder, with the folder tree beside it.">
</p>

<p align="center">
  <a href="https://github.com/the-homestead/TimberStat/releases"><b>Download</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#search">Search</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="RELEASE.md">Releases</a>
</p>

TimberStat is a native disk analyser and file manager for **Windows 10/11**, with **Linux**
support in progress. Scan a drive, see what fills it as a folder tree, treemap, sunburst and
pie chart, find duplicate files, and delete, move, copy or rename right from the results.
Written in Rust with [GPUI](https://www.gpui.rs/) and [GPUI Kit](https://gpui-kit.com/).

<p align="center">
  <img src="./assets/readme/screenshot.png" width="100%" alt="TimberStat after scanning C: (7,176,706 files, 1.2 TiB): folder tree, summary, extensions, treemap, sunburst, pie chart and duplicates widgets tiled in one window.">
</p>

> **Early beta.** Windows is the main platform. Linux builds are best effort. Builds are not
> code-signed, so Windows SmartScreen warns on first run: choose **More info**, then **Run anyway**.

## Download

Get the latest build from [Releases](https://github.com/the-homestead/TimberStat/releases):

| File | What it is |
|---|---|
| `TimberStat-<version>-windows-x64-setup.exe` | Installer. Installs for your user only, no admin prompt. |
| `TimberStat-<version>-windows-x64.msi` | MSI installer for managed or per-machine installs. |
| `TimberStat-<version>-windows-x64-portable.zip` | Portable `timberstat.exe`, no install. |
| `TimberStat-<version>-linux-x64.AppImage` / `.deb` / `-portable.tar.gz` | Linux x64, best effort. |

Official releases come from version tags. A rolling **beta** pre-release is rebuilt after
every change to `main` that passes CI. Check downloads against `SHA256SUMS.txt`.

## Features

- **Two ways to scan.** *Walk* reads folders the normal way and needs no rights. *Fast NTFS*
  reads the volume's master file table directly. It is much faster on large drives, and it
  asks for administrator rights only when you click it.
- **Tiled workspace.** Folder tree, summary, extensions, treemap, sunburst, pie chart and
  duplicates sit side by side. Drag a widget's header to swap places, drag an edge to resize
  its neighbours, close what you don't need. The layout is saved.
- **Logical or on-disk size.** Switch every view between file size and space actually
  allocated (on-disk sizes come from a Fast NTFS scan).
- **Duplicates.** Groups files of equal size, compares a sample, then a BLAKE3 hash, then the
  bytes. It only reports; nothing is deleted for you.
- **File operations.** Right-click any item: delete to the Recycle Bin, delete permanently
  (you type to confirm), copy to, move to, rename. Each shows a preview first, can be
  cancelled, and reports what failed.
- **Checksums.** Properties shows CRC32, XXH3, MD5, SHA-1, SHA-256, SHA-512 or BLAKE3 for any
  file, read once for all of them. Create a checksum manifest for a folder (sha256sum, BSD-tag or
  SFV format) and verify one later.
- **Archives.** Browse ZIP, 7z, RAR and TAR archives, extract all or ticked entries, add files.
  Extraction never replaces a file without asking and refuses entries that would land outside the
  destination. Needs an installed handler such as 7-Zip.
- **File manager.** Ctrl+click to mark several items, Back/Forward (Alt+Left/Right), bookmarks and
  recent folders under Places (Ctrl+B), drag rows onto a folder to move or copy, restore from the
  Recycle Bin.
- **More views.** Age heatmap, modification timeline and storage composition beside the treemap,
  sunburst, pie, icicle and circle packing.
- **Colour by kind or age.** The treemap colours what data *is*: code, build output, caches,
  toolchains, Git, cloud-synced folders, video, images, documents, programs and more. Files take
  the colour of the folder that defines them, so a whole `node_modules` reads as one cache.
  Press **T** to switch to colour by age (fresh files bright, untouched ones faded) or by folder.
  A legend shows what is on screen.
- **Keyboard first.** Arrows, Enter and Backspace move through the treemap; `[` `]` change the
  detail, `d` the size basis, `x` marks, Delete opens the Recycle Bin dialog, `/` searches, `r`
  rescans. Press **?** for every key, and change any of them there.
- **Honest totals.** Folders that cannot be read are listed, and totals are marked *partial*
  instead of looking complete.
- Light and dark theme, adjustable UI scale.

## Search

Type in the search bar. The tree lists only the matches and the folders that hold them; the
treemap and sunburst dim everything else.

```text
ext:iso,zip size:>1gb          big archives and disk images
path:steam modified:>1y        Steam files untouched for a year
*.log OR *.tmp                 wildcards, OR between terms
NOT attr:hidden (dup:yes)      not hidden, and part of a duplicate group
```

| Term | Matches |
|---|---|
| `report`, `*.iso`, `"my file"` | name contains, wildcard, or exact text |
| `path:Games` | full path contains |
| `ext:iso,zip` | extension in the list |
| `size:>1gb`, `size:1gb..2gb`, `size:empty` | size (binary units: 1 kb = 1024 bytes) |
| `alloc:>500mb` | on-disk size (Fast NTFS scans) |
| `modified:<7d`, `modified:2024-01-01..2024-06-30` | age (`d` `w` `m` `y`) or UTC dates |
| `type:file`, `type:dir`, `type:symlink` | entry kind |
| `attr:hidden`, `attr:readonly`, `attr:reparse` | attributes |
| `dup:yes`, `dup:no` | in the last duplicate search's groups |
| `re:"^img_\d+"`, `pathre:"cache"` | name or full path matches a regular expression |
| `hash:<hex>`, `hash:md5=<hex>` | file content has that checksum (reads the files the rest of the query keeps, up to 32 GiB) |

Spaces mean AND. `OR`, `NOT` (or `!`) and parentheses work as you'd expect.

## Build from source

Needs Rust 1.95 or newer. On Linux, also the GPUI libraries:
`libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev libvulkan-dev libfontconfig1-dev`.

```sh
git clone https://github.com/the-homestead/TimberStat.git
cd TimberStat
cargo run --release -p timberstat-app
```

Checks CI runs on every change:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Installers are built with cargo-packager; see [RELEASE.md](RELEASE.md).

## Configuration

Settings are saved to `%APPDATA%\TimberStat\config\config.json` on Windows (the platform
config folder on Linux): theme, UI scale and widget layout. Logs go to
`%LOCALAPPDATA%\TimberStat\data\logs`.

Portable mode: when an empty `timberstat.portable` file sits beside the exe, settings, logs and
Fast-scan helper files go to a `data` folder beside the exe instead. The portable ZIP ships
with that marker.

For one run, override with environment variables: `HMSTD_THEME=dark` (`system`, `light`,
`dark`) and `HMSTD_LOG=debug` (default `info`).

Other keys in `config.json`:

- `theme`: `system`, `light`, `dark` or `high_contrast` (black surfaces, white text, yellow focus ring).
- `accent_color`: `"#RRGGBB"`, recolours buttons, links, selection and the focus ring. An invalid value is ignored.
- `shortcuts`: command id to key, for example `"find_files": "ctrl-alt-f"`. An empty string removes the key.
  Ids and defaults: `command_palette` (`ctrl-shift-p`), `find_files` (`ctrl-f`), `open_settings` (`ctrl-,`),
  `open_scan_folder` (`ctrl-o`), `find_duplicates` (`ctrl-shift-d`), `stop_scan` (`ctrl-shift-x`),
  `toggle_dark_theme` (none).

Keyboard: Tab moves through the treemap tiles and the sunburst legend rows. Enter enters a folder
(or selects a file) and Space selects. The sunburst disc itself is not focusable; its legend is the keyboard path.

## Project layout

| Path | Purpose |
|---|---|
| `crates/app` | Desktop app (GPUI + GPUI Kit) |
| `crates/scanner`, `crates/ntfs` | Folder walk and NTFS master file table reader |
| `crates/filesystem` | Scanned tree and size roll-up |
| `crates/search` | Query language |
| `crates/duplicates` | Duplicate detection |
| `crates/fileops` | Delete, copy, move and rename |
| `crates/core` | Configuration, logging, shared types |
| `docs/` | Architecture, research and plans |

## License

[GPL-3.0-only](LICENSE).
