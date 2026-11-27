# Archive handler fallback — TimberStat

Decision record for the Create-archive command palette work (kanban `t_28e2fbe2`, decision 3).

Status: **DECIDED — the row is disabled with a reason. There is no silent fallback to ZIP.**

## 1. The decision

When the external archiver needed for the requested format is not available on this host:

- The palette row for that format stays **visible** but is **disabled**.
- It carries an explicit reason string that names the missing capability.
- The app **never** silently creates a ZIP instead of the requested format.

Concrete rules:

1. A format is **creatable** on this host only if at least one *usable console* handler exists
   whose family lists that format in `HandlerFamily::create_formats()`
   (`crates/archive/src/handler.rs:71-91`).
2. A format that is not creatable renders as a disabled row with a reason such as
   `No installed handler can create TAR.GZ archives.`
3. `RAR` is always disabled in the Create-archive palette: no handler family lists `Rar` in
   `create_formats()` — 7-Zip can read RAR but cannot write it, and `unrar` is read-only.
   Reason text: `No installed handler can create RAR archives.`
4. The reason is computed from **create** capability, never from read capability.
5. If the user somehow reaches an operation for a non-creatable format anyway, the operation
   fails with `ArchiveError::NoHandler` (`crates/archive/src/error.rs:13-15`) and the failure is
   shown. It is not converted into another format.

## 2. Why not fall back to ZIP

- **The archive would lie about its own format.** A row labelled 7Z that writes a ZIP container
  produces a `.7z` file that is not a 7z archive. The user picked a format for a reason
  (compatibility, size, tooling); a silent substitution silently discards that decision.
- **The project rules already forbid hiding reduced functionality.** Plan §17: "Clearly
  communicate unavailable or reduced functionality"; Plan §9: "Do not assume external
  applications are installed." `docs/PLATFORM_COMPATIBILITY.md:3` states the same rule in
  binding form: "Unavailable or reduced functionality must be shown to the user, not hidden
  (Plan §17)." A silent ZIP fallback is exactly that hiding.
- **ZIP is not guaranteed either.** The fallback target is itself an external program. On the
  verification host (Windows 11, 2026-11-27) the `zip` CLI is **not installed**; the only working
  ZIP creation path is the 7-Zip/NanaZip console binary with `-tzip`. A "fall back to zip" rule
  would therefore fail on the very machines it is meant to rescue.
- **The crate already models the missing case as a first-class error.** `ArchiveError::NoHandler`
  and `HandlerCatalog::missing_message()` exist to report absence, not to paper over it.
- **Discoverability is preserved either way.** The palette already renders disabled rows with a
  warning-coloured reason (`crates/app/src/shell/palette.rs:117-156`) and keeps them visible but
  unconfirmable (`crates/core/src/command.rs:95-129`). Disabling with a reason loses nothing.

Rejected alternative, for the record: "silently uses zip as fallback" — declined. It violates the
platform-compatibility rule, mislabels the output, and depends on a program that is not
guaranteed to exist.

## 3. How the reason must be computed (read capability is not enough)

`HandlerCatalog::missing_message(format)` (`crates/archive/src/handler.rs:274-281`) answers
*read* capability: it reports "no handler" only when no installed family can **read** the format.
For the Create-archive palette that is the wrong question. A host with 7-Zip installed can read
RAR and every other format, so `missing_message` returns `None` for all 11 formats even though
only 8 of them are creatable and `RAR` is not creatable at all.

The palette must therefore use create capability:

```rust
let creatable = catalog
    .usable()
    .any(|handler| handler.family.create_formats().contains(&format));
```

## 4. Verified state of the archive crate (blocks a correct palette)

All findings below were produced by running the real crate against the real host on 2026-11-27
(detection + argv build + actual `create()` calls), not by reading code alone.

### 4.1 What the host actually has

| Family | Present | Program |
| --- | --- | --- |
| sevenzip | yes | `…\Microsoft\WindowsApps\7z.exe` (NanaZip console 7.0) |
| tar | yes | `C:\Windows\System32\tar.exe` (bsdtar) |
| unzip | yes | git-bash `usr\bin\unzip.exe` |
| gzip / bzip2 / xz | yes | git-bash / mingw64 |
| zip | **no** | `zip` CLI is not installed |
| zstd | **no** | no `zstd` binary |
| unrar | **no** | no `unrar` / WinRAR |

Creatable on this host (create-capable handler → real `create()` run, exit status 0, non-empty
file): ZIP, 7Z, TAR, TAR.GZ, TAR.XZ, TAR.ZST, GZIP, BZIP2, XZ, ZSTANDARD.
Not creatable: **RAR** (no family declares it).

### 4.2 Defect D1 — `create_handler()` selects by read capability

`HandlerCatalog::create_handler()` (`crates/archive/src/handler.rs:310-330`) iterates the
preferred order `sevenzip → tar → zip` but filters with `handler.family.can_read(format)`, not
with `create_formats()`. `SevenZip::read_formats()` is `ArchiveFormat::ALL`, so 7-Zip wins every
format even when it cannot write that format.

Measured with `ArchiveManager::create()`:

| Target | Handler picked | Result |
| --- | --- | --- |
| `probe_out.zip` | sevenzip | OK (178 bytes) |
| `probe_out.7z` | sevenzip | OK (156 bytes) |
| `probe_out.tar` | sevenzip | OK (2048 bytes) |
| `probe_out.tar.gz` | sevenzip | **ERR** `unsupported operation: NanaZip console (7z.exe) cannot create a TAR.GZ archive` |
| `probe_out.tar.xz` | sevenzip | **ERR** same, TAR.XZ |
| `probe_out.tar.zst` | sevenzip | **ERR** same, TAR.ZST |
| `probe_out.rar` | sevenzip | **ERR** same, RAR |

`tar` **can** create TAR.GZ / TAR.XZ / TAR.ZST (verified: exit status 0, 159 / 204 / 153 bytes).
So the engine currently fails on formats it is able to produce, purely because of the selection
rule.

**Required fix:** `create_handler()` must prefer the first usable handler whose family lists the
format in `create_formats()`, and must return `None` when no such handler exists.

### 4.3 Defect D2 — handler detection can bind a family to the wrong program

`known_extra_paths()` (`crates/archive/src/handler_detect.rs:16-32`) pushes
`C:\Windows\System32\tar.exe` into the generic `extra` list, and `locate()`
(`crates/archive/src/handler_detect.rs:181-186`) falls back to that generic list for **every**
candidate family. Measured detection on the host:

```
family=zstd   program=C:\Windows\System32\tar.exe      <- no zstd is installed
family=unrar  program=C:\Windows\System32\tar.exe      <- no unrar is installed
rejected: ["zip at C:\Windows\System32\tar.exe did not answer its version command"]
```

`zstd` passed verification because its probe is `--version` (which `tar.exe` answers) and `unrar`
passed because its probe accepts any banner (`tar.exe -?` prints usage). `zip` was located at
`tar.exe` and only rejected by luck of the exit code.

Consequence: the availability data the palette row depends on is not trustworthy until detection
binds a family only to programs that belong to that family.

**Required fix:** extra/known paths must be family-specific, and verification must confirm the
binary is actually the program it claims to be (e.g. check the banner names the expected tool).

### 4.4 Defect D3 — the reason text is read-based

`missing_message(format)` (`crates/archive/src/handler.rs:274-281`) returns `None` for RAR on a
host with 7-Zip installed, because 7-Zip can read RAR. A palette that trusts it would enable a
RAR row that cannot work. This decision uses `create_formats()` membership instead; the
crate-level `missing_message()` may stay read-oriented as long as the palette does not use it for
creation.

## 5. What the palette must do (summary for the builder)

1. Build the format list from the create-capable set, in the order fixed by the archive-format
   decision (`ZIP, 7Z, RAR, TAR, TAR.GZ, TAR.XZ, TAR.ZST, GZIP, BZIP2, XZ, ZSTANDARD`).
2. For each format, compute create capability from `HandlerFamily::create_formats()` over
   `catalog.usable()`.
3. Rows whose format is not creatable are disabled with a reason naming the missing capability.
   They remain visible, are not confirmable, and the reason is rendered under the row label.
4. The chosen handler must be the first usable one whose family lists the format in
   `create_formats()` (see D1) — the same predicate used for the row state, so an enabled row can
   always be executed.
5. Re-check capability at execution time (the handler may have been uninstalled since the palette
   was built) and fail with `NoHandler` rather than substituting a format.
6. No path in the create flow writes a ZIP in place of a requested non-ZIP format.

## 6. Verification performed

- Detection on the live host through `HandlerCatalog::detect()`: 8 usable console handlers,
  1 rejected entry, `missing_summary() == None`.
- Real archive creation through `ArchiveManager::create()` for zip, 7z, tar.gz, tar.xz, tar.zst,
  rar: successes and the three failures in §4.2, each with the archive size or the exact error.
- Direct argv construction through `ops::build(handler, format, Op::Create, …)` for all 11 formats
  against the create-capable handler, cross-checked against `create_formats()` membership.
- Round trip: created `probe_out.zip` (178 bytes) and re-listed it through
  `ArchiveManager::list()` → one entry, `probe_input.txt`.
