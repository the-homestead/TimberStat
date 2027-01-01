<p align="center">
  <img src="./assets/readme/hero.svg" width="100%" alt="TimberStat: see where your disk space went, then clean it up. A treemap of a real 1.2 TiB C: drive scan.">
</p>

<p align="center">
  <a href="https://github.com/the-homestead/TimberStat/releases"><b>Download</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#search">Search</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="RELEASE.md">Releases</a>
</p>

<p align="center">
  <a href="https://github.com/the-homestead/TimberStat/releases/latest"><img src="https://img.shields.io/github/v/release/the-homestead/TimberStat?label=release" alt="Latest release"></a>
  <a href="https://github.com/the-homestead/TimberStat/releases"><img src="https://img.shields.io/github/downloads/the-homestead/TimberStat/total" alt="Downloads"></a>
  <a href="https://github.com/the-homestead/TimberStat/actions/workflows/beta.yml"><img src="https://img.shields.io/github/actions/workflow/status/the-homestead/TimberStat/beta.yml?branch=main&label=build" alt="Build status"></a>
  <a href="https://github.com/the-homestead/TimberStat/actions/workflows/fuzz.yml"><img src="https://img.shields.io/github/actions/workflow/status/the-homestead/TimberStat/fuzz.yml?branch=main&label=fuzz" alt="Fuzzing status"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/the-homestead/TimberStat"><img src="https://api.securityscorecards.dev/projects/github.com/the-homestead/TimberStat/badge" alt="OpenSSF Scorecard"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-blue" alt="License: GPL-3.0-only"></a>
  <a href="#build-from-source"><img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey" alt="Platforms: Windows and Linux"></a>
</p>

TimberStat is a native disk analyzer and file manager for **Windows 10/11**, with **Linux**
support in progress. Scan a drive, see what fills it as a folder tree, treemap, sunburst and
pie chart, find duplicate files, and delete, move, copy or rename right from the results.
Written in Rust with [GPUI](https://www.gpui.rs/) and [GPUI Kit](https://gpui-kit.com/).

<a href="./assets/readme/overview-dark.webp">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/overview-dark.webp">
  <img src="./assets/readme/overview-light.webp" width="100%" alt="TimberStat after a scan: the folder tree on the left, a summary, and a treemap colored by what each file is.">
</picture>
</a>

> **Early beta.** Windows is the main platform. Linux builds are best effort. Builds are not
> code-signed, so Windows SmartScreen warns on first run: choose **More info**, then **Run anyway**.

## A quick look

<a href="./assets/readme/folder-explorer-dark.webp">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/folder-explorer-dark.webp">
  <img src="./assets/readme/folder-explorer-light.webp" align="right" width="58%" alt="The Folder explorer workspace: folder tree, sunburst and icicle charts.">
</picture>
</a>

### Follow the space down

The sunburst and icicle charts show how folders nest and where the weight sits. Double-click a
slice to open that folder.

<br clear="both"><br>

<a href="./assets/readme/file-types-dark.webp">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/file-types-dark.webp">
  <img src="./assets/readme/file-types-light.webp" align="left" width="58%" alt="The File types workspace with .mp4 selected: matching files stand out in the treemap and the rest is dimmed.">
</picture>
</a>

### See one file type at a time

Click a type, such as `.mp4`, and its files light up in the treemap while everything else fades.

<br clear="both"><br>

<a href="./assets/readme/largest-files-dark.webp">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/largest-files-dark.webp">
  <img src="./assets/readme/largest-files-light.webp" align="right" width="58%" alt="The Largest files workspace: the biggest files with folder, date and share, beside a treemap.">
</picture>
</a>

### Go straight to the biggest files

The 1,000 largest files in one list, with their folder, date and share. Sort by size, or by age to
find what you forgot about.

<br clear="both"><br>

<a href="./assets/readme/uninstall-dark.webp">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/uninstall-dark.webp">
  <img src="./assets/readme/uninstall-light.webp" align="left" width="58%" alt="The Uninstall programs window: a list sorted by size, and the selected program with its uninstall button.">
</picture>
</a>

### Uninstall programs properly

Sort your programs by size or install date and remove what you don't need. TimberStat runs the
program's own uninstaller, then shows what it left behind so you choose what goes. Windows only.

<br clear="both"><br>

<a href="./assets/readme/workspaces-dark.webp">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/workspaces-dark.webp">
  <img src="./assets/readme/workspaces-light.webp" align="right" width="58%" alt="The Workspaces window: a picture of each built-in layout, and three custom layouts below.">
</picture>
</a>

### Make the workspace yours

Drag widgets around, resize them, and close the ones you don't need. Start from one of eight
built-in workspaces and save as many layouts of your own as you like.

<br clear="both"><br>

### Pick a theme

Twenty themes, most with a light and a dark version, plus accent colors and a high-contrast mode.

<p align="center">
  <a href="./assets/readme/overview-dark.webp"><img src="./assets/readme/overview-dark.webp" width="49%" alt="TimberStat in the dark Neutral theme, the default."></a>
  <a href="./assets/readme/overview-light.webp"><img src="./assets/readme/overview-light.webp" width="49%" alt="TimberStat in the light Neutral theme."></a>
  <a href="./assets/readme/theme-gruvbox-light.webp"><img src="./assets/readme/theme-gruvbox-light.webp" width="49%" alt="TimberStat in the light Gruvbox theme."></a>
  <a href="./assets/readme/theme-gruvbox-dark.webp"><img src="./assets/readme/theme-gruvbox-dark.webp" width="49%" alt="TimberStat in the dark Gruvbox theme."></a>
</p>

## Download

Get the latest build from [Releases](https://github.com/the-homestead/TimberStat/releases):

| File | What it is |
|---|---|
| `TimberStat-<version>-windows-x64-setup.exe` | Installer. Installs for your user only, no admin prompt. |
| `TimberStat-<version>-windows-x64.msi` | MSI installer for managed or per-machine installs. |
| `TimberStat-<version>-windows-x64-portable.zip` | Portable `timberstat.exe`, no install. |
| `TimberStat-<version>-windows-arm64-setup.exe` / `.msi` / `-portable.zip` | The same three for Windows on Arm (Copilot+ PCs and other Arm computers). |
| `TimberStat-<version>-linux-x64.AppImage` / `.deb` / `-portable.tar.gz` | Linux x64, best effort. |

The Windows on Arm files are in the beta now, and in official releases after 0.6.0. The Scoop
bucket has no Arm64 build yet.

The Windows app updates itself: it offers newer releases from the footer and installs them when you
confirm.

Official releases come from version tags. A rolling **beta** pre-release is rebuilt after
every change to `main` that passes CI. Check downloads against `SHA256SUMS.txt`.
Files built from now on also carry a GitHub build attestation:
`gh attestation verify <file> --repo the-homestead/TimberStat`.

### Scoop (Windows)

Prefer a package manager? [Scoop](https://scoop.sh) installs TimberStat and keeps it up to date:

```powershell
scoop bucket add homestead https://github.com/the-homestead/TimberStat-scoop
scoop install homestead/timberstat
```

The [bucket](https://github.com/the-homestead/TimberStat-scoop) tracks new releases
automatically, so `scoop update timberstat` gets them. Scoop installs the portable build and adds
TimberStat to your Start menu. It also puts `timberstat-cli` on your PATH from the first
release after 0.6.0; for 0.6.0, use an installer above.

| Task | Command |
| --- | --- |
| Update | `scoop update timberstat` |
| Uninstall, keep settings | `scoop uninstall timberstat` |
| Uninstall and remove settings | `scoop uninstall timberstat --purge` |

## Features

- **Two ways to scan.** *Walk* reads folders the normal way and needs no rights. *Fast NTFS*
  reads the volume's master file table directly. It is much faster on large drives, and it
  asks for administrator rights only when you click it.
- **Tiled workspace.** Folder tree, summary, extensions, treemap, sunburst, pie chart and
  duplicates sit side by side. Drag a widget's header to swap places, drag an edge to resize
  its neighbours, close what you don't need. The layout is saved.
- **Workspaces for one question each.** *Disk overview*, *Largest files*, *File types*, *Old
  files*, *Duplicates*, *Changes* since an earlier scan, *Folder explorer* and *Developer
  storage*. Change any of them, or save your own.
- **Largest files.** The 1,000 biggest files under the open folder, at any depth, with folder,
  date and share. Order them by size or oldest first, and narrow them with the search.
- **Highlight a file type.** Click one in Extensions and the charts dim everything else. Click it
  again to go back.
- **Logical or on-disk size.** Switch every view between file size and space actually
  allocated (on Windows, on-disk sizes need a Fast NTFS scan; Linux scans report them directly).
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
- **File manager.** Ctrl+click or Shift+click to mark several items, Back/Forward (Alt+Left/Right), bookmarks and
  recent folders under Places (Ctrl+B), drag rows onto a folder to move or copy, restore from the
  Recycle Bin.
- **Uninstall programs (Windows).** Sort installed programs by size or install date, or show only
  Store apps or entries whose uninstaller is gone. Remove one, then review the files and settings
  it left behind and choose what goes.
- **More views.** Age heatmap, modification timeline and storage composition beside the treemap,
  sunburst, pie, icicle, circle packing, slice-and-dice and binary treemap.
- **Color by kind or age.** The treemap colors what data *is*: code, build output, caches,
  toolchains, Git, cloud-synced folders, video, images, documents, programs and more. Files take
  the color of the folder that defines them, so a whole `node_modules` reads as one cache.
  Press **T** to switch to color by age (fresh files bright, untouched ones faded) or by folder.
  A legend shows what is on screen.
- **Keyboard first.** Arrows, Enter and Backspace move through the treemap; `[` `]` change the
  detail, `d` the size basis, `x` marks, Delete opens the Recycle Bin dialog, `/` searches, `r`
  rescans. Press **?** for every key, and change any of them there.
- **Honest totals.** Folders that cannot be read are listed, and totals are marked *partial*
  instead of looking complete.
- **Insights.** Review-only cleanup candidates, each with its reason, size and risk. Developer
  storage (build output, package caches, toolchains) is detected and sized. Nothing is deleted
  from this view.
- **Saved scans.** Save a scan and reopen it later from Scan history. Import or export a scan as
  JSON or CSV.
- **Last scan at startup.** On Windows, the last Fast scan opens when TimberStat starts, with its age
  in the footer. **Catch up** applies the changes since, and reads the whole drive when the change
  journal no longer reaches back that far. On Linux, the last scan you ran opens; there is no
  **Catch up**, so scan again to refresh it. It is saved on your computer only, and **Keep the last
  scan** in Settings turns it off and deletes it. See the [privacy policy](PRIVACY.md#the-last-scan).
- **Compare scans.** Diff two saved scans: what grew, shrank, was added or removed, with size
  changes and growth trends.
- **Updates (Windows).** At launch, TimberStat checks GitHub for a newer stable release. A footer
  entry offers it. Confirming downloads the installer, checks it against `SHA256SUMS.txt`,
  installs it and restarts. A portable copy, or one installed for all users with the MSI, opens
  the download page instead.
- **Command line.** `timberstat-cli` scans, lists large files, hashes, finds duplicates,
  compares scans, works with archives and manifests, and runs profiles without opening the window. See [Command line](#command-line).
- **Themes.** Light, dark, high-contrast and color palettes, an accent color, a corner radius
  setting, and adjustable UI scale.

## What it never does

- **Delete anything on its own.** Insights and duplicates only report. Deletion happens when you
  choose it, and it goes through a preview and a confirmation.
- **Walk into symlinks or junctions.** They are listed as entries and never followed.
- **Open devices, pipes or sockets.** Special entries are listed, never opened.
- **Send your files or scan results anywhere.** The only network traffic is the update check against
  GitHub, and a download starts only when you confirm an update.
- **Show a complete total for an incomplete scan.** Unreadable folders are listed and their totals are
  marked partial.
- **Replace a file during extraction without asking,** or write outside the folder you chose.
- **Ask for administrator rights on its own.** Fast NTFS asks only when you click it.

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
| `alloc:>500mb` | on-disk size (Fast NTFS scans on Windows) |
| `modified:<7d`, `modified:2024-01-01..2024-06-30` | age (`d` `w` `m` `y`) or UTC dates |
| `type:file`, `type:dir`, `type:symlink` | entry kind |
| `attr:hidden`, `attr:readonly`, `attr:reparse` | attributes |
| `dup:yes`, `dup:no` | in the last duplicate search's groups |
| `re:"^img_\d+"`, `pathre:"cache"` | name or full path matches a regular expression |
| `hash:<hex>`, `hash:md5=<hex>` | file content has that checksum (reads the files the rest of the query keeps, up to 32 GiB) |

Spaces mean AND. `OR`, `NOT` (or `!`) and parentheses work as you'd expect.

## Command line

`timberstat-cli` runs the same scanner, duplicate search, export and comparison code as the app,
without a window. Progress goes to stderr and data goes to stdout, or to `--out`.

```text
timberstat-cli scan <path>... [--format json|csv] [--out <file>] [--overwrite]
timberstat-cli large <path> --top <N>
timberstat-cli hash <file|folder> [--algorithm sha256,blake3]
timberstat-cli dupes <path> [--format json|csv] [--out <file>]
timberstat-cli compare <scanA.json|scanA.tscan> <scanB.json|scanB.tscan>
timberstat-cli profile run <inventory|large-files|duplicates> <path>
timberstat-cli manifest create|verify ...
timberstat-cli archive handlers|list|test|extract|create|add ...
timberstat-cli explorer-menu add|remove
```

On Windows, **Scan with TimberStat** can go on a folder's right-click menu for your user account.
Turn on **Show "Scan with TimberStat" in Explorer** on the *Charts and scanning* page of Settings, or
run `explorer-menu add`. Windows 11 lists it under **Show more options**. It runs
`timberstat <folder>`, which you can also type yourself. The command remembers where the program is
(the CLI takes the `timberstat.exe` beside it), so add it again after moving the program.

Uninstalling with the setup or the MSI takes the command off, for the account that runs the
uninstall and only if it opens that copy. Other accounts that turned it on have to turn it off
themselves. The portable ZIP and Scoop have no such step: turn it off before you delete them.

`scan`, `large` and `dupes` take `--exclude-ext` and `--exclude` (repeatable). Hash algorithms:
crc32, xxh3, md5, sha1, sha256, sha512, blake3 (the default). Exit codes: 0 success, 1 failure,
2 usage, 3 partial result, 130 cancelled.

The Windows installers include it. Tick **Add timberstat-cli to PATH** in the setup to run it by name
in any new terminal, or pass `/CLIPATH` to a silent setup (`/S /CLIPATH`, after 0.6.0); the MSI has
no such option. From a checkout, use `cargo run --release -p timberstat-cli -- <command>`.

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
cargo deny check licenses
```

CI also checks every crate but the app with Rust 1.95, runs the tests on Windows and Ubuntu, and
publishes a coverage report.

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
- `accent_color`: `"#RRGGBB"`, recolors buttons, links, selection and the focus ring. An invalid value is ignored.
- `treemap_colors`: `palette` (`spectrum`, `colorblind`, `muted`, `warm` or `custom`), `custom` (a list of `#RRGGBB` folder colors) and `kinds` (a `#RRGGBB` color per kind, such as `"cache": "#ff8800"`). Change them in Settings, under Treemap colors.
- `delete_card_corner`: the corner where delete progress and results appear: `bottom_right` (the default), `bottom_left`, `top_left` or `top_right`.
- `treemap_legend`: where the treemap's color key is drawn: `footer` (the default), `header`, `floating` (over the map) or `hidden`. Change it in Settings, under Treemap colors, or press Shift+T.
- `shortcuts`: command id to key, for example `"find_files": "ctrl-alt-f"`. An empty string removes the key.
  Ids and defaults: `command_palette` (`ctrl-shift-p`), `find_files` (`ctrl-f`), `open_settings` (`ctrl-,`),
  `open_scan_folder` (`ctrl-o`), `find_duplicates` (`ctrl-shift-d`), `stop_scan` (`ctrl-shift-x`),
  `toggle_dark_theme` (none).

Keyboard: Tab moves through the treemap tiles and the sunburst legend rows. Enter enters a folder
(or selects a file) and Space selects. The sunburst disc itself is not focusable; its legend is the keyboard path.

## Project layout

| Path | Purpose |
|---|---|
| `crates/app` | Desktop app (GPUI + GPUI Kit): window, widgets, dialogs, updates |
| `crates/cli` | `timberstat-cli`, the command line |
| `crates/engine` | Scan planning, walks, MFT reads and duplicate search, shared by the app and the CLI |
| `crates/scanner` | Folder walk |
| `crates/ntfs` | NTFS master file table reader (Fast NTFS) |
| `crates/diskprobe` | The one place that calls Windows directly: drive type and elevated launch |
| `crates/filesystem` | Scanned tree and size roll-up |
| `crates/search` | Query language |
| `crates/duplicates` | Duplicate detection |
| `crates/hashing` | File and folder checksums and manifests |
| `crates/fileops` | Delete, copy, move and rename |
| `crates/archive` | List, test, extract, create and add archives through installed handlers |
| `crates/export` | CSV and versioned JSON exports |
| `crates/scan-history` | Atomic, versioned scan storage |
| `crates/scan-comparison` | Scan diffs, size changes and growth trends |
| `crates/storage-insights` | Review-only cleanup candidates |
| `crates/dev-storage` | Developer storage detection and sizing |
| `crates/core` | Configuration, logging, shared types |
| `crates/perf` | Benchmark suite, not shipped |

## FAQ

**Why does Fast NTFS ask for administrator rights?**
It reads the volume's master file table directly, and Windows allows that only for administrators.
Walk scans need no rights.

**Why does Fast NTFS say the volume is not NTFS?**
Fast NTFS reads only NTFS volumes. For any other file system, use a Walk scan.

**Why is a folder marked partial?**
TimberStat could not read everything in it, usually because of permissions or files in use. The
entries it could not read are listed, so you can see what was skipped.

**Why don't the sizes match Explorer?**
TimberStat totals follow the size basis you chose. Logical size is what a file says it holds. On-disk
size is the space it takes, so compressed and sparse files differ, and hard links count once. Explorer
uses its own rules, so its numbers can differ too.

**Is it safe to delete what it finds?**
Deletion goes to the Recycle Bin and asks first. Permanent delete also asks, and you type to confirm.

**Which platforms are supported?**
The platform badge lists Windows and Linux. Fast NTFS, uninstall and the Windows integrations are
Windows only. macOS is not a listed platform.

**Why does an archive say no handler is available?**
TimberStat reads and writes archives through installed archive programs, such as 7-Zip. Install one,
then open the archive again.

**Can I change the keyboard shortcuts?**
Yes. Press **?** to see every shortcut, and change any of them there.

## License

Copyright (C) 2026 ItzDabbzz (Homestead Systems)

TimberStat is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License, version 3 only. It comes with no warranty. See [LICENSE](LICENSE).
