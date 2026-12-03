# Changelog

All notable changes to TimberStat are documented here. This file is generated from
Conventional Commits by git-cliff on each release; do not edit it by hand.

## [0.4.2] - 2026-12-03

### Tests

- **diskprobe:** Do not require the system drive to report a seek penalty (5809dad)

## [0.4.1] - 2026-12-03

### Fixed

- **fileops:** Count a vanished parent folder as already missing on Linux (38f4511)

## [0.4.0] - 2026-12-03

### Added

- Customizable treemap colors, color pickers and a reorganized Settings (9b7aa36)

### Documentation

- Add community, contributing and accessibility guides (9d83f11)

### Tests

- Raise workspace line coverage to ~79% (2cb364e)

### Build and CI

- Enforce the 80% line coverage gate on the GUI-free crates (a71d852)

## [0.3.2] - 2026-12-02

### Added

- Uninstall programs and close-all folders; release v0.3.2 (0bfc199)

### Fixed

- **ci:** Make uninstall tests Windows-only and allow BSL-1.0 (4e8d939)
- **ci:** Keep the uninstall and icon code clean on Linux (39bc0f9)

### Documentation

- **readme:** Show the C: drive treemap scan (8fe8851)

### Maintenance

- **docs:** Remove the docs folder and the root plan (f96cfaf)
- Drop plan and phase references from comments and docs (89a412a)

## [0.3.1] - 2026-12-01

### Added

- **update:** Check GitHub for a newer release and install it (d538fc6)

### Fixed

- **release:** Place AppRun at 0755 so the Linux AppImage builds (0c042df)
- **theme:** Make Neutral the default tile instead of a separate Application tile (84407cb)

### Documentation

- **readme:** Show a real treemap scan in the hero image (c81ff22)
- **readme:** Cover the current features, crates and command line (114e9a4)
- **readme:** Replace the old scan screenshot with the new treemap (e6a9fe3)

### Maintenance

- **deny:** Allow CDLA-Permissive-2.0 for the update check's TLS roots (0295450)

## [0.3.0] - 2026-12-01

### Added

- **tree columns:** Column resize via drag handles and width persistence to config.json (2ab728c)
- **ui:** Group View menu into category submenus (67bf1dc)
- **settings:** Enlarge dialog and embed keybind editor (2aef25b)
- **ntfs:** Keep MFT timestamps and attributes (5c64a0f)
- **ui:** Preview widget moves and fill chart space (733fdd0)
- **workspace:** Split-plane layout with five-zone drops (8ca6b1b)
- **theme:** Palette picker in settings with 30-token palettes (509fb3f)
- **theme:** Mirror the web customizer's 25-token palette (1ed57b6)
- **workspace:** Add a widget from the View menu (fc4ab63)

### Fixed

- **tree:** Resize columns through GPUI drag events (4035c9d)
- **ui:** Keep hover cards and context menus on screen (34d12d8)
- **settings:** Give shortcut editor full width (d4473a2)
- **workspace:** Clear the drag state and stop the split tree dropping panes (77a35ab)
- **theme:** Apply the corner radius across the app (698e4a6)
- **ci:** Clear clippy failures and cut redundant CI runs (3e0d943)

### Maintenance

- **ci:** Remove the nightly performance workflow (6a72945)

## [0.2.0] - 2026-11-29

### Added

- **app:** Right-click menu uses gpui-kit's PopupMenu (43d0c35)
- **dev-storage:** Add review-only developer analysis (acfabd6)
- **scan-history:** Atomic, versioned scan persistence (Plan 14) (e197e08)
- **scan-comparison:** Add scan diffs and growth trends (a28a80e)
- **export:** Add CSV and JSON scan exports (e293195)
- **cli:** Add headless scan and analysis commands (bae18e1)
- **app:** Add searchable command palette (a552170)
- **platform:** Linux paths for shell labels, mount discovery and tests (Plan 17) (09aa2b2)
- **app:** Menu bar in a gpui-kit TitleBar, Settings component, compact menus (2ac8ff7)
- **app:** Settings is a gpui-kit modal dialog; menus gain file, search and exit items (be0cd64)
- **app:** Workspaces move to the bottom status bar (79bcf64)
- **scan:** Skip System Volume Information; shared timer lines for CLI and GUI (a5abc46)
- **scan:** Auto scan mode picks the file table for spinning hard disks (dd80aea)
- **diskprobe:** Native spinning-disk check replaces the PowerShell probe (a629edc)
- **fast:** One elevated helper per app run, requests through a per-run folder (4b0c614)
- **palette:** Visualize, switch workspace and toggle panels act directly (76c3072)
- **app:** Scan comparison widget with snapshots, change highlights and growth trend (123515a)
- **duplicates:** File compare, duplicate folders, on-disk reclaim (f7405a9)
- **core:** Archive.preferred_handler config key (per-user) (07679a7)
- **files:** Sortable columns, modified and extension columns, hidden toggle, type icons, lazy folders, refresh keeps view (90594bd)
- **fileops:** Change attributes, create symlinks and .lnk shortcuts (398ef7d)
- **core:** Portable mode keeps config, logs and fast-scan files beside the exe (e1040b3)
- **perf:** Benchmark suite, synthetic datasets and memory sampling (366cd95)
- **app:** Save the open scan and reopen saved scans (Plan 14) (bdb8368)
- **archive:** Wire archive crate into the app and CLI, add archive browser (8de9157)
- **app:** Export and import scans from the File menu and palette (dfd2350)
- **workspace:** Developer storage analysis preset and widget (76dba30)
- **scanner:** Extension exclusion, pause/resume, multi-root merge, subtree refresh (5262ab4)
- **app:** Sunburst depth, zoom, clickable breadcrumb, refresh and CSV export (fa1b97a)
- **shell:** Add compare mode and shared graph colours (182f568)
- **fileops:** Create folder and file, duplicate, keep-times copy (5feae55)
- **fileops:** In-memory tree sync for create and duplicate (ad2b88d)
- **app:** File menu: copy name, relative path, metadata, open, create, duplicate, cut/paste (9d047a0)
- Wire rescued live charts, chart layouts and scanner work into main (ca96cd8)
- Connect pause, exclusions, multi-root and folder rescan through the engine; fix menu actions (e86ce56)
- **hashing:** CRC32, XXH3, MD5, SHA-1, SHA-256, SHA-512 and BLAKE3 with GNU, BSD and SFV manifests (1494ff0)
- **fileops:** Restore items from the Recycle Bin (26cd99b)
- **ui:** Keyboard focus, shortcuts, high-contrast theme and accent (744aa82)
- **archive:** Overwrite policy, zip-slip refusal, create refuses existing archives; CLI create/add (3d10cf9)
- **cli:** Hash any algorithm on files and folders; manifest create and verify (e0d6adf)
- **app:** Properties with checksums, manifests, archive extract/add, Recycle Bin restore (fb35374)
- **search:** Regex and checksum terms, saved searches and history (9bf5375)
- **app:** Multi-select, back/forward, bookmarks and recent folders, drag to move (aff8dfe)
- **app:** Age heatmap, modification timeline and storage composition widgets (4707c09)
- **app:** Live config reload, theme choice, reduced motion, keyboard treemap (77c068c)
- **app:** Colour the treemap by kind or age; full keyboard control with a shortcut editor (eec6114)
- **treemap:** Readable grouped tiles, cushion shading, wheel zoom, free space block (96ad6ec)
- **treemap:** Draw every file to full depth; colour files by type, opaque folders by role (bf283f4)

### Fixed

- **app:** Anchor the View menu to the window's top-right (cb4d86c)
- **archive:** Resolve split imports and visibility; fmt (c652008)
- **app:** Menu bar is gpui-kit's AppMenuBar inside TitleBar, menus use actions (223a140)
- **app:** Reload the menu bar after the frame, not during render (543749b)
- **app:** Settings and workspace panels close on outside press, not a full-window layer (22a0f30)
- **app:** A drive's disk check counts as busy, so a second click cannot start a scan (59aaa81)
- **app:** Show the disk-type check as its own scan phase (462205a)
- **app:** A finished disk check no longer blocks the scan it was for (ddd6df7)
- **fast:** Helper writes the summary and folder tree as one result file (174428f)
- **scanner:** Bound the generic walk's job and result queues (e5e51f6)
- **integrate:** Perf reads method from tree provenance; restore level() test helper after merge (6310405)
- **scan-history:** Saved scans load back intact; rebuild tree from a scan (Plan 14) (616c810)
- **app:** Walk reads method from tree provenance (report has no method) (b1467c0)
- **archive:** Honour selection, password flow, tar and parser fixes (92ff651)
- **security:** Cap handler output, skip relative PATH entries, diskprobe doc comment (5190ce0)
- **treemap:** Fold tiny items, no gaps, merged folder chains, tooltip stays on the board (dfe39f3)

### Performance

- Bulk Windows folder listing, off-thread analyses, fast top-N (40cce29)
- **treemap:** Legend reads the kinds worked out at layout (c4c27db)

### Changed

- [**breaking**] Rename all crates hmstd-* to timberstat-* (ab2b112)
- **archive:** Split handler detection out of handler.rs (500-line rule) (0377f5e)
- **engine:** One shared scan and duplicate engine for the CLI and the GUI (3ebc78b)
- **scan:** Unify method and provenance (b32bcb2)

### Documentation

- **security:** Add SECURITY.md and security review record (26c7f59)
- **bench:** BENCHMARKS.md with measured results and method (703f256)
- **archive:** Declare disabled-row fallback for missing external archiver (290b38a)
- Roadmap status, decisions and performance targets; security re-review (6af92ee)

### Tests

- **scale:** Measure Node size and 1M-entry roll-up and compare (fa72d04)
- **app:** Pin the Files tree preview's worst-case row count (d8fbede)
- **core:** Snapshot dir check ignores case; directories lowercases the app name on Linux (1c0f43b)
- **engine:** Prune test uses relative paths so exclusions match on Linux (0ac2549)

### Build and CI

- Report line coverage with cargo-llvm-cov (38a1709)

### Maintenance

- **cli:** Lock timberstat-core dependency for timing lines (9e9fc8b)
- Version 0.2.0 (49d73be)

### P5.2

- Add hmstd-archive crate for archive management (list, test, extract, create, add via installed handlers) (64ac742)

### P5.3

- Add review-only storage insights (9d102d7)

### Style

- Cargo fmt on treemap (98cb772)

## [0.1.0] - 2026-11-26

### Added

- Add GPUI shell and versioned configuration (Phase 1) (aa20e9f)
- Add filesystem model, scanner, and volume scanning in the app (6a24f1c)
- Add NTFS MFT reader (hmstd-ntfs) and name unreadable paths (7d8af64)
- Fast NTFS scan in the window, redesigned layout (665b444)
- Walk progress and partial-result alert, using GPUI Kit components (0556406)
- Fast scan progress bar, and open the window at normal size (510def6)
- WizTree-style nested treemap, pie tooltip sizes, sunburst module split (9971fcc)
- Fast NTFS scan returns the full folder tree (7e35ea5)
- Treemap double-click, tile menu, on-disk size toggle (5dbed38)
- Search highlighting across treemap and sunburst (94bd11c)
- Search highlighting in the folder tree (3f1b74a)
- WizTree-style main layout (2dab704)
- **app:** Widget layer for the content area (1697034)
- **search:** Hmstd-search query language (d7fab28)
- **app:** Query language wired into search, tree and graphs (87cf0be)
- **app:** Settings panel with UI scale, shared-edge widget resize, 2px gap (9f4458e)
- **app:** Tiled widget layout, shadcn-style empty states (ab65a54)
- **fileops:** Delete, copy, move and rename engine with confirmation gate (ec9bb07)
- **app:** Add guarded delete workflow (ef1eb7d)
- **app:** New top bar; Extensions and Summary scroll (f80fbbf)
- **app:** Copy, move and rename dialogs wired into the context menu (1abcb22)
- **duplicates:** Staged duplicate detection and duplicate panel (7838fe6)
- **search:** Dup:yes / dup:no term over the duplicate result (b1a3123)
- [**breaking**] Rename the app to TimberStat (84fbc2c)
- **app:** App icon in the exe, window, taskbar, installers and Linux packages (b9f0f72)
- **app:** Save and restore visualization workspaces (27816a7)

### Fixed

- Symlinks add no logical size; hard-link test accepts either path (131aaf5)
- File tree search lists only matches (d006f97)
- Split the stacked banner (2c1ec1c)
- **app:** Folder tree rows, graph scroll, ui_scale setting (5a3fae4)
- **app:** Widget move pushes neighbours, saved layouts settle, tree rows (8125565)
- **app:** Folder tree rows, graphs fit their widget, 5px padding, compact Summary (1be8a83)
- **app:** Folder tree columns line up; widgets size from measured box; more padding (d27dc28)
- **app:** Set scrollbar mode through the theme API; log theme mode changes (25d7a60)
- **app:** Search finds matches at any depth in the tree and graphs (ef0fec1)
- **fileops:** Reparse-point check compiles cleanly on Linux (6a9c0c4)

### Performance

- List directories on worker threads, cut per-entry cost (34cbeba)

### Documentation

- Add Phase 0 architecture, research, and roadmap (0c8325a)
- New README with hero, C: screenshot, downloads, features and search guide (c982632)
- GitHub social preview image (640x320 and 1280x640 PNG) (f3946ec)

### Tests

- **search:** Refine query integration coverage (ac495e0)
- **duplicates:** Cover the byte-verify gate directly (cb67e56)
- **fileops:** Split the Unix link test into copy and same-volume move (1ecb4c2)

### Build and CI

- Install fontconfig and GPUI system libraries on Ubuntu jobs (b417561)
- Semantic releases with Windows installers and Linux packages (6ee257a)

### Maintenance

- Add CI workflow, dependency policy, README and CHANGELOG (9be01c0)


