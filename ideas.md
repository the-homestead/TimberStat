# Ideas

## Open from earlier

- **Mass file rename** — support with our syntax or regex, supports template tags.
- **Mobile support** — Android scanning plan below. iPhone/iOS does not allow full-storage scanning; Files only gives user-picked documents.
- **Optional MCP server** — see [Optional MCP server](#optional-mcp-server) below.

## Scan speed / performance

### Slow folders widget

Show folders whose directory listings took the longest in the current scan, and let a row focus
that folder in the tree.

- `crates/scanner`: add `SlowFolder { path, list_millis, entries }` and `ScanReport.slow_folders`.
  Reuse the existing `Instant` around `list_into` and the slow-listing debug threshold (50 ms).
  Keep the top 200 in a bounded min-heap; build the path only for slow listings so the hot path
  stays allocation-free.
- `crates/core/src/workspace.rs`: new `WidgetKind::SlowFolders` (enum, `ALL`, title). Old saved
  layouts must still load.
- `crates/app/src/shell/slow_folders_view.rs`: table with Folder, Listing time, Entries, Share of
  listing time; sort toggle; total `list_ms_sum` / `max_list_ms` / wall time header; click a row
  to focus the folder and raise the Tree widget; empty state when nothing passed 50 ms.
- Optional Settings → Charts and scanning: slow threshold and top count.
- Tests: collector sorting/cap, workspace `ALL`/title/old layouts, render test.
- Acceptance: rows match the `slow directory listing` log lines from the same scan; clicking
  focuses the right node.
- v1 is live-scan only; persisting in saved scans needs a schema bump (defer).

### Precompute exclusion matchers once per scan

Remove per-entry string work from the walk.

- `crates/scanner/src/generic.rs` / `walk.rs`: build an `ExclusionMatcher` once from `ScanOptions`:
  lowered skipped names set on Windows (exact `OsString` elsewhere), normalized extension set
  with no trim/allocation per file, prepared path exclusions, hidden/system check.
- Replace hot-loop `is_skipped_name` / `is_excluded_extension` calls with matcher methods taking
  `&OsStr` / `&Path` without building `String`s. Keep the public helpers for tests.
- Tests: parity against old helpers for mixed case, Unicode, dotfiles, extensions with/without
  dots, path prefixes.
- Measure with `perf-scan --root "C:/" --runs 5 --threads 32 --no-memory` (median + min/max per
  `benchmarks/README.md`). Acceptance: identical counts, measurable wall/apply improvement.

### Batch coordinator apply

Cut single-threaded coordinator cost and worker blocking.

- Profile with `TIMBERSTAT_SCAN_STATS` on C: and A: to confirm `apply_ms` and worker result
  block time first.
- `generic.rs`: receive batches of `Listing`s (drain up to N after the first `recv`), add
  `Coordinator::apply_batch`, dispatch new child jobs once per batch; keep live-snapshot emission
  on the existing cadence/time check.
- If hardlink identity or orphan checks dominate apply, move hardlink dedupe to a sharded set or
  post-pass only if measurements prove it; do not guess.
- Preserve backpressure, pause/cancel checks, issue ordering, hardlink totals, and streaming
  progress.
- Tests: existing `backpressure.rs`, `refresh_roots_pause.rs`, `live.rs`, hardlink tests; new
  batch-vs-single equivalence test.
- Benchmark C: warm 5 runs; accept only if `apply_ms` drops and wall does not regress.

### Roll-up fusion (parallel only if justified)

Shrink or remove the full reverse `FileTree::roll_up` pass.

- Instrument `roll_up` in `TIMBERSTAT_SCAN_STATS` first (was ~1.3 s on C:).
- Preferred: fuse totals during `Coordinator::apply` (file sizes/counts propagate to ancestors,
  or track dirty ancestors) and measure depth cost.
- If fusion loses, try parallel roll-up over top-level subtrees into a temporary totals table
  with std threads (no `unsafe`), then apply.
- Keep full `FileTree::roll_up` as fallback for loaded scans and subtree edits.
- Tests: random trees give identical totals between fused and full roll-up, including files,
  directories, hardlink physical/logical, unknown physical size, incremental refresh.
- Acceptance: only keep if total wall drops without slowing insertion.

### Scan profiles

Named bundles of scan settings, optionally auto-selected per drive.

- `crates/core/src/config.rs`: `ScanProfile { id, name, settings }` bundling extensions, folder
  names, folder paths, globs, skip hidden/common, track hardlinks, threads, age/size rules and
  scan method preference. Config adds `profiles`, `default_profile`, `drive_profiles`.
- Migration: no profiles present means synthesize one `Default` profile from today's flat fields;
  flat fields stay readable for one schema generation.
- Settings → Filters/Scanning: Profiles section — list, rename, duplicate, delete (not the last),
  set default, per-drive override beside drive mode.
- Scan toolbar shows active profile with quick switch. CLI `--profile <id>` and `--list-profiles`.
- Tests: config round-trip, missing profile fallback, old config migration, delete constraints,
  CLI applies profile filters, drive profile selection.
- Acceptance: switching a profile changes the next scan only; existing users see no change.

## Filters

### Glob rules

Power-user exclusions such as `*.log`, `**/node_modules`, `C:\Windows\WinSxS\*`.

- Add `globset` as a direct dependency (already in the lock at 0.4.22).
- `ScanOptions.exclude_globs: Vec<String>`; compile once in `ExclusionMatcher`. Match full path
  and path relative to the scan root; normalize separators; case-insensitive on Windows; folder
  hits prune the subtree, file hits omit the file.
- Config `exclude_globs`; Settings → Filters rules table with kind (file/folder/both), pattern,
  remove, quick examples; CLI repeatable `--exclude-glob`.
- Tests: invalid pattern message, `**/node_modules` nested prune, `*.log`, drive-letter path,
  trailing slash, literal `[`, Windows separators.
- Acceptance: matcher overhead small and filtering matches existing path exclusions.

### Age and size rules

Skip tiny files, huge files, or files outside a modified-date window.

- `ScanOptions`: `min_file_bytes`, `max_file_bytes`, `modified_before_unix`,
  `modified_after_unix` (or a `FileRules` struct). Files only; directories always traversed;
  missing modified time is kept (fail open).
- Apply in Windows walker, MFT/Fast path, and Fast prune. Filters page numeric inputs with units
  (MB/GB, days), validation, reset; CLI `--min-size`, `--max-size`, `--older-than-days`,
  `--newer-than-days` with human-size parsing (`500mb`, `1.5gb`).
- Tests: exact size, zero-byte, missing timestamp, invalid values, totals exclude skipped files,
  generic vs Fast parity.
- Acceptance: identical filtering in walk and Fast prune.

### Import / export exclusion sets

Move filters between machines or share them.

- JSON envelope `{ version: 1, extensions, folder_names, folder_paths, globs, skip_hidden,
  skip_common_folders }`.
- Filters page **Export filters…** / **Import filters…** using `rfd` save/open dialogs on a
  background task. Validate and cap lists, normalize extensions; ask Merge or Replace with a
  confirmation dialog; never write until confirmed.
- Errors shown inline, no panics; only the chosen file is touched.
- Tests: round-trip, malformed JSON, unknown version, missing directory, merge dedupe
  (case-insensitive), replace preserves unrelated config keys.
- Acceptance: exported file imported on clean config reproduces identical `ScanOptions`.

### Copy / paste paths and rules

- Tree context menu: **Copy path**, **Copy name**, **Copy as exclusion rule**. Shortcut
  `Ctrl+Shift+C` copies the focused node path.
- Filters table row: **Copy value**, **Copy as JSON**. Add input accepts multi-line or
  comma-separated pasted values (trim, dedupe, reject empties).
- Use GPUI `ClipboardItem::new_string`; add accessibility labels to menu items.
- Tests: rule text generation (Windows paths/globs), multi-line paste normalization, menu tests.
- Acceptance: copied path pastes into Explorer/picker; pasting 10 extensions adds 10 rows.

## Insights & cleanup

### Folder growth report

Top folder growers/shrinkers between two saved scans.

- `crates/scan-comparison`: `top_growth(older, newer, min_delta_bytes, limit)` returning
  `FolderGrowth { path, older_bytes, newer_bytes, delta, older_files, newer_files, file_delta,
  pct }`; reuse path index / `DirectoryDelta`; handle added/deleted folders; flag likely renames.
- App: new `WidgetKind::Growth` (recommended) or section in Compare: baseline/newer scan pickers
  from `ScanStore`, top 25 rows, min-delta filter, growers/shrinkers toggle, click row → focus tree
  when newer scan is loaded.
- CSV export via existing `timberstat-export`; CLI `growth <old> <new> --top 25 --json`.
- Tests: added/deleted/nested changes, identical scans, zero-byte folders, Windows casing,
  rename detection; CSV round-trip.
- Acceptance: top deltas reconcile with total size delta; 1M-entry diff measured.

### Large-and-old files view

"What is big and untouched?"

- Dedicated `WidgetKind::LargeOldFiles` preset or extended `largest_view.rs`: thresholds larger
  than 100 MB / 500 MB / 1 GB / custom and older than 30 / 90 / 180 / 365 days / custom; table
  columns size, age/date, path/folder, share; sort by size or age; actions jump to folder,
  properties, recycle (existing confirmation), open.
- Walk the in-memory tree only; skip missing `modified_unix_secs` unless "include unknown dates"
  is checked. CLI `large --older-than-days --min-size`.
- Tests: mixed sizes/dates, local-timezone boundary, unknown dates excluded by default, empty
  state, render test.
- Acceptance: C: results match manual largest + age filter.

### Empty / zero-byte folder sweep

- `crates/storage-insights`: `empty_folders(tree, options)` post-order detector:
  - truly empty (no files, no subdirectories);
  - holds only empty folders;
  - only zero-byte files; never follow junctions/symlinks; skip scan root.
- Tool view or widget listing folder, child count, reason; checkboxes, preview, **Recycle Bin
  only**, refuse drive roots and non-empty folders; reuse `fileops` confirmation/recycle flow.
- Optional read-only CLI `timberstat empty <scan>`; deletion stays GUI-confirmed.
- Tests: nested empty chains, only-empty subfolders, zero-byte file, non-empty child, symlink
  handling.
- Acceptance: selected empty folder recycles or reports error; no non-empty ancestor removed.

### Storage budget alerts

- Config `budgets: Vec<BudgetRule { id, path, limit_bytes, growth_bytes, window_days, enabled }>`.
- Pure evaluator compares latest scan against previous baseline in `ScanStore` (or Fast baseline)
  for that path; returns `BudgetAlert { rule, current, delta, message, severity }`.
- v1: evaluate after every scan plus **Check now**; new small widget or footer banner; dismiss
  until next scan. v2: optional daily in-app check (off) and CLI `timberstat budgets check` for
  Task Scheduler/cron; exit nonzero on breach; never auto-elevate.
- Settings: rules table with path picker (rfd), size + window, enable.
- Tests: no baseline, missing path, growth over/under, limit breach, wrapped baseline, path case.
- Acceptance: folder crossing limit alerts once; below budget clears; no scans without opt-in.

## UI & platform

### Treemap color rules

- Config `treemap_rules: Vec<TreemapRule { id, match_kind: Extension|FolderName|PathGlob,
  pattern, color_rgb }>` ordered; first match wins, documented in UI.
- Apply in `treemap::color` after built-in kinds; all treemap/sunburst/pie/icicle/circle views
  share the scheme. Settings → Treemap colors: rules table with color chip, add/remove/reorder,
  preview, reset, validation; include in filters export/import.
- Accessibility: rule names in labels/tooltips; never color alone.
- Tests: precedence, Windows case behavior, invalid glob, color round-trip, existing kind colors
  unchanged with no rules.
- Acceptance: adding `png → red` recolors `.png` everywhere; removing restores defaults live.

### Make accent / primary visible across the app

- `Palette::from_app` in `widgets.rs`: add `primary`, `primary_foreground`, `selection`, `ring`
  already present.
- Wire real surfaces: active quick-add badges and active filters use `.bg(primary)` +
  `.text_color(primary_foreground)` instead of neutral `.primary()` buttons; selected tree/list
  row highlight when focused; active workspace/menu/toolbar selection and progress bars; focus
  rings keep `ring`.
- Keep high-contrast and light/dark readability; do not recolor treemap kinds (uses #treemap
  color rules).
- Tests: custom accent changes `cx.theme().primary` / `selection` / `ring`; palette reads
  primary; primary foreground contrast check.
- Acceptance: Gruvbox Amber and custom accent visibly change selected rows/badges/focus across
  main window with readable text.

### Explorer / file manager integration

- App accepts `timberstat <path>` to open/start a scan; single-instance IPC (Windows named pipe /
  Unix socket) queues scans in the running instance, else new window/spawn behavior documented.
- Windows: per-user `HKCU\Software\Classes\Directory\shell\TimberStat.Scan` and
  `Directory\Background\shell` with `%1`; Settings toggle **Show "Scan with TimberStat" in
  Explorer** writes/removes keys; installer and uninstaller clean up; registry wrapper lives in
  `diskprobe` (the unsafe-allowed crate).
- Linux: `.desktop` `MimeType=inode/directory`, action `Exec=timberstat %u`; package installs it.
- Tests: CLI arg parsing, registry toggle manual checklist on clean Windows profile, uninstall
  cleanup, paths with spaces/Unicode, scan opens correct folder.
- Acceptance: right-click folder → scan opens that folder; toggle off removes the menu.

## Integrations & platforms

### Optional MCP server

Opt-in local MCP server for AI apps, read-only first, built as its own binary.

- Separate `timberstat-mcp` program in a new workspace crate; stdio only, no network listener;
  unticked in installer and off by default in Settings (`mcp_enabled = false`).
- Config allowlist of roots; every tool rejects paths outside it; never triggers an admin
  prompt; bounded outputs/timeouts/cancellation; logs on stderr only; file names are untrusted
  text and never instructions.
- Stage 1 (read-only): `scan_path`, `scan_status`, `list_scans`/`open_saved_scan`, `summary`,
  `search` (existing DSL), `largest_files`, `duplicates`, `compare_scans`, `folder_growth`,
  `slow_folders`, `cleanup_suggestions` (empty folders + large-old files), `list_programs`.
  Resources for scan summaries and history.
- Stage 2 (reversible): Recycle Bin, rename, move, archive create — only through TimberStat's own
  approval window. Stage 3: uninstall and leftover cleanup with explicit confirmation; never
  permanent delete or force removal. Stage 4: see and control the open app.
- Tests: in-memory transport protocol tests, tool unit tests, denied-root tests, cancel/timeout
  tests, packaging check that binary is absent unless selected.
- Acceptance: a configured MCP client can list scans/search; nothing can write without GUI
  approval.

### Android scanning

iPhone/iOS cannot scan full storage. Android is the mobile target.

**Recommended first: desktop scans Android over ADB** (reuses scanner/filesystem/scan-history;
no Android UI required).

Phase 1 — Android scan helper binary:

- Small `timberstat-scan-android` bin using generic walker + scan-history writer; no GPUI, no
  `unsafe`. Cross-compile in CI with Android NDK for `aarch64-linux-android` (and armv7/x86_64
  if cheap); publish binaries as release assets with SHA-256 manifest.
- CLI `--root /sdcard --output /data/local/tmp/scan.tscan --progress`; same filters; skip
  `/proc`, `/sys`, `/dev`, `/run` via an Android default list. Scan shared storage visible to
  `adb shell`; do not chase app-private `/data/data`.

Phase 2 — Desktop UI:

- **Scan Android device** action in Places/toolbar: detect `adb` (configurable path), list
  devices with `adb devices -l`, show unauthorized/offline instructions; storage selector via
  `adb shell getprop` / `sm list-volumes all`, default `/sdcard`; optional SD card.
- Push helper to `/data/local/tmp`, `chmod 755`, run with argument array (no shell interpolation),
  stream progress, support Cancel, pull `.tscan` into scan store, open labeled
  `Android · <model> · Internal storage`; clean temp helper after scan. Never root; never modify
  device files in stage 1.
- Fallback message for missing/unauthorized adb or FUSE access denial.

Phase 3 — Companion APK (later, optional):

- For non-developers without USB debugging and for wireless scanning; SAF/MediaStore permissions,
  small native/Kotlin or mobile Rust UI, emits `.tscan` or streams data the desktop imports.

Tests / acceptance:

- Helper unit tests on host for filter/serialization; CI cross-compile gate; desktop tests mock
  adb output (devices, unauthorized, disconnect, cancel, non-zero exit, bad checksum).
- Manual checklist: Android 10/12/15, spaces/Unicode names, permission denial, unplug mid-scan
  leaves clean state. Security: no shell injection, verify helper hash, bounded logs, no network.

## Benchmark rules

- Follow `benchmarks/README.md`: at least 5 samples, median + min/max, never best run, truthful
  cache label, interleaved A/B on the same machine.
- `perf-scan --root "C:/" --runs 5 --threads 32 --no-memory` with `TIMBERSTAT_SCAN_STATS` for
  breakdowns; compare with `perf-scan compare`.
