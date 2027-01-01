//! Finds and installs a newer stable TimberStat from GitHub Releases.
//!
//! The flow is: ask the latest release for its version and assets, download the Windows
//! installer and `SHA256SUMS.txt`, check the installer's hash, then run it silently and start
//! the new build. Only downloads from this repository's release assets are accepted.
//!
//! The installer is the per-user one, so only a copy it installed can be replaced this way; see
//! [`can_self_update`].
//!
//! `SHA256SUMS.txt` comes from the same release as the installer, so on its own it only catches a
//! damaged download. Once `update-key.pub` holds a key, the file must also carry a signature made
//! with the private half, which is kept off GitHub: someone who takes over the repository still
//! cannot publish an update this app installs. RELEASE.md describes the key.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const LATEST_URL: &str = "https://api.github.com/repos/the-homestead/TimberStat/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/the-homestead/TimberStat/releases/download/";
/// The installer for this build's architecture: one for the other is never taken.
const SETUP_SUFFIX: &str = if cfg!(target_arch = "aarch64") {
    "-windows-arm64-setup.exe"
} else {
    "-windows-x64-setup.exe"
};
const SUMS_NAME: &str = "SHA256SUMS.txt";
const SIGNATURE_NAME: &str = "SHA256SUMS.txt.minisig";
/// The public half of the update key, as minisign writes it. Empty until the project has a key.
const UPDATE_KEY: &str = include_str!("../update-key.pub");
const USER_AGENT: &str = "TimberStat-updater";
/// The page a copy that cannot update itself sends the user to.
pub const RELEASES_PAGE: &str = "https://github.com/the-homestead/TimberStat/releases/latest";

/// Largest `SHA256SUMS.txt` and installer accepted, and how long each request may take in all.
const MAX_SUMS_BYTES: u64 = 1024 * 1024;
const MAX_SETUP_BYTES: u64 = 512 * 1024 * 1024;
const SHORT_REQUEST: Duration = Duration::from_secs(60);
const SETUP_REQUEST: Duration = Duration::from_secs(30 * 60);

/// A newer release the running build can install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    pub setup_name: String,
    pub setup_url: String,
    pub sums_url: String,
    /// Where the signature of `SHA256SUMS.txt` is, when the release has one.
    pub signature_url: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// True when the per-user installer can replace this copy. A portable copy would gain a second,
/// separate install, and so would one installed for all users under Program Files.
pub fn can_self_update() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let program_files: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    cfg!(windows)
        && timberstat_core::paths::portable_root().is_none()
        && !installed_for_all(&exe, &program_files)
}

/// True when `exe` lies in one of the Program Files folders.
fn installed_for_all(exe: &Path, program_files: &[PathBuf]) -> bool {
    let fold = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let exe = fold(exe);
    program_files
        .iter()
        .filter(|root| !root.as_os_str().is_empty())
        .any(|root| exe.starts_with(fold(root)))
}

/// Reads the latest-release JSON and returns the update it offers over `current`, if any.
/// Pre-releases and drafts never count.
pub fn offered_update(json: &str, current: &Version) -> Result<Option<Update>, String> {
    offered_update_for(json, current, SETUP_SUFFIX)
}

/// [`offered_update`] for the installer whose name ends in `suffix`.
fn offered_update_for(
    json: &str,
    current: &Version,
    suffix: &str,
) -> Result<Option<Update>, String> {
    let release: Release = serde_json::from_str(json).map_err(|error| error.to_string())?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version = Version::parse(release.tag_name.trim_start_matches('v'))
        .map_err(|error| format!("release tag {}: {error}", release.tag_name))?;
    if version <= *current {
        return Ok(None);
    }
    let asset = |name: &str| release.assets.iter().find(|asset| asset.name == name);
    // The signed file names the installer, so a name that must hold the version also stops an
    // old signed release from being published again as a new one.
    let setup_name = format!("TimberStat-{version}{suffix}");
    let setup = asset(&setup_name).ok_or_else(|| format!("the release has no {setup_name}"))?;
    let sums = asset(SUMS_NAME).ok_or_else(|| format!("the release has no {SUMS_NAME}"))?;
    let signature = asset(SIGNATURE_NAME);
    for asset in [Some(setup), Some(sums), signature].into_iter().flatten() {
        let url = &asset.browser_download_url;
        if !url.starts_with(DOWNLOAD_PREFIX) {
            return Err(format!(
                "refusing a download from outside the repository: {url}"
            ));
        }
    }
    Ok(Some(Update {
        version,
        setup_name,
        setup_url: setup.browser_download_url.clone(),
        sums_url: sums.browser_download_url.clone(),
        signature_url: signature.map(|asset| asset.browser_download_url.clone()),
    }))
}

/// The SHA-256 the sums file lists for `file`, lower-case hex.
pub fn expected_hash(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        let well_formed = hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
        (name == file && well_formed).then(|| hash.to_ascii_lowercase())
    })
}

/// Checks that `signature` is the owner of `key`'s signature of `sums`. An empty `key` means the
/// project has none yet, and every release passes.
fn verify_signature(key: &str, sums: &[u8], signature: Option<&str>) -> Result<(), String> {
    if key.trim().is_empty() {
        return Ok(());
    }
    let signature = signature
        .ok_or_else(|| "the release is not signed, so it was not installed".to_string())?;
    let key = PublicKey::decode(key).map_err(|error| format!("the update key: {error}"))?;
    Signature::decode(signature)
        .and_then(|signature| key.verify(sums, &signature, false))
        .map_err(|error| format!("the release's signature is not valid: {error}"))
}

/// SHA-256 of `bytes` as lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Asks GitHub whether a newer stable release exists. Blocking: call it on a worker thread.
pub fn check_latest(current: &Version) -> Result<Option<Update>, String> {
    let json = agent(SHORT_REQUEST)
        .get(LATEST_URL)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| error.to_string())?
        .into_string()
        .map_err(|error| error.to_string())?;
    offered_update(&json, current)
}

/// An HTTPS-only client whose requests end after `limit`, reading the body included.
fn agent(limit: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .https_only(true)
        .timeout(limit)
        .user_agent(USER_AGENT)
        .build()
}

fn download(url: &str, max_bytes: u64, limit: Duration) -> Result<Vec<u8>, String> {
    let response = agent(limit)
        .get(url)
        .call()
        .map_err(|error| error.to_string())?;
    read_limited(response.into_reader(), max_bytes)
}

/// Reads to the end, or fails once more than `max_bytes` have arrived.
fn read_limited(reader: impl Read, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("the download is larger than {max_bytes} bytes"));
    }
    Ok(bytes)
}

/// Downloads the installer, checks it against the signed `SHA256SUMS.txt` from the same release,
/// and writes it to a new temp folder of its own. A mismatch deletes nothing and installs nothing.
pub fn fetch_verified(update: &Update) -> Result<PathBuf, String> {
    let text = |url: &str| {
        String::from_utf8(download(url, MAX_SUMS_BYTES, SHORT_REQUEST)?)
            .map_err(|error| error.to_string())
    };
    let sums = text(&update.sums_url)?;
    let signature = update.signature_url.as_deref().map(text).transpose()?;
    verify_signature(UPDATE_KEY, sums.as_bytes(), signature.as_deref())?;
    let expected = expected_hash(&sums, &update.setup_name)
        .ok_or_else(|| "SHA256SUMS.txt has no entry for the installer".to_string())?;
    let bytes = download(&update.setup_url, MAX_SETUP_BYTES, SETUP_REQUEST)?;
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(format!(
            "the download failed its checksum (expected {expected}, got {actual})"
        ));
    }
    let dir = tempfile::Builder::new()
        .prefix("TimberStat-update-")
        .tempdir()
        .map_err(|error| error.to_string())?;
    let path = dir.path().join(&update.setup_name);
    std::fs::write(&path, &bytes).map_err(|error| error.to_string())?;
    // Kept for the installer to run; `install_and_restart` removes it afterwards.
    let _ = dir.keep();
    Ok(path)
}

/// Quotes a path for PowerShell as a single-quoted literal.
#[cfg(windows)]
fn ps_quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

/// Starts a hidden PowerShell that waits for this process to exit, runs the installer
/// silently (the NSIS installer is per-user, so no administrator prompt), and starts the
/// installed program, then deletes the installer. The caller must quit right after this returns.
#[cfg(windows)]
pub fn install_and_restart(setup: &Path, exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "Wait-Process -Id {} -ErrorAction SilentlyContinue; \
         Start-Process -FilePath {} -ArgumentList '/S' -Wait; \
         Start-Process -FilePath {}; \
         Remove-Item -LiteralPath {} -Force; Remove-Item -LiteralPath {} -Force",
        std::process::id(),
        ps_quote(setup),
        ps_quote(exe),
        ps_quote(setup),
        ps_quote(setup.parent().ok_or("the installer has no folder")?),
    );
    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Installing is only supported on Windows.
#[cfg(not(windows))]
pub fn install_and_restart(_setup: &Path, _exe: &Path) -> Result<(), String> {
    Err("automatic updates install on Windows only".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"{
        "tag_name": "v0.4.0",
        "draft": false,
        "prerelease": false,
        "assets": [
            {"name": "SHA256SUMS.txt",
             "browser_download_url": "https://github.com/the-homestead/TimberStat/releases/download/v0.4.0/SHA256SUMS.txt"},
            {"name": "TimberStat-0.4.0-windows-x64-setup.exe",
             "browser_download_url": "https://github.com/the-homestead/TimberStat/releases/download/v0.4.0/TimberStat-0.4.0-windows-x64-setup.exe"},
            {"name": "TimberStat-0.4.0-windows-arm64-setup.exe",
             "browser_download_url": "https://github.com/the-homestead/TimberStat/releases/download/v0.4.0/TimberStat-0.4.0-windows-arm64-setup.exe"}
        ]
    }"#;

    fn current(text: &str) -> Version {
        Version::parse(text).expect("valid version")
    }

    #[test]
    fn a_newer_stable_release_is_offered_with_its_installer() {
        let update = offered_update(RELEASE, &current("0.3.0"))
            .unwrap()
            .expect("an update");
        assert_eq!(update.version, current("0.4.0"));
        assert_eq!(update.setup_name, format!("TimberStat-0.4.0{SETUP_SUFFIX}"));
    }

    #[test]
    fn each_architecture_is_offered_its_own_installer_only() {
        for suffix in ["-windows-x64-setup.exe", "-windows-arm64-setup.exe"] {
            let update = offered_update_for(RELEASE, &current("0.3.0"), suffix)
                .unwrap()
                .expect("an update");
            assert_eq!(update.setup_name, format!("TimberStat-0.4.0{suffix}"));
            assert!(update.setup_url.ends_with(&update.setup_name));
        }
        // A release with only an x64 installer has nothing for an Arm64 build.
        let x64_only = RELEASE.replace("arm64-setup", "other-setup");
        assert!(
            offered_update_for(&x64_only, &current("0.3.0"), "-windows-arm64-setup.exe").is_err()
        );
    }

    #[test]
    fn the_same_or_an_older_release_is_not_offered() {
        assert!(
            offered_update(RELEASE, &current("0.4.0"))
                .unwrap()
                .is_none()
        );
        assert!(
            offered_update(RELEASE, &current("0.5.0"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn drafts_and_pre_releases_are_ignored() {
        let pre = RELEASE.replace("\"prerelease\": false", "\"prerelease\": true");
        assert!(offered_update(&pre, &current("0.3.0")).unwrap().is_none());
        let draft = RELEASE.replace("\"draft\": false", "\"draft\": true");
        assert!(offered_update(&draft, &current("0.3.0")).unwrap().is_none());
    }

    #[test]
    fn a_download_from_another_host_is_refused() {
        let foreign = RELEASE.replace(
            "https://github.com/the-homestead/TimberStat/releases/download/v0.4.0/TimberStat",
            "https://example.com/TimberStat",
        );
        assert!(offered_update(&foreign, &current("0.3.0")).is_err());
    }

    #[test]
    fn an_installer_name_with_a_path_in_it_is_refused() {
        let odd = RELEASE.replace(
            r#""name": "TimberStat-0.4.0"#,
            r#""name": "..\\\\TimberStat-0.4.0"#,
        );
        assert!(offered_update(&odd, &current("0.3.0")).is_err());
    }

    #[test]
    fn an_installer_named_for_another_version_is_refused() {
        let replayed = RELEASE.replace("\"tag_name\": \"v0.4.0\"", "\"tag_name\": \"v9.0.0\"");
        assert!(offered_update(&replayed, &current("0.3.0")).is_err());
    }

    #[test]
    fn the_signature_is_found_and_must_come_from_the_repository() {
        let with = |host: &str| {
            RELEASE.replacen(
                "\"assets\": [",
                &format!(
                    r#""assets": [{{"name": "{SIGNATURE_NAME}",
                        "browser_download_url": "{host}v0.4.0/{SIGNATURE_NAME}"}},"#
                ),
                1,
            )
        };
        let update = offered_update(&with(DOWNLOAD_PREFIX), &current("0.3.0"))
            .unwrap()
            .expect("an update");
        assert_eq!(
            update.signature_url,
            Some(format!("{DOWNLOAD_PREFIX}v0.4.0/{SIGNATURE_NAME}"))
        );
        assert!(offered_update(&with("https://example.com/"), &current("0.3.0")).is_err());
    }

    // Made once with a throwaway key whose private half was never kept.
    const TEST_KEY: &str = "untrusted comment: minisign public key: B827E475F094A6DC
RWTcppTwdeQnuIVXzKVbvRuUa2jMzl0XNpD0Fge94m64JB7L86wp7J2C
";
    const TEST_SIGNATURE: &str = "untrusted comment: test signature
RUTcppTwdeQnuNzeWEY6P5QLDcd2eGZA+ZwGUTIL9AM5ZQZu77U4UwjMUWaVmaFE6saI8UESn6QUOyQ1tHRNUrUbFUgLaS6fdAQ=
trusted comment: TimberStat test
sngthILUtE8gQvfM/VHwPYTyia4fzHOMqtzb16h5lU7/LMq5GclHSfo6aSNr2utt9e/AtbCXMLKJQNiaTwPZDQ==
";
    /// The key in minisign's own documentation.
    const OTHER_KEY: &str = "untrusted comment: another key
RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3
";

    fn signed_sums() -> String {
        format!(
            "{}  TimberStat-0.4.0-windows-x64-setup.exe\n",
            "a".repeat(64)
        )
    }

    #[test]
    fn only_the_key_owners_signature_of_these_sums_is_accepted() {
        let sums = signed_sums();
        let check = |key, sums: &str, signature| verify_signature(key, sums.as_bytes(), signature);
        assert_eq!(check(TEST_KEY, &sums, Some(TEST_SIGNATURE)), Ok(()));
        let changed = sums.replacen('a', "b", 1);
        assert!(check(TEST_KEY, &changed, Some(TEST_SIGNATURE)).is_err());
        assert!(check(OTHER_KEY, &sums, Some(TEST_SIGNATURE)).is_err());
        assert!(check(TEST_KEY, &sums, None).is_err());
        assert!(check(TEST_KEY, &sums, Some("")).is_err());
        assert!(check("not a key", &sums, Some(TEST_SIGNATURE)).is_err());
    }

    #[test]
    fn releases_pass_unsigned_only_while_there_is_no_key() {
        assert_eq!(verify_signature("", b"sums", None), Ok(()));
        assert_eq!(verify_signature("\r\n", b"sums", None), Ok(()));
    }

    /// A key file this build cannot read would block every later update.
    #[test]
    fn the_built_in_key_is_absent_or_readable() {
        assert!(UPDATE_KEY.trim().is_empty() || PublicKey::decode(UPDATE_KEY).is_ok());
    }

    #[test]
    fn an_oversized_download_is_refused() {
        assert_eq!(read_limited(&b"abcd"[..], 4).unwrap(), b"abcd");
        assert!(read_limited(&b"abcde"[..], 4).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_copy_under_program_files_was_installed_for_all_users() {
        let roots = [PathBuf::from(r"C:\Program Files")];
        assert!(installed_for_all(
            Path::new(r"c:\program files\TimberStat\timberstat.exe"),
            &roots
        ));
        assert!(!installed_for_all(
            Path::new(r"C:\Users\me\AppData\Local\TimberStat\timberstat.exe"),
            &roots
        ));
    }

    #[test]
    fn the_hash_is_read_for_the_named_file_only() {
        let hash = "a".repeat(64);
        let sums = format!(
            "{hash}  other.exe\n{}  TimberStat-setup.exe\n",
            "B".repeat(64)
        );
        assert_eq!(
            expected_hash(&sums, "TimberStat-setup.exe"),
            Some("b".repeat(64))
        );
        assert_eq!(expected_hash(&sums, "missing.exe"), None);
    }

    #[test]
    fn a_malformed_hash_line_is_not_trusted() {
        assert_eq!(
            expected_hash("zz  TimberStat-setup.exe", "TimberStat-setup.exe"),
            None
        );
    }

    /// Hits GitHub: finds the published release from an older build and checks the installer
    /// against the release's own SHA256SUMS.txt. Run with `cargo test -- --ignored`.
    #[test]
    #[ignore = "needs network access to GitHub"]
    fn live_release_is_found_and_its_installer_verifies() {
        let update = check_latest(&current("0.2.0"))
            .expect("check the latest release")
            .expect("a release newer than 0.2.0");
        assert!(update.version >= current("0.3.0"));
        let path = fetch_verified(&update).expect("the installer downloads and verifies");
        assert!(path.exists());
    }

    #[test]
    fn sha256_matches_the_known_value_for_abc() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
