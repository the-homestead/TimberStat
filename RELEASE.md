# Releasing TimberStat

Versions follow [Semantic Versioning](https://semver.org/) and are computed from
[Conventional Commits](https://www.conventionalcommits.org/) by git-cliff (`cliff.toml`):

| Commit type | Before 1.0.0 | From 1.0.0 |
|---|---|---|
| `fix:` | patch (0.1.0 → 0.1.1) | patch |
| `feat:` | minor (0.1.0 → 0.2.0) | minor |
| breaking (`feat!:` or `BREAKING CHANGE:`) | minor | major |

Other types (`docs`, `test`, `chore`, `ci`, `refactor`, `perf`) appear in the changelog;
`perf` and `refactor` do not bump the version on their own.

## Beta builds (automatic)

Every push to `main` runs `.github/workflows/beta.yml`. It runs CI first, and when CI passes
it builds the packages
and replaces the rolling **beta** pre-release on GitHub. File names carry the next
version plus `-beta.<run>` (for example `TimberStat-0.2.0-beta.14-windows-x64-setup.exe`).
Beta builds never create a version tag.

## Official releases (when you push a tag)

`.github/workflows/release.yml` runs when a tag like `v0.2.0` is pushed. It checks that the
tag matches the workspace version in `Cargo.toml`, runs CI, builds, and publishes a GitHub
release with notes from git-cliff and `SHA256SUMS.txt` (a draft once there is an update key, see
[Signing a release](#signing-a-release)). Nothing is published if CI or the
Windows build fails, for x64 or for Arm64. The Linux build is best effort: when it fails, the release ships
Windows files only.

Scripts cover the steps below. None of them pushes or publishes a release:

| Step | Windows | Linux |
|---|---|---|
| Install the tools, once | `scripts\windows\setup.bat release` | `scripts/linux/setup.sh release` |
| Check, bump the version, commit and tag | `scripts\windows\release.bat` | `scripts/linux/release.sh` |
| Sign the draft | `scripts\windows\sign-release.bat 0.5.0` | |
| Update winget (opens a public pull request) | `scripts\windows\winget-update.bat 0.5.0` | |

By hand, the one-time tool install is:

```sh
cargo install --locked cargo-release git-cliff
```

Cut a release from a clean `main`:

```sh
# Next version from the commits since the last tag, e.g. 0.2.0
next=$(git cliff --bumped-version | sed 's/^v//')
# Bumps Cargo.toml, regenerates CHANGELOG.md, commits "chore(release): v$next" and tags v$next
cargo release "$next" --execute
# Publishing starts here
git push origin main --follow-tags
```

### Signing a release

`crates/app/update-key.pub` is the public half of the update key. While it is empty, releases are
published at once and the app checks updates against `SHA256SUMS.txt` only. Once it holds a key,
the workflow leaves each release as a **draft**, and installed copies that contain the key refuse
an update that you have not signed. When the workflow has finished:

```powershell
./tools/sign-release.ps1 -Version 0.5.0 -Key "$HOME\timberstat-signing\update-key.key"
```

The script downloads the draft, checks every file against `SHA256SUMS.txt`, checks that GitHub
built them from the commit your local tag names, asks for the key's password, signs
`SHA256SUMS.txt`, and uploads `SHA256SUMS.txt.minisig`. Then publish the draft:

```sh
gh release edit v0.5.0 --draft=false --latest
```

Creating the key, once, with [minisign](https://jedisct1.github.io/minisign/)
(`winget install --id jedisct1.minisign -e`):

```powershell
New-Item -ItemType Directory -Force "$HOME\timberstat-signing"
minisign -G -E -p "$HOME\timberstat-signing\update-key.pub" -s "$HOME\timberstat-signing\update-key.key"
Copy-Item "$HOME\timberstat-signing\update-key.pub" crates/app/update-key.pub
```

Commit only the `.pub` file. Keep the `.key` file and its password off GitHub, with an offline
backup. Installed copies trust only the key they were built with, so after losing or changing it
users must install the next version by hand. Versions from before the key do not check signatures.

### winget

`packaging/winget` holds the manifests for the first submission to
[winget-pkgs](https://github.com/microsoft/winget-pkgs). Check and submit them with:

```powershell
winget validate --manifest packaging/winget
wingetcreate submit packaging/winget
```

Once the package is accepted, submit each later release after publishing it:

```powershell
wingetcreate update HomesteadSystems.TimberStat --version 0.7.0 --urls "https://github.com/the-homestead/TimberStat/releases/download/v0.7.0/TimberStat-0.7.0-windows-x64-setup.exe|x64" "https://github.com/the-homestead/TimberStat/releases/download/v0.7.0/TimberStat-0.7.0-windows-arm64-setup.exe|arm64" --submit
```

The `|x64` and `|arm64` endings matter: the NSIS setup program is itself 32-bit x86, whatever it
installs, so wingetcreate cannot tell the two apart.

The first release after 0.6.0 is the first whose setup knows `/CLIPATH`, which adds `timberstat-cli`
to PATH in a silent install. It is also the first with an Arm64 setup, and `wingetcreate update`
cannot add an installer. For that release, do not use `winget-update.bat`: run the command above
with only the x64 URL and without `--submit`, make these additions to the installer manifest it
writes (and to `packaging/winget`), then run `wingetcreate submit <folder>`. Check that later
updates keep them:

```yaml
InstallerSwitches:
  Custom: /CLIPATH
Installers:
- Architecture: x64
  # as wingetcreate wrote it
- Architecture: arm64
  InstallerUrl: https://github.com/the-homestead/TimberStat/releases/download/v<version>/TimberStat-<version>-windows-arm64-setup.exe
  InstallerSha256: <its line in SHA256SUMS.txt, upper case>
```

### Scoop

The [TimberStat-scoop](https://github.com/the-homestead/TimberStat-scoop) bucket holds the
Scoop manifest (`bucket/timberstat.json`), which installs the portable ZIP. There is no
per-release step: the bucket's Excavator workflow runs every 4 hours, checks the latest
published release with `bin/checkver.ps1`, updates the version, URL and hash with
`bin/checkhashes.ps1` (the hash comes from the release's `SHA256SUMS.txt`), and pushes the
manifest update to the bucket. The manifest's `autoupdate` also sets `bin`, so the first
release after 0.6.0 adds `timberstat-cli.exe` with no edit by hand. Its portable ZIP must
hold that file, or the install fails.

One more edit by hand in the bucket, so that `scoop uninstall` takes "Scan with TimberStat" off the
Explorer menu (updates keep it). Add this after the first release that knows the flag; an older
`timberstat.exe` would open its window instead and hold up the uninstall:

```json
"pre_uninstall": "if ($cmd -eq 'uninstall') { Start-Process \"$dir\\timberstat.exe\" -ArgumentList '--remove-explorer-menu' -Wait }"
```

Scoop runs the `pre_uninstall` of the manifest saved at install time, so copies installed before this
edit are not covered until their next update.

Arm64 needs one edit by hand in the bucket, after the first release with an Arm64 portable ZIP is
published (Excavator only updates architectures the manifest already has). Add `arm64` beside
`64bit` in both places, with the hash from the release's `SHA256SUMS.txt`:

```json
"architecture": {
    "arm64": {
        "url": "https://github.com/the-homestead/TimberStat/releases/download/v<version>/TimberStat-<version>-windows-arm64-portable.zip",
        "hash": "<sha256>"
    }
},
"autoupdate": {
    "architecture": {
        "arm64": {
            "url": "https://github.com/the-homestead/TimberStat/releases/download/v$version/TimberStat-$version-windows-arm64-portable.zip"
        }
    }
}
```

Draft releases are invisible to the check, because GitHub's latest-release API skips drafts,
so the signing flow above needs no extra step: the manifest updates once you publish the
draft.

To update the manifest right after publishing instead of waiting for the schedule, open the
bucket's **Actions → Excavator → Run workflow**. To check a manifest by hand from a bucket
checkout:

```powershell
.\bin\checkver.ps1 timberstat     # reports the latest version
.\bin\checkhashes.ps1 timberstat  # verifies the manifest hash against the download
```

### The first release (0.1.0)

The workspace is already at 0.1.0, so there is nothing to bump. Tag it directly:

```sh
git cliff --tag v0.1.0 --output CHANGELOG.md
git commit -am "chore(release): v0.1.0"
git tag -a v0.1.0 -m "TimberStat v0.1.0"
git push origin main --follow-tags
```

## Artifacts

| Platform | File | Notes |
|---|---|---|
| Windows x64 | `TimberStat-<version>-windows-x64-setup.exe` | NSIS, per-user install, no admin prompt, uninstaller, `timberstat-cli` with an option to add it to PATH |
| Windows x64 | `TimberStat-<version>-windows-x64.msi` | WiX, per-machine install (needs admin), `timberstat-cli` |
| Windows x64 | `TimberStat-<version>-windows-x64-portable.zip` | `timberstat.exe` + `timberstat-cli.exe`, no install |
| Windows Arm64 | `TimberStat-<version>-windows-arm64-setup.exe`, `.msi`, `-portable.zip` | as for x64. The MSI is built with WiX 3.14; the setup program is x86 and installs Arm64 programs |
| Linux x64 | `TimberStat-<version>-linux-x64.deb` | best effort |
| Linux x64 | `TimberStat-<version>-linux-x64.AppImage` | best effort |
| Linux x64 | `TimberStat-<version>-linux-x64-portable.tar.gz` | `timberstat` + `timberstat-cli`, best effort |
| All | `SHA256SUMS.txt` | checksums of every file above |
| All | `SHA256SUMS.txt.minisig` | signature of the checksums, once there is an update key |

Every file also has a GitHub build attestation, which proves the commit and workflow that built it:
`gh attestation verify <file> --repo the-homestead/TimberStat`.

Builds are **not code-signed**. On first run Windows SmartScreen shows "Windows protected your
PC"; choose **More info**, then **Run anyway**. Installed builds keep settings and logs in
`%APPDATA%\TimberStat` and `%LOCALAPPDATA%\TimberStat`. The portable ZIP and tarball ship an
empty `timberstat.portable` marker beside the exe; with it present, config, logs and Fast-scan
helper files go to `data\` beside `timberstat.exe` and nothing is written to the profile.
Delete the marker to return to profile storage.

## Packaging locally

```sh
cargo install --locked cargo-packager
cd crates/app
cargo packager --release -f nsis,wix     # Windows
cargo packager --release -f deb,appimage # Linux
```

For Windows on Arm, add the Rust target (`rustup target add aarch64-pc-windows-msvc`) and have the
MSVC Arm64 build tools and clang installed, then in PowerShell:

```powershell
$env:CARGO_BUILD_TARGET = 'aarch64-pc-windows-msvc'
cargo packager --release -f nsis --target $env:CARGO_BUILD_TARGET --out-dir ../../target/$env:CARGO_BUILD_TARGET/release
```

The Arm64 MSI also needs the WiX 3.14 tools copied to `%LOCALAPPDATA%\.cargo-packager\WixTools`,
as `.github/workflows/build.yml` does.

Output goes to `target/release`. Packaging settings are under
`[package.metadata.packager]` in `crates/app/Cargo.toml`. App icons are not set yet; add
them there (`icons = [...]`) once the logo exists.
