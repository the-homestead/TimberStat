//! Checksum manifests: reading and writing the formats other tools use, building
//! one for a folder, and verifying a folder against one.
//!
//! Formats read:
//! - GNU coreutils (`sha256sum`): `<hex>  <path>` or `<hex> *<path>`, with the
//!   leading-backslash escape for names holding `\` or a newline.
//! - BSD / `--tag`: `SHA256 (<path>) = <hex>`. One file may mix algorithms.
//! - SFV (CRC32): `<path> <HEX8>`, `;` comment lines.
//!
//! Lines starting with `#` are comments in every format.

use std::{
    fs,
    io::{self, Write as _},
    path::{Component, Path, PathBuf},
};

use crate::{
    algorithm::Algorithm,
    file::{Failure, Observer, hash_file, list_files},
};

/// Manifest text layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestFormat {
    /// `sha256sum` style. One algorithm per file.
    Gnu,
    /// `SHA256 (path) = hex` style. Algorithms may be mixed.
    Bsd,
    /// `path HEX8`. CRC32 only.
    Sfv,
}

impl ManifestFormat {
    /// The format other tools expect for a single-algorithm manifest.
    pub fn default_for(algorithm: Algorithm) -> Self {
        if algorithm == Algorithm::Crc32 {
            ManifestFormat::Sfv
        } else {
            ManifestFormat::Gnu
        }
    }
}

/// One `digest path` pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    /// Path as written in the manifest, `/`-separated, normally relative.
    pub path: String,
    pub algorithm: Algorithm,
    /// Lower-case hex.
    pub digest: String,
}

/// A parsed manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    pub entries: Vec<ManifestEntry>,
}

/// Why a manifest could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("line {line}: {message}")]
    Line { line: usize, message: String },
    #[error("the manifest has no checksum lines")]
    Empty,
    #[error("{format:?} manifests hold one algorithm; this one has several")]
    MixedAlgorithms { format: ManifestFormat },
    #[error("SFV manifests hold CRC32 only")]
    SfvNeedsCrc32,
    #[error("{path} already exists")]
    Exists { path: PathBuf },
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

impl Manifest {
    /// Reads a manifest file. The extension (`.sha256`, `.md5`, `.sfv`...) decides
    /// the algorithm of GNU-style lines; without a known extension the digest
    /// length decides, and 64 hex digits mean SHA-256.
    pub fn read(path: &Path) -> Result<Manifest, ManifestError> {
        let text = fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let hint = path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(Algorithm::from_extension);
        Manifest::parse(&text, hint)
    }

    /// Parses manifest text. `hint` is the algorithm for untagged lines.
    pub fn parse(text: &str, hint: Option<Algorithm>) -> Result<Manifest, ManifestError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut entries = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let number = index + 1;
            let entry = parse_bsd(line)
                .or_else(|| parse_gnu(line, hint))
                .or_else(|| parse_sfv(line, hint))
                .ok_or_else(|| ManifestError::Line {
                    line: number,
                    message: "not a checksum line".into(),
                })?;
            let entry = entry.map_err(|message| ManifestError::Line {
                line: number,
                message,
            })?;
            entries.push(entry);
        }
        if entries.is_empty() {
            return Err(ManifestError::Empty);
        }
        Ok(Manifest { entries })
    }

    /// The single algorithm of this manifest, or `None` when mixed or empty.
    pub fn algorithm(&self) -> Option<Algorithm> {
        let first = self.entries.first()?.algorithm;
        self.entries
            .iter()
            .all(|e| e.algorithm == first)
            .then_some(first)
    }

    /// Renders the manifest text in `format`.
    pub fn render(&self, format: ManifestFormat) -> Result<String, ManifestError> {
        if matches!(format, ManifestFormat::Gnu | ManifestFormat::Sfv)
            && self.algorithm().is_none()
            && !self.entries.is_empty()
        {
            return Err(ManifestError::MixedAlgorithms { format });
        }
        if format == ManifestFormat::Sfv
            && self.entries.iter().any(|e| e.algorithm != Algorithm::Crc32)
        {
            return Err(ManifestError::SfvNeedsCrc32);
        }
        let mut out = String::new();
        if format == ManifestFormat::Sfv {
            out.push_str("; Generated by TimberStat\n");
        }
        for entry in &self.entries {
            match format {
                ManifestFormat::Gnu => {
                    if entry.path.contains(['\\', '\n', '\r']) {
                        out.push('\\');
                        out.push_str(&entry.digest);
                        out.push_str("  ");
                        out.push_str(&escape(&entry.path));
                    } else {
                        out.push_str(&entry.digest);
                        out.push_str("  ");
                        out.push_str(&entry.path);
                    }
                }
                ManifestFormat::Bsd => {
                    out.push_str(entry.algorithm.bsd_tag());
                    out.push_str(" (");
                    out.push_str(&entry.path);
                    out.push_str(") = ");
                    out.push_str(&entry.digest);
                }
                ManifestFormat::Sfv => {
                    out.push_str(&entry.path);
                    out.push(' ');
                    out.push_str(&entry.digest.to_ascii_uppercase());
                }
            }
            out.push('\n');
        }
        Ok(out)
    }

    /// Writes the manifest through a temporary file and a rename, so a failed
    /// write never leaves a half-written manifest behind.
    pub fn write(
        &self,
        path: &Path,
        format: ManifestFormat,
        overwrite: bool,
    ) -> Result<(), ManifestError> {
        let text = self.render(format)?;
        if !overwrite && path.exists() {
            return Err(ManifestError::Exists {
                path: path.to_path_buf(),
            });
        }
        let io_error = |source| ManifestError::Io {
            path: path.to_path_buf(),
            source,
        };
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile_in(parent).map_err(io_error)?;
        temp.1.write_all(text.as_bytes()).map_err(io_error)?;
        temp.1.sync_all().map_err(io_error)?;
        drop(temp.1);
        fs::rename(&temp.0, path).map_err(|source| {
            let _ = fs::remove_file(&temp.0);
            io_error(source)
        })
    }
}

fn tempfile_in(dir: &Path) -> io::Result<(PathBuf, fs::File)> {
    for attempt in 0..100_u32 {
        let path = dir.join(format!(
            ".timberstat-manifest-{}-{attempt}.tmp",
            std::process::id()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other(
        "could not create a temporary manifest file",
    ))
}

type Parsed = Option<Result<ManifestEntry, String>>;

fn parse_bsd(line: &str) -> Parsed {
    let (tag, rest) = line.split_once(" (")?;
    let algorithm = Algorithm::from_bsd_tag(tag.trim())?;
    let (path, digest) = rest.rsplit_once(") = ")?;
    Some(checked(path.to_owned(), algorithm, digest))
}

fn parse_gnu(line: &str, hint: Option<Algorithm>) -> Parsed {
    let (escaped, line) = match line.strip_prefix('\\') {
        Some(rest) => (true, rest),
        None => (false, line),
    };
    let (digest, rest) = line.split_once(' ')?;
    if !is_hex(digest) {
        return None;
    }
    // "  path" (text mode) or " *path" (binary mode).
    let path = rest.strip_prefix(' ').or_else(|| rest.strip_prefix('*'))?;
    let algorithm = match hint {
        Some(algorithm) => algorithm,
        None => match Algorithm::from_hex_len(digest.len()) {
            Some(algorithm) => algorithm,
            None => {
                return Some(Err(format!(
                    "{}-digit digest matches no algorithm",
                    digest.len()
                )));
            }
        },
    };
    let path = if escaped {
        unescape(path)
    } else {
        path.to_owned()
    };
    Some(checked(path, algorithm, digest))
}

fn parse_sfv(line: &str, hint: Option<Algorithm>) -> Parsed {
    if hint.is_some_and(|h| h != Algorithm::Crc32) {
        return None;
    }
    let (path, digest) = line.rsplit_once(' ')?;
    if digest.len() != 8 || !is_hex(digest) {
        return None;
    }
    Some(checked(
        path.trim_end().to_owned(),
        Algorithm::Crc32,
        digest,
    ))
}

fn checked(path: String, algorithm: Algorithm, digest: &str) -> Result<ManifestEntry, String> {
    let digest = digest.trim();
    if !is_hex(digest) || digest.len() != algorithm.hex_len() {
        return Err(format!(
            "{} needs {} hex digits, found '{digest}'",
            algorithm.label(),
            algorithm.hex_len()
        ));
    }
    if path.is_empty() {
        return Err("missing file name".into());
    }
    Ok(ManifestEntry {
        path,
        algorithm,
        digest: digest.to_ascii_lowercase(),
    })
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn escape(path: &str) -> String {
    path.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A manifest built for a folder, with the files that could not be read.
#[derive(Debug, Default)]
pub struct BuiltManifest {
    pub manifest: Manifest,
    pub failures: Vec<Failure>,
    pub bytes: u64,
    pub cancelled: bool,
}

/// Hashes every regular file under `root` and returns a manifest of paths
/// relative to `root`. `skip` names files to leave out (the manifest itself).
pub fn build_manifest(
    root: &Path,
    algorithm: Algorithm,
    skip: Option<&Path>,
    observer: &dyn Observer,
) -> BuiltManifest {
    let (files, failures) = list_files(root);
    let mut built = BuiltManifest {
        failures,
        ..BuiltManifest::default()
    };
    let skip = skip.and_then(|p| fs::canonicalize(p).ok());
    for file in files {
        if skip.is_some() && fs::canonicalize(&file.path).ok().as_deref() == skip.as_deref() {
            continue;
        }
        match hash_file(&file.path, &[algorithm], observer) {
            Ok(Some((bytes, mut digests))) => {
                built.bytes += bytes;
                built.manifest.entries.push(ManifestEntry {
                    path: file.relative,
                    algorithm,
                    digest: digests.remove(0).hex,
                });
            }
            Ok(None) => {
                built.cancelled = true;
                return built;
            }
            Err(error) => built.failures.push(Failure {
                path: file.path,
                message: error.to_string(),
            }),
        }
    }
    built
}

/// Outcome for one manifest line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyStatus {
    Ok,
    Mismatch {
        actual: String,
    },
    Missing,
    Unreadable(String),
    /// Absolute paths and paths that climb out with `..` are not followed.
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyEntry {
    pub entry: ManifestEntry,
    pub status: VerifyStatus,
}

#[derive(Debug, Default)]
pub struct VerifyReport {
    pub entries: Vec<VerifyEntry>,
    pub cancelled: bool,
}

impl VerifyReport {
    pub fn count(&self, pick: impl Fn(&VerifyStatus) -> bool) -> usize {
        self.entries.iter().filter(|e| pick(&e.status)).count()
    }

    /// True when the run finished and every line matched.
    pub fn all_ok(&self) -> bool {
        !self.cancelled && self.entries.iter().all(|e| e.status == VerifyStatus::Ok)
    }
}

/// Checks every manifest line against the files under `base` (normally the
/// manifest's own folder). A cancelled run keeps the lines checked so far and
/// sets `cancelled`, so it is never shown as a full pass.
pub fn verify_manifest(manifest: &Manifest, base: &Path, observer: &dyn Observer) -> VerifyReport {
    let mut report = VerifyReport::default();
    for entry in &manifest.entries {
        if observer.is_cancelled() {
            report.cancelled = true;
            return report;
        }
        let status = match resolve(base, &entry.path) {
            None => VerifyStatus::Rejected,
            Some(path) => match hash_file(&path, &[entry.algorithm], observer) {
                Ok(Some((_, digests))) if digests[0].hex == entry.digest => VerifyStatus::Ok,
                Ok(Some((_, mut digests))) => VerifyStatus::Mismatch {
                    actual: digests.remove(0).hex,
                },
                Ok(None) => {
                    report.cancelled = true;
                    return report;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => VerifyStatus::Missing,
                Err(error) => VerifyStatus::Unreadable(error.to_string()),
            },
        };
        report.entries.push(VerifyEntry {
            entry: entry.clone(),
            status,
        });
    }
    report
}

/// Joins a manifest path onto `base`, refusing absolute paths and `..`.
fn resolve(base: &Path, manifest_path: &str) -> Option<PathBuf> {
    let normalized = manifest_path.replace('\\', "/");
    let relative = Path::new(&normalized);
    let mut out = base.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algorithm::hash_bytes;

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn reads_gnu_text_and_binary_lines() {
        let text = format!("{ABC_SHA256}  a.txt\n{ABC_SHA256} *dir/b.bin\n# note\n\n");
        let manifest = Manifest::parse(&text, None).unwrap();
        assert_eq!(manifest.entries.len(), 2);
        assert_eq!(manifest.entries[1].path, "dir/b.bin");
        assert_eq!(manifest.algorithm(), Some(Algorithm::Sha256));
    }

    #[test]
    fn extension_hint_tells_blake3_from_sha256() {
        let text = format!("{ABC_SHA256}  a.txt\n");
        let manifest = Manifest::parse(&text, Some(Algorithm::Blake3)).unwrap();
        assert_eq!(manifest.algorithm(), Some(Algorithm::Blake3));
    }

    #[test]
    fn reads_bsd_lines_with_mixed_algorithms_and_parens_in_names() {
        let md5 = hash_bytes(Algorithm::Md5, b"abc");
        let text = format!("SHA256 (odd (name).txt) = {ABC_SHA256}\nMD5 (x) = {md5}\n");
        let manifest = Manifest::parse(&text, None).unwrap();
        assert_eq!(manifest.entries[0].path, "odd (name).txt");
        assert_eq!(manifest.entries[1].algorithm, Algorithm::Md5);
        assert_eq!(manifest.algorithm(), None);
        assert!(manifest.render(ManifestFormat::Gnu).is_err());
        let again = Manifest::parse(&manifest.render(ManifestFormat::Bsd).unwrap(), None).unwrap();
        assert_eq!(again, manifest);
    }

    #[test]
    fn reads_and_writes_sfv() {
        let text = "; comment\nmy file.txt 352441C2\n";
        let manifest = Manifest::parse(text, Some(Algorithm::Crc32)).unwrap();
        assert_eq!(manifest.entries[0].path, "my file.txt");
        assert_eq!(manifest.entries[0].digest, "352441c2");
        let rendered = manifest.render(ManifestFormat::Sfv).unwrap();
        assert!(rendered.ends_with("my file.txt 352441C2\n"));
    }

    #[test]
    fn escaped_names_round_trip() {
        let manifest = Manifest {
            entries: vec![ManifestEntry {
                path: "back\\slash\nnewline".into(),
                algorithm: Algorithm::Sha256,
                digest: ABC_SHA256.into(),
            }],
        };
        let text = manifest.render(ManifestFormat::Gnu).unwrap();
        assert!(text.starts_with('\\'));
        assert_eq!(text.lines().count(), 1);
        assert_eq!(Manifest::parse(&text, None).unwrap(), manifest);
    }

    #[test]
    fn bad_lines_name_their_line_number() {
        let error = Manifest::parse(&format!("{ABC_SHA256}  ok\nnonsense\n"), None).unwrap_err();
        assert!(
            matches!(error, ManifestError::Line { line: 2, .. }),
            "{error}"
        );
        let error = Manifest::parse("abc123  short.txt\n", Some(Algorithm::Md5)).unwrap_err();
        assert!(error.to_string().contains("32 hex digits"), "{error}");
        assert!(matches!(
            Manifest::parse("# only\n", None),
            Err(ManifestError::Empty)
        ));
    }

    #[test]
    fn build_then_verify_reports_each_outcome() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("keep.txt"), b"abc").unwrap();
        fs::write(root.join("sub/change.txt"), b"before").unwrap();
        fs::write(root.join("sub/gone.txt"), b"bye").unwrap();
        let manifest_path = root.join("all.sha256");

        let built = build_manifest(root, Algorithm::Sha256, Some(&manifest_path), &());
        assert!(built.failures.is_empty() && !built.cancelled);
        assert_eq!(built.manifest.entries.len(), 3);
        built
            .manifest
            .write(&manifest_path, ManifestFormat::Gnu, false)
            .unwrap();
        assert!(matches!(
            built
                .manifest
                .write(&manifest_path, ManifestFormat::Gnu, false),
            Err(ManifestError::Exists { .. })
        ));

        // Rebuilding skips the manifest file itself.
        let again = build_manifest(root, Algorithm::Sha256, Some(&manifest_path), &());
        assert_eq!(again.manifest.entries.len(), 3);

        fs::write(root.join("sub/change.txt"), b"after").unwrap();
        fs::remove_file(root.join("sub/gone.txt")).unwrap();
        let mut manifest = Manifest::read(&manifest_path).unwrap();
        manifest.entries.push(ManifestEntry {
            path: "../escape.txt".into(),
            algorithm: Algorithm::Sha256,
            digest: ABC_SHA256.into(),
        });
        let report = verify_manifest(&manifest, root, &());
        let status = |name: &str| {
            report
                .entries
                .iter()
                .find(|e| e.entry.path == name)
                .map(|e| e.status.clone())
                .unwrap()
        };
        assert_eq!(status("keep.txt"), VerifyStatus::Ok);
        assert!(matches!(
            status("sub/change.txt"),
            VerifyStatus::Mismatch { .. }
        ));
        assert_eq!(status("sub/gone.txt"), VerifyStatus::Missing);
        assert_eq!(status("../escape.txt"), VerifyStatus::Rejected);
        assert!(!report.all_ok());
    }

    #[test]
    fn resolve_refuses_absolute_and_parent_paths() {
        let base = Path::new("base");
        assert!(resolve(base, "/etc/passwd").is_none());
        assert!(resolve(base, "a/../../b").is_none());
        assert!(resolve(base, "C:/Windows/win.ini").is_none() || cfg!(not(windows)));
        assert_eq!(resolve(base, "./a\\b"), Some(base.join("a").join("b")));
    }
}
