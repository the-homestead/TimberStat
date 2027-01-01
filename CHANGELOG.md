# Changelog

All notable changes to TimberStat are documented here. This file is generated from
Conventional Commits by git-cliff on each release; do not edit it by hand.

## [0.7.0] - 2027-01-01

### Added

- **app:** Hide or show Files tree columns from the header menu (5962dea)
- **installer:** Add /CLIPATH to put timberstat-cli on PATH in silent installs (44c4408)
- **core:** Add a setting for where the treemap color key goes (470d078)
- **app:** Move the treemap color key off the map (52c996c)
- **core:** Add a corner setting for the delete card (7d15e87)
- **app:** Mark several rows in the Files tree without moving it (914cc35)
- **app:** Group the right-click menu into submenus (854964e)
- **scan-history:** Keep and forget the last Fast scan of each drive (6192e8b)
- **diskprobe:** Read the serial number of a volume (6cd60fa)
- **engine:** Tell when a kept scan cannot be caught up (b616310)
- **core:** Add the keep_last_scan setting (eede4aa)
- **app:** Reopen the last scan at launch (3ae5433)
- **diskprobe:** Add the Explorer right-click command keys (4c40a05)
- **cli:** Add explorer-menu add and remove (ec914cd)
- **app:** Scan a folder given on the command line (81ce575)
- **app:** Add a Settings switch for the Explorer command (fff5227)
- **app:** Update from the installer for this build's architecture (6aa9762)
- **ci:** Build and publish Windows Arm64 packages (4e67987)
- **app:** Reopen the last scan on Linux (d16cbe5)
- **diskprobe:** Remove the Explorer command only for the copy it opens (f3b65e5)
- **app:** Add a flag that removes the Explorer command (4b6450e)

### Fixed

- **release:** Hash signed files with .NET in the signing script (3f75c7f)
- **app:** Clear clippy warnings in the Files tree menus (7354840)
- **app:** Keep the window usable while files are deleted (8931c54)
- **app:** Drop marks on items that a delete removed (67e151b)
- **app:** Attach the color key to the map and round the map's corners (0bcb1ec)
- **app:** Let the treemap take the height its header leaves (8a98c54)
- **app:** Ask where to save a graph CSV export (0db69b5)
- **scan-history:** Keep a last scan for paths without a drive letter (b73ec74)
- **packaging:** Remove the Explorer command on uninstall (86e8bd4)

### Changed

- **app:** Simplify folder view logic and remove unused constants (26683fb)
- **app:** Update column fitting logic to ensure all columns remain visible (1c3aeb5)

### Documentation

- **readme:** Fix view list, CLI and on-disk notes; add never-does and FAQ (f67067e)
- Add Scoop install and bucket notes (7705a14)
- Say when Scoop gets timberstat-cli (0357364)
- **privacy:** Add a privacy policy (138db43)
- Describe the /CLIPATH setup switch and its winget steps (b312b9e)
- Describe the treemap_legend setting (6aecff2)
- Describe the delete_card_corner setting (16d2610)
- Describe multi-select in the Files tree (4b6a44b)
- Describe the saved last scan and how to turn it off (aa8c82d)
- Describe the Explorer right-click command (8aec52e)
- Describe the Windows Arm64 packages (0cb03ed)
- Describe the kept last scan on Linux (447d692)
- Describe what uninstall does with the Explorer command (ece2f2e)
- Say which builds have the Arm64 files (71afceb)

### Build and CI

- Ship timberstat-cli in the portable archives (23c1e81)
- **winget:** Add the privacy policy URL (94a9187)
- **winget:** Update the manifests to 0.6.0 (dd16f52)
- **deps:** Update zbus and zvariant to fix security advisories (07f6a87)
- **deny:** Drop the RUSTSEC-2026-0724 exception (b93d9fb)
- **cargo:** Link the CRT statically for Windows Arm64 (662ab4e)
- **packaging:** Add an Arm64 branch to the WiX template (7377d70)
- **tools:** Require both Windows installers before signing (3ffa03a)
- **scripts:** Send the x64 and Arm64 installers to winget (1c4a53d)
- Install the x64 cargo-packager for the Arm64 build (9e54acd)
- Bump taiki-e/install-action (c69e6e2)

## [0.6.0] - 2026-12-27

### Added

- **core:** Add a Show changelog command (1a7d60e)
- **app:** Show the changelog from the Help menu (4def81f)
- **core:** Add an About command (9b722af)
- **app:** Add an About dialog to the Help menu (2cc492c)
- **app:** Describe Homestead Systems and link its pages in About (23548cc)
- **app:** Split the changelog into a card per release (6d488cd)
- **app:** Enhance About dialog description with additional community details (03c318d)
- **usn:** Parse change-journal records and expose a visiting reader (da51807)
- **usn:** Merge change-journal record parsing (2fdc1d4)
- **ntfs:** Tag MFT tree nodes with their file reference (ad133d6)
- **ntfs:** Merge MFT file references on tree nodes (9cfa4fb)
- **scan-history:** Persist a USN journal checkpoint per saved scan (be11c3f)
- **scan-history:** Merge saved-scan journal checkpoints (dd7863b)
- **usn:** Apply journal changes to a saved Fast baseline (a7802ff)
- **usn:** Merge incremental journal refresh for Fast scans (32b2964)
- **scanner:** Log slow folder listings and walk timing breakdown (b25b797)
- **settings:** Add debug logging and scanner tuning controls (c3fd2bc)
- **settings:** Add filters tab, folder picker and default skip lists (0a51002)
- **settings:** Separate the exclusion tables with rules (2457987)

### Fixed

- **uninstall:** Offer an install folder as certain only when it holds the program (f91b44a)
- **ntfs:** Reject a runlist offset past its attribute (dd1e820)
- **ntfs:** Do not allocate a saved tree's claimed name length up front (2621490)
- **app:** Keep each preview path on one line (facb62c)
- **app:** Show the Restore list as names with their folders (c38cf31)
- **app:** Name the copyright holder in the app details (83952bf)
- **scanner:** Build the Windows path helper only on Windows (a836134)
- **scanner:** Silence the Windows-only Location fields on other targets (89cf205)
- **scanner:** Merge main's Linux clippy fix into dir-query branch (b172cbb)
- **settings:** Show the palette accent in the custom accent picker (920954b)
- **settings:** Pick exclusion folders without freezing the UI (3c475ba)
- **themes:** Store the primary preset id when a swatch is clicked (c96689c)
- **ntfs:** Bound the file-name capacity hint (18351d2)
- **engine:** Keep the servicing-temp exclusion path-only (9762347)

### Performance

- **fileops:** Preview a delete without listing every entry (12c6547)
- **bench:** Warm up scans, sweep threads, and gate regressions (a600e18)
- **scanner:** Open folders relative to their parent handle (25669d5)
- **scan:** Cap live snapshot cost and inline file identity (c5dc04b)
- **tree:** Store nodes in fixed-size chunks instead of one growing Vec (b85bd8c)
- **ntfs:** Trim the Fast scan's catalog, MFT read and tree IO (771ae5c)
- **ntfs:** Move catalog names into the tree and unshare parser queues (a324b98)
- **scan-history:** Encode scan files straight from the tree or scan (acf5cf6)
- **walk:** Drop full paths from NTFS folder jobs and skip fresh roll-up reset (462fed2)
- **scan:** Merge walk path and roll-up improvements (1dc9478)
- **scan-history:** Decode saved scans straight into the tree (c4c42ca)
- **scan-history:** Merge streamed saved-scan opening (c5432dd)
- **ntfs:** Fold MFT records into the catalog from the parser workers (737357b)
- **ntfs:** Merge sharded catalog inserts (2dd6f64)
- **ntfs:** Reuse catalog entries in place while building the tree (f8aeae2)
- **ntfs:** Merge in-place catalog tree building (6119a25)
- **walk:** Compare skipped folder names without lossy copies (b915441)
- **walk:** Merge lossless skipped-name comparison (ddc79c0)
- **diskprobe:** Skip the empty-trailing directory query on NTFS (17a2d3c)
- **diskprobe:** Merge skipped trailing directory query (4810f5a)
- **walk:** Poll cancellation once per progress interval instead of every entry (2a8e050)
- **walk:** Merge coordinator cancellation polling change (78b5339)
- **walk:** Precompute normalized extension exclusions once per scan (51d8a78)
- **walk:** Merge precomputed exclusion checks (ee3a9bc)
- **filesystem:** Store short node names inline instead of boxing every name (4b6594e)
- **filesystem:** Merge inline short node names (f63ae51)
- **filesystem:** Store node names in a shared tree-name arena (da8fe1e)
- **filesystem:** Merge shared tree-name arena and API sweep (d49fbd4)

### Changed

- **settings:** Use rfd for the native folder picker (d4e0efe)

### Documentation

- **security:** Link private reporting and mention fuzzing (4ad718b)
- **readme:** Add the copyright notice (1df2644)
- **readme:** Name the copyright holder (9c2c36a)
- **readme:** Add release, build and license badges (4655d5d)
- **readme:** Open each screenshot full size when clicked (94b811f)
- **ideas:** Refresh open plans and add feature proposals (eef7ea3)

### Tests

- **fuzz:** Add targets for the NTFS and archive listing parsers (d0b67ab)

### Build and CI

- Bump the actions group across 1 directory with 3 updates (#1) (370f7c8)
- **winget:** Update the manifests to 0.5.2 (5d2c587)
- **winget:** Use the 1.28 manifest format (dbab08b)
- **winget:** Add copyright and versioned license and README links (517f9de)
- Add clippy results to code scanning (308ac64)
- Add OpenSSF Scorecard analysis (f74893c)
- Set the toolchain for clippy code scanning (1e3561a)
- Run beta from the push instead of workflow_run (51a813f)
- Stop storing git credentials after checkout (9d21faa)
- **fuzz:** Run the fuzz targets on parser changes and weekly (41d794f)
- **fuzz:** Build the targets for glibc, not musl (e54fe3a)
- **winget:** Name the copyright holder (c4bdee7)
- **deps:** Update rfd to 0.18 (93ba698)
- **deps:** Update zbus 6.5 to 6.9 for RUSTSEC-2026-0724 (f2d2813)
- **deny:** Ignore RUSTSEC-2026-0724 for zbus 5.x until a fix ships (ab94d87)

### Maintenance

- Stop tracking python bytecode caches (4d4cacb)

## [0.5.2] - 2026-12-25

### Fixed

- **app:** Name Homestead Systems as the publisher (f4198c0)

### Build and CI

- **winget:** Update the manifests to 0.5.1 (1fb7d3d)
- **winget:** Rename the package to HomesteadSystems.TimberStat (2a23baa)

## [0.5.1] - 2026-12-25

### Added

- **cli:** Add and remove its folder on PATH (5fafec4)
- **installer:** Include the CLI and offer to add it to PATH (0e00d3e)

### Fixed

- **app:** Fill in the file details on Windows (0be54c2)
- **app:** Name the company and copyright in the installer (8c4af82)
- **build:** Start on a clean Windows (d63c596)

### Documentation

- Describe the CLI in the installers (077acc5)

### Build and CI

- **release:** Write the changelog once per release (cd48c5b)
- **scripts:** Find gzip for the Windows checks (93d5257)
- **release:** Sign with the real gh and minisign (c43dac4)

## [0.5.0] - 2026-12-25

### Added

- **diskprobe:** Add a held folder for elevated helpers (2d26b7e)
- **archive:** Let callers stop a running handler (81f477e)
- **diskprobe:** List running processes (93072ab)
- **updater:** Require signed updates (b2ea2ee)
- **tools:** Add a script that signs a draft release (4c04433)
- **scripts:** Add Windows setup, check and release scripts (96e9057)
- **scripts:** Add Linux setup, check and release scripts (1e28a60)
- **core:** Open with the tree, summary and treemap (a13afec)
- **core:** Remember that the tour was shown (b8a7545)
- **core:** Add eight editor themes (3a9c1b6)
- **app:** Offer the new themes and make the tiles reachable by keyboard (49ac24c)
- **app:** Show workspaces as pictures of their layout (7a37c70)
- **app:** Move Places to a dialog with a toolbar button (8ae33d2)
- **app:** Add a first-run tour (5ea049e)
- **app:** Make every folder tree column resizable (3da8303)
- **app:** Open developer storage items in the charts (90c341d)
- **core:** Give each built-in workspace one question to answer (0af5f57)
- **app:** Add a Largest files list and the new workspaces (d69e1f8)
- **app:** Put Uninstall programs on the toolbar, start screen and tour (01dc867)
- **app:** Highlight a file type in the charts (5d87582)
- **uninstall:** Give Store apps their Start menu names (90358e0)
- **app:** Reorganize the Uninstall programs window (0aef73a)

### Fixed

- **engine:** Keep the elevated scan helper inside its own folder (905f8f1)
- **uninstall:** Refuse shared folders, other spellings and links (8edfd9a)
- **uninstall:** Protect shared registry lists (2c8779b)
- **uninstall:** Never overwrite a registry backup (f603638)
- **uninstall:** Hold the backup folder during elevated removal (8b6fff2)
- **archive:** Extract large single files whole (0364224)
- **archive:** Refuse a listing that was cut short (3845310)
- **archive:** Do not read file names as options (ed6cbec)
- **app:** Stop the archive tool when Stop is pressed (b7110a2)
- **app:** Limit update downloads in size and time (29f5345)
- **app:** Do not install updates over portable and all-users copies (5256021)
- **scan-history:** Load scans that hold special files (772118f)
- **export:** Mark names that read as formulas as text in CSV (2bcf59d)
- **deps:** Update serde_json for three advisories (6ee3b8d)
- **archive:** Refuse links that lead outside the destination (c96564b)
- **scripts:** Make the Linux scripts executable (f6224ec)
- **app:** Make the text on status tags readable (bd5de17)
- **app:** Bundle the package icons (9495258)
- **app:** Show a folder's full on-disk size on hover (7bde0de)
- **app:** Copy a folder's full sizes with its details (b52a1b9)
- **app:** Show a folder's full sizes in Properties (d02d780)

### Performance

- **scan-history:** List scans without decoding their entries (5589885)
- **uninstall:** List processes without starting PowerShell (6fcbd45)
- **filesystem:** Shrink tree nodes from 184 to 152 bytes (6762b63)
- **duplicates:** Do not hash small files twice (1634ea5)
- **scanner:** Space out live snapshots on large scans (f469503)
- **app:** Build treemap text only where it can show (c3912e5)

### Documentation

- **security:** Describe the helpers, archives, updates and builds as they are now (99a075a)
- **readme:** Cover update limits and the Rust 1.95 check (fd9c503)
- **ideas:** Add link to mobile support project (47a0fa5)
- **release:** Describe signing, attestations and winget (4ba2b6b)
- **security:** Describe signed updates, attestations and archive links (51dc6a4)
- **readme:** Show how to verify a download (62376b8)
- **contributing:** Describe the git hooks (f24a316)
- **contributing:** Use the setup and check scripts (3b2f6fe)
- **release:** Use the release scripts (4586ca1)
- **accessibility:** Cover Places, workspaces and the tour (a70e059)
- **readme:** Describe the workspaces and the Largest files list (abfa748)
- **accessibility:** Cover the largest files, column handles and developer storage (e195b83)
- **readme:** Mention uninstalling programs (cf82942)
- **accessibility:** Cover the toolbar buttons (eb1e4fb)
- **readme:** Mention highlighting a file type (50bb7e5)
- **accessibility:** Cover the file type buttons (d73c034)
- **ideas:** Add an optional MCP server (f713225)
- **readme:** Describe sorting and filtering installed programs (643759f)
- **accessibility:** Cover the Uninstall programs window (592f7ca)
- **readme:** Show the app in staggered screenshots (2c1737c)
- **readme:** Remove the old drive screenshot (0ca22d8)
- **readme:** Use a generic folder name in the banner (6405010)
- **readme:** Show uninstalling, workspaces and themes (5f16a8f)
- **readme:** Show the Neutral and Gruvbox themes (31a5c20)
- **readme:** Show both themes in dark and light (02ea405)
- **readme:** Add dark Gruvbox theme image to overview (735d423)

### Tests

- **app:** Start every test from its own layout (d5238d8)

### Build and CI

- Give write access only to the publish jobs (ee99128)
- Check the AppRun download against a hash (653dc75)
- Pin actions to commits (69ff03a)
- Really check with Rust 1.95 (a03d621)
- **release:** Attest builds and hold releases as drafts until signed (c99290f)
- **beta:** Attest builds (d6e5572)
- **winget:** Add package manifests (da2b5dd)
- **dependabot:** Update workflow actions monthly (f845f09)
- **hooks:** Check commits and pushes with lefthook (881a680)
- **repo:** Pin line endings for scripts (f3a5d7f)

### Style

- **app:** Satisfy the Rust 1.101 lint in the folder tree (f06e6e7)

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


