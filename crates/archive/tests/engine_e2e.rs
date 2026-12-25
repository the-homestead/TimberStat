//! End-to-end tests against the handlers installed on this host. A test whose
//! handler is missing prints a note and returns, so the suite stays green on
//! machines without that program; the note makes the skip visible.

use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use timberstat_archive::handler::HandlerFamily;
use timberstat_archive::{ArchiveError, ArchiveFormat, ArchiveManager, ExtractOptions};

/// Scratch folder, deleted when the guard drops (even when a test fails).
struct Scratch(tempfile::TempDir);

impl Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        self.0.path()
    }
}

fn scratch(name: &str) -> Scratch {
    Scratch(
        tempfile::Builder::new()
            .prefix(name)
            .tempdir()
            .expect("tempdir"),
    )
}

fn manager() -> ArchiveManager {
    ArchiveManager::new()
}

/// Program path for `family` when it is usable, else prints a skip note.
fn program_for(manager: &ArchiveManager, family: HandlerFamily) -> Option<PathBuf> {
    let found = manager
        .catalog()
        .usable()
        .find(|handler| handler.family == family)
        .map(|handler| handler.program.clone());
    if found.is_none() {
        eprintln!("skipped: {} is not installed", family.label());
    }
    found
}

fn write(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).expect("write fixture");
}

/// True when a file called `name` exists below `dir`. Tar stores absolute
/// source paths, so extracted files sit under nested folders.
fn exists_below(dir: &Path, name: &str) -> bool {
    read_below(dir, name).is_some()
}

/// Contents of the first file called `name` below `dir`.
fn read_below(dir: &Path, name: &str) -> Option<Vec<u8>> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(bytes) = read_below(&path, name) {
                return Some(bytes);
            }
        } else if path.file_name().is_some_and(|file| file == name) {
            return fs::read(&path).ok();
        }
    }
    None
}

/// Builds `out.tar.gz` holding `b.txt` and `my file.txt` with the tar handler.
fn make_tar_gz(manager: &ArchiveManager, dir: &Path) -> PathBuf {
    let b = dir.join("b.txt");
    let spaced = dir.join("my file.txt");
    write(&b, b"xx");
    write(&spaced, b"hello\n");
    let archive = dir.join("out.tar.gz");
    manager
        .create(&archive, &[b, spaced])
        .expect("create tar.gz");
    archive
}

#[test]
fn tar_gz_round_trip_keeps_spaced_names_and_sizes() {
    let manager = manager();
    if program_for(&manager, HandlerFamily::Tar).is_none() {
        return;
    }
    let dir = scratch("archive-roundtrip");
    let archive = make_tar_gz(&manager, &dir);
    let listing = manager.list(&archive).expect("list");
    let spaced = listing
        .entries
        .iter()
        .find(|entry| entry.path.replace('\\', "/").ends_with("my file.txt"))
        .unwrap_or_else(|| panic!("spaced name missing: {:?}", listing.entries));
    assert_eq!(spaced.size, Some(6));
    assert!(listing.total_compressed.is_some());
    assert!(listing.ratio().is_some());
}

#[test]
fn selection_extracts_only_the_named_entry() {
    let manager = manager();
    if program_for(&manager, HandlerFamily::Tar).is_none() {
        return;
    }
    let dir = scratch("archive-select");
    let archive = make_tar_gz(&manager, &dir);
    let listing = manager.list(&archive).expect("list");
    let wanted = listing
        .entries
        .iter()
        .find(|entry| entry.path.replace('\\', "/").ends_with("/b.txt"))
        .expect("b.txt entry")
        .path
        .clone();

    let dest = dir.join("selected");
    let options = ExtractOptions {
        selection: Some(vec![wanted]),
        password: None,
        ..Default::default()
    };
    manager
        .extract_with(&archive, &dest, &options)
        .expect("extract selection");

    assert!(exists_below(&dest, "b.txt"), "selected file missing");
    assert!(
        !exists_below(&dest, "my file.txt"),
        "unselected file written"
    );
}

#[test]
fn extract_here_writes_into_the_archive_folder() {
    let manager = manager();
    if program_for(&manager, HandlerFamily::Tar).is_none() {
        return;
    }
    let dir = scratch("archive-here");
    let archive = make_tar_gz(&manager, &dir);
    // Remove the sources so only the extracted copies can satisfy the check.
    fs::remove_file(dir.join("b.txt")).unwrap();
    fs::remove_file(dir.join("my file.txt")).unwrap();

    manager
        .extract_here(&archive, &ExtractOptions::default())
        .expect("extract here");
    assert_eq!(read_below(&dir, "b.txt").as_deref(), Some(&b"xx"[..]));
    assert_eq!(
        read_below(&dir, "my file.txt").as_deref(),
        Some(&b"hello\n"[..])
    );
}

#[test]
fn selection_that_reads_as_a_switch_is_refused_before_any_write() {
    let manager = manager();
    if program_for(&manager, HandlerFamily::Tar).is_none() {
        return;
    }
    let dir = scratch("archive-switch");
    let archive = make_tar_gz(&manager, &dir);
    let dest = dir.join("out");
    let options = ExtractOptions {
        selection: Some(vec!["--to-command=evil".into()]),
        password: None,
        ..Default::default()
    };
    let result = manager.extract_with(&archive, &dest, &options);
    assert!(
        matches!(result, Err(ArchiveError::UnsafeEntry(_))),
        "{result:?}"
    );
    assert!(!dest.exists() || fs::read_dir(&dest).unwrap().next().is_none());
}

#[test]
fn single_gzip_stream_extracts_binary_bytes_to_a_named_file() {
    let manager = ArchiveManager::new()
        .with_preferred(Some("gzip"))
        .expect("preferred gzip");
    if program_for(&manager, HandlerFamily::Gzip).is_none() {
        return;
    }
    let dir = scratch("archive-gzip");
    let original: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
    let source = dir.join("data.bin");
    write(&source, &original);
    let output = quiet_command("gzip")
        .arg("-c")
        .arg(&source)
        .output()
        .expect("run gzip");
    assert!(output.status.success(), "gzip failed");
    let archive = dir.join("data.bin.gz");
    write(&archive, &output.stdout);
    fs::remove_file(&source).unwrap();

    let dest = dir.join("out");
    manager
        .extract(&archive, &dest)
        .expect("extract gzip stream");
    assert_eq!(fs::read(dest.join("data.bin")).unwrap(), original);
}

/// The handler's output used to be captured in memory up to a cap, and the rest dropped.
#[test]
fn a_stream_longer_than_the_capture_limit_extracts_whole() {
    let manager = ArchiveManager::new()
        .with_preferred(Some("gzip"))
        .expect("preferred gzip");
    if program_for(&manager, HandlerFamily::Gzip).is_none() {
        return;
    }
    let dir = scratch("archive-gzip-large");
    let source = dir.join("large.bin");
    let size = timberstat_archive::runner::MAX_CAPTURE as u64 + 1_000_000;
    fs::File::create(&source).unwrap().set_len(size).unwrap();
    let output = quiet_command("gzip")
        .arg("-1c")
        .arg(&source)
        .output()
        .expect("run gzip");
    assert!(output.status.success(), "gzip failed");
    let archive = dir.join("large.bin.gz");
    write(&archive, &output.stdout);

    let dest = dir.join("out");
    manager.extract(&archive, &dest).expect("extract");
    assert_eq!(fs::metadata(dest.join("large.bin")).unwrap().len(), size);

    // A second run asks first and leaves the file and the folder as they were.
    assert!(matches!(
        manager.extract(&archive, &dest),
        Err(ArchiveError::WouldOverwrite(_))
    ));
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
}

#[test]
fn a_damaged_stream_or_a_stopped_run_leaves_no_file() {
    let manager = ArchiveManager::new()
        .with_preferred(Some("gzip"))
        .expect("preferred gzip");
    if program_for(&manager, HandlerFamily::Gzip).is_none() {
        return;
    }
    let dir = scratch("archive-gzip-damaged");
    let archive = dir.join("bad.bin.gz");
    write(&archive, b"\x1f\x8b\x08\x00not gzip data");
    let dest = dir.join("out");
    assert!(manager.extract(&archive, &dest).is_err());
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);

    let control = timberstat_fileops::Control::new();
    control.cancel();
    let stopped = manager.with_control(control).extract(&archive, &dest);
    assert!(
        matches!(stopped, Err(ArchiveError::Cancelled)),
        "{stopped:?}"
    );
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
}

#[test]
fn preferred_handler_missing_is_an_error_not_a_fallback() {
    let manager = ArchiveManager::new()
        .with_preferred(Some("unrar"))
        .expect("known id");
    let dir = scratch("archive-pref");
    match manager.extract(Path::new("missing.zip"), &dir) {
        Err(ArchiveError::PreferredHandlerMissing(id)) => assert_eq!(id, "unrar"),
        other => panic!("expected PreferredHandlerMissing, got {other:?}"),
    }
}

#[test]
fn encrypted_seven_zip_needs_and_accepts_a_password() {
    let manager = manager();
    let Some(program) = program_for(&manager, HandlerFamily::SevenZip) else {
        return;
    };
    let dir = scratch("archive-password");
    let source = dir.join("b.txt");
    write(&source, b"secret body\n");

    // Data-encrypted archive: the listing works, the entries are flagged.
    let data = dir.join("data-enc.7z");
    let created = quiet_command(&program)
        .args(["a", "-y", "-pSECRET"])
        .arg(&data)
        .arg(&source)
        .output()
        .expect("create encrypted 7z");
    assert!(created.status.success(), "7z create failed");

    let no_password = manager.extract(&data, &dir.join("no-pw"));
    assert!(
        matches!(no_password, Err(ArchiveError::PasswordRequired(_))),
        "{no_password:?}"
    );

    let wrong = ExtractOptions {
        selection: None,
        password: Some("WRONG".into()),
        ..Default::default()
    };
    let wrong_result = manager.extract_with(&data, &dir.join("wrong-pw"), &wrong);
    assert!(
        matches!(wrong_result, Err(ArchiveError::PasswordRequired(_))),
        "{wrong_result:?}"
    );

    let right = ExtractOptions {
        selection: None,
        password: Some("SECRET".into()),
        ..Default::default()
    };
    let dest = dir.join("right-pw");
    manager
        .extract_with(&data, &dest, &right)
        .expect("extract with right password");
    assert_eq!(
        read_below(&dest, "b.txt").as_deref(),
        Some(&b"secret body\n"[..])
    );

    // Header-encrypted archive: even the listing needs the password.
    let headers = dir.join("hdr-enc.7z");
    let created = quiet_command(&program)
        .args(["a", "-y", "-pSECRET", "-mhe=on"])
        .arg(&headers)
        .arg(&source)
        .output()
        .expect("create header-encrypted 7z");
    assert!(created.status.success(), "7z create failed");
    assert!(matches!(
        manager.list(&headers),
        Err(ArchiveError::PasswordRequired(_))
    ));
    let listed = manager
        .list_with_password(&headers, Some("SECRET"))
        .expect("list with password");
    assert!(listed.entries.iter().any(|entry| entry.path == "b.txt"));
}

#[test]
fn password_for_a_non_seven_zip_handler_is_refused() {
    let manager = manager();
    if program_for(&manager, HandlerFamily::Tar).is_none() {
        return;
    }
    let dir = scratch("archive-pw-tar");
    let archive = make_tar_gz(&manager, &dir);
    let options = ExtractOptions {
        selection: None,
        password: Some("x".into()),
        ..Default::default()
    };
    let result = manager.extract_with(&archive, &dir.join("o"), &options);
    assert!(
        matches!(result, Err(ArchiveError::Unsupported(_))),
        "{result:?}"
    );
}

#[test]
fn tar_gz_is_created_by_tar_and_detected_by_extension() {
    let manager = manager();
    if program_for(&manager, HandlerFamily::Tar).is_none() {
        return;
    }
    let dir = scratch("archive-create-tar");
    let archive = make_tar_gz(&manager, &dir);
    assert_eq!(
        ArchiveFormat::from_path(&archive),
        Some(ArchiveFormat::TarGz)
    );
    assert!(archive.metadata().unwrap().len() > 0);
}

/// A command that opens no console window on Windows, so test runs do not flash windows.
fn quiet_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut, reason = "only Windows sets a flag")]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// A tar with one symbolic link, written by hand: making a link needs extra rights on Windows.
fn tar_with_symlink(name: &str, target: &str) -> Vec<u8> {
    let mut header = [0u8; 512];
    let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, name.as_bytes());
    put(100, b"0000777\0");
    put(108, b"0000000\0");
    put(116, b"0000000\0");
    put(124, b"00000000000\0");
    put(136, b"00000000000\0");
    put(148, b"        ");
    put(156, b"2");
    put(157, target.as_bytes());
    put(257, b"ustar\x0000");
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut tar = header.to_vec();
    tar.resize(512 * 3, 0);
    tar
}

#[test]
fn a_link_that_leads_outside_is_refused_before_any_write() {
    let manager = manager();
    if program_for(&manager, HandlerFamily::Tar).is_none() {
        return;
    }
    let dir = scratch("archive-link");
    let archive = dir.join("link.tar");
    write(&archive, &tar_with_symlink("escape", "../outside"));
    let dest = dir.join("out");
    let result = manager.extract(&archive, &dest);
    assert!(
        matches!(result, Err(ArchiveError::UnsafeEntry(_))),
        "{result:?}"
    );
    assert!(fs::read_dir(&dest).unwrap().next().is_none());
}
