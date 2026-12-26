# Security Policy

TimberStat reads NTFS metadata through an elevated helper, runs external archive tools, and
uses a small amount of `unsafe` Windows FFI. This file states what is trusted, what is not, and
how to report a problem.

## Supported versions

TimberStat is pre-1.0. Only the current `main` branch is supported. Security fixes land on `main`;
there are no backports.

## Reporting a vulnerability

Do not open a public issue for a security problem.

Report privately through GitHub private vulnerability reporting:
<https://github.com/the-homestead/TimberStat/security/advisories/new>
(or the repository's Security tab, "Report a vulnerability").

Include:

- TimberStat commit hash and Windows version.
- Steps to reproduce, and the observed and expected result.
- Impact as you understand it (for example: which user or process is affected).

## Trust model

### Same-user processes are inside the trust boundary

TimberStat does not defend against code already running as the logged-in user. Anything that can
write to the user's profile can also read TimberStat's files and send it requests. The points below
describe what that means for each feature.

### Elevated Fast-scan helper

- **What it does.** On a Fast scan, TimberStat starts one elevated copy of itself through the
  Windows consent prompt (`runas`, window hidden, `--fast-service <dir>`). The helper reads the
  NTFS master file table for one drive and writes a summary and folder tree. It is started once per
  app run.
- **What it reads.** File-table metadata only: names, sizes, timestamps and link counts, for any
  drive letter. It does not read file contents. The `timberstat-ntfs` crate has no `unsafe` code and
  reads boot-sector and MFT records only.
- **What it accepts.** A request is one small file holding a drive volume (`//./X:`) and a number.
  It cannot name a path. The helper picks the result names itself.
- **Where it writes.** Only new files, directly inside the run folder. Before anything else it
  checks that the folder is a plain folder named like a run folder and holding only run files. It
  then resolves the path once and keeps a file open inside, so the folder and its parents cannot be
  renamed or swapped for a junction while it runs (`timberstat_diskprobe::helper_folder`). On exit it
  removes the files it knows by name, never a whole folder tree.
- **Lifetime.** The helper exits 30 seconds after the app stops refreshing its `alive` file.
- **Same-user read exposure.** One consent grants every process running as the same user a way to
  ask the helper for a listing of any drive, for as long as the helper stays up. Requests,
  heartbeat and results are plain files in `%LOCALAPPDATA%\TimberStat\fast\<pid>-<nanos>\`. The
  helper does not authenticate requests. A result file contains the names of files on the whole
  volume, including other users' folders. The app deletes result files after a normal read, but a
  crash can leave them behind.
- **What this does not allow.** Same-user code cannot read file contents through the helper and
  cannot run code in the helper. It also cannot create, change or delete files outside the run folder
  through it.

### Elevated removal helper

- **What it does.** Force Removal starts an elevated copy (`--registry-helper`) when the normal user
  may not delete an item. Each run has its own Windows consent prompt and ends when its list is done.
- **What it accepts.** Registry keys, registry values and paths, as command-line arguments. It checks
  every item again against the same protected-location rules as the app
  (`crates/uninstall/src/safety.rs`, `check_registry_key`). Files go to the Recycle Bin, and registry
  items are exported to the backup folder first.
- **Where it writes.** Only new files in the backup folder, which it holds open in the same way as the
  Fast-scan helper. It deletes nothing when it cannot create its result file.
- **What this does not stop.** The consent prompt names TimberStat, not the items. Another program of
  the same user could start this helper with a list of its own, and an approved prompt would remove
  those items if the rules allow them. Decline a prompt you did not ask for.

### Unsafe code

- Only `timberstat-diskprobe` may use `unsafe`. Its `Cargo.toml` sets `unsafe_code = "allow"`. Every
  other crate that inherits the workspace lints has `unsafe_code = "forbid"`.
- The crate has 40 `unsafe` blocks across six files:
  - `icon.rs` (13): reads a file type's icon through the shell and GDI.
  - `dir_list.rs` (6): opens a folder for listing and reads its entries.
  - `process.rs` (6): lists running processes and their program paths.
  - `usn.rs` (6): reads the NTFS change journal.
  - `elevate.rs` (5): starts the elevated helper and waits for it.
  - `lib.rs` (4): drive free space and the seek-penalty query.
- No file or volume is opened with write access in these blocks. The device controls used only read:
  `IOCTL_STORAGE_QUERY_PROPERTY`, `FSCTL_QUERY_USN_JOURNAL` and `FSCTL_READ_USN_JOURNAL`.
- Changes to this crate need a reviewer who reads each `unsafe` block against its `SAFETY:` comment.

### Archive handlers

- **Where it is used.** The app and `timberstat-cli` list, test, extract, create and add to archives.
- **How it runs tools.** Archive work calls external programs (7-Zip family, tar/bsdtar, unzip,
  UnRAR) with an argument vector. No shell string is built. File names that start with `-` or `@` are
  passed so that a tool cannot read them as options or list files.
- **Entry paths.** Before extracting, TimberStat lists the archive and refuses it when an entry is
  absolute, has a drive prefix or climbs out with `..`. A listing too long to read whole is an error.
- **Links.** Extraction is refused when a link leads outside the destination, or when an entry would
  be written through a link. `unzip`, and 7-Zip for zip archives, do not list where links lead, so
  there the check is left to the tool.
- **Overwrite.** Extraction stops and asks when a file is already there. Files are replaced only when
  the user chooses that.
- **Size.** There is no limit on how much an archive may unpack to. Stop ends the running tool.
- **Handler discovery.** Detection runs candidate programs found on `PATH` with a version argument
  and treats a successful version probe as a valid handler.

### Updates

- The Windows app asks the GitHub API for the latest release, downloads over HTTPS from this
  repository's release assets only, and limits the size and time of each download.
- The installer must be named for the release's version and match `SHA256SUMS.txt`.
- `SHA256SUMS.txt` must carry a valid minisign signature from the update key built into the app
  (`crates/app/update-key.pub`). The private key is kept off GitHub, so taking over the repository is
  not enough to publish an update that these builds install.
- Version 0.4.2 and earlier have no key and check only the checksum, which comes from the same release.
- Portable copies and copies under Program Files do not update themselves.

### Builds

- Every release file has a GitHub build attestation that names the commit and workflow that built it.
  Check one with `gh attestation verify <file> --repo the-homestead/TimberStat`.
- Workflow actions are pinned to commit hashes. Only the job that publishes a release can write to the
  repository.
- The parsers for NTFS records, saved folder trees and archive listings are fuzzed (`fuzz/`,
  `.github/workflows/fuzz.yml`).

## Known limitations

- Builds are not code-signed, and the program's identity is not checked before it is started elevated.
  Anything that can replace the TimberStat program file can have its own code approved at the prompt.
- The helper runs only on Windows. Other platforms return no data for these calls.
- The setup program installs into the user's own profile, which that user's programs can write to. The
  MSI installs under Program Files, which they cannot, so it is the safer choice.
