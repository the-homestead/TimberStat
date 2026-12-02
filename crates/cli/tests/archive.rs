//! End-to-end checks for `timberstat-cli archive`. They run the real binary and the real handlers
//! installed on this host. A test that needs a handler that is missing prints why and returns
//! early; it never reports a pass it did not earn.

mod common;

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use common::{assert_code, code, run, stderr, stdout_json};
use tempfile::TempDir;

fn text(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn tar_available() -> bool {
    quiet_command("tar")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Builds `root/docs/guide/readme.md`, `root/top.txt` and an empty folder, then packs them.
fn sample_tree(parent: &Path) -> PathBuf {
    let root = parent.join("src");
    fs::create_dir_all(root.join("docs/guide")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    fs::write(
        root.join("docs/guide/readme.md"),
        "hello archive\n".repeat(50),
    )
    .unwrap();
    fs::write(root.join("top.txt"), "tiny\n").unwrap();
    root
}

fn make_tar_gz(parent: &Path) -> Option<PathBuf> {
    if !tar_available() {
        return None;
    }
    let root = sample_tree(parent);
    let archive = parent.join("sample.tar.gz");
    let status = quiet_command("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&root)
        .arg(".")
        .status()
        .expect("tar must launch");
    assert!(status.success(), "tar failed to build the fixture");
    Some(archive)
}

fn handler_listed(family: &str) -> bool {
    let output = run(["archive", "handlers"]);
    assert_code(&output, 0);
    text(&output).lines().any(|line| line.starts_with(family))
}

#[test]
fn handlers_lists_what_is_installed_and_exits_zero() {
    let output = run(["archive", "handlers"]);
    assert_code(&output, 0);
    // Either a handler line or the explicit no-handler line; never silence.
    let out = text(&output);
    assert!(
        out.contains(": ") || out.contains("no archive handler found"),
        "unexpected handlers output: {out}"
    );
}

#[test]
fn archive_help_exits_zero_and_names_the_subcommands() {
    let output = run(["archive", "--help"]);
    assert_code(&output, 0);
    let out = text(&output);
    for word in ["handlers", "list", "test", "extract"] {
        assert!(out.contains(word), "help misses {word}: {out}");
    }
}

#[test]
fn archive_usage_errors_exit_two() {
    for args in [
        vec!["archive"],
        vec!["archive", "bogus"],
        vec!["archive", "list"],
        vec!["archive", "list", "a.zip", "--format", "xml"],
        vec!["archive", "extract", "a.zip"],
        vec!["archive", "handlers", "extra"],
    ] {
        let output = run(args.iter().map(OsStr::new));
        assert_eq!(
            code(&output),
            2,
            "args {args:?} stderr: {}",
            stderr(&output)
        );
    }
}

#[test]
fn missing_archive_is_a_failure_not_a_panic() {
    let output = run(["archive", "list", "does-not-exist.zip"]);
    assert_code(&output, 1);
    assert!(stderr(&output).contains("no such archive file"));
}

#[test]
fn tar_gz_lists_every_member_not_just_the_outer_layer() {
    if !handler_listed("tar:") {
        eprintln!("SKIP: no tar handler on this host; tar.gz listing not checked");
        return;
    }
    let dir = TempDir::new().unwrap();
    let Some(archive) = make_tar_gz(dir.path()) else {
        eprintln!("SKIP: tar not available to build the fixture");
        return;
    };
    let output = run([
        OsStr::new("archive"),
        OsStr::new("list"),
        archive.as_os_str(),
        OsStr::new("--format"),
        OsStr::new("json"),
    ]);
    assert_code(&output, 0);
    let value = stdout_json(&output);
    let paths: Vec<String> = value["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        paths.iter().any(|p| p.ends_with("docs/guide/readme.md")),
        "member missing from listing: {paths:?}"
    );
    assert!(paths.iter().any(|p| p.ends_with("top.txt")), "{paths:?}");
}

#[test]
fn tar_gz_test_and_extract_round_trip() {
    if !handler_listed("tar:") {
        eprintln!("SKIP: no tar handler on this host; round trip not checked");
        return;
    }
    let dir = TempDir::new().unwrap();
    let Some(archive) = make_tar_gz(dir.path()) else {
        eprintln!("SKIP: tar not available to build the fixture");
        return;
    };
    let test = run([
        OsStr::new("archive"),
        OsStr::new("test"),
        archive.as_os_str(),
    ]);
    assert_code(&test, 0);

    let dest = dir.path().join("out");
    let extract = run([
        OsStr::new("archive"),
        OsStr::new("extract"),
        archive.as_os_str(),
        OsStr::new("--to"),
        dest.as_os_str(),
    ]);
    assert_code(&extract, 0);
    assert!(text(&extract).contains("extracted"));
    let restored = fs::read_to_string(dest.join("docs/guide/readme.md")).unwrap();
    assert_eq!(restored, "hello archive\n".repeat(50));
    assert!(dest.join("empty").is_dir());
}

#[test]
fn text_listing_prints_cleaned_paths_and_totals() {
    if !handler_listed("tar:") {
        eprintln!("SKIP: no tar handler on this host; text listing not checked");
        return;
    }
    let dir = TempDir::new().unwrap();
    let Some(archive) = make_tar_gz(dir.path()) else {
        eprintln!("SKIP: tar not available to build the fixture");
        return;
    };
    let output = run([
        OsStr::new("archive"),
        OsStr::new("list"),
        archive.as_os_str(),
    ]);
    assert_code(&output, 0);
    let out = text(&output);
    assert!(out.contains("docs/guide/readme.md"), "{out}");
    assert!(!out.contains("./"), "raw ./ prefix leaked: {out}");
    assert!(out.contains("total original"), "{out}");
}

#[test]
fn json_listing_keeps_raw_paths_and_unknown_sizes_as_null() {
    if !handler_listed("tar:") {
        eprintln!("SKIP: no tar handler on this host; json listing not checked");
        return;
    }
    let dir = TempDir::new().unwrap();
    let Some(archive) = make_tar_gz(dir.path()) else {
        eprintln!("SKIP: tar not available to build the fixture");
        return;
    };
    let output = run([
        OsStr::new("archive"),
        OsStr::new("list"),
        archive.as_os_str(),
        OsStr::new("--format"),
        OsStr::new("json"),
    ]);
    assert_code(&output, 0);
    let value = stdout_json(&output);
    assert_eq!(value["format"], "TAR.GZ");
    // tar does not report a per-member packed size, so it must be null, not zero.
    let file = value["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"].as_str().unwrap_or("").ends_with("top.txt"))
        .expect("top.txt listed");
    assert!(file["packed"].is_null(), "{file}");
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
