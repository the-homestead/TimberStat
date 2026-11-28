mod common;

use std::{ffi::OsStr, fs};

use common::{assert_code, run, stderr, stdout_json};

fn tree(root: &std::path::Path) {
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("a.txt"), b"abc").unwrap();
    fs::write(root.join("sub/b.txt"), b"bee").unwrap();
}

#[test]
fn create_writes_a_sha256sum_manifest_that_verifies() {
    let temp = tempfile::tempdir().unwrap();
    tree(temp.path());
    let manifest = temp.path().join("SHA256SUMS.sha256");

    let output = run([
        OsStr::new("manifest"),
        OsStr::new("create"),
        temp.path().as_os_str(),
        OsStr::new("--out"),
        manifest.as_os_str(),
    ]);
    assert_code(&output, 0);
    let text = fs::read_to_string(&manifest).unwrap();
    assert_eq!(
        text.lines().next().unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  a.txt"
    );
    assert_eq!(
        text.lines().count(),
        2,
        "the manifest does not list itself: {text}"
    );

    let output = run([
        OsStr::new("manifest"),
        OsStr::new("verify"),
        manifest.as_os_str(),
    ]);
    assert_code(&output, 0);
    let json = stdout_json(&output);
    assert_eq!(json["ok"], 2);
    assert_eq!(json["problems"].as_array().unwrap().len(), 0);

    // Refuses to replace the manifest without --overwrite.
    let output = run([
        OsStr::new("manifest"),
        OsStr::new("create"),
        temp.path().as_os_str(),
        OsStr::new("--out"),
        manifest.as_os_str(),
    ]);
    assert_code(&output, 1);
    assert!(stderr(&output).contains("--overwrite"));
}

#[test]
fn verify_reports_changed_and_missing_files_with_exit_3() {
    let temp = tempfile::tempdir().unwrap();
    tree(temp.path());
    let manifest = temp.path().join("list.md5");
    let output = run([
        OsStr::new("manifest"),
        OsStr::new("create"),
        temp.path().as_os_str(),
        OsStr::new("--algorithm"),
        OsStr::new("md5"),
        OsStr::new("--out"),
        manifest.as_os_str(),
    ]);
    assert_code(&output, 0);
    fs::write(temp.path().join("a.txt"), b"changed").unwrap();
    fs::remove_file(temp.path().join("sub/b.txt")).unwrap();

    let output = run([
        OsStr::new("manifest"),
        OsStr::new("verify"),
        manifest.as_os_str(),
    ]);
    assert_code(&output, 3);
    let json = stdout_json(&output);
    assert_eq!(json["mismatched"], 1);
    assert_eq!(json["missing"], 1);
    let statuses: Vec<&str> = json["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["changed", "missing"]);
}

#[test]
fn verify_reads_bsd_and_sfv_written_elsewhere() {
    let temp = tempfile::tempdir().unwrap();
    tree(temp.path());
    let bsd = temp.path().join("tagged.txt");
    fs::write(
        &bsd,
        "SHA256 (a.txt) = ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n",
    )
    .unwrap();
    let output = run([
        OsStr::new("manifest"),
        OsStr::new("verify"),
        bsd.as_os_str(),
    ]);
    assert_code(&output, 0);

    let sfv = temp.path().join("check.sfv");
    fs::write(&sfv, "; made elsewhere\na.txt 352441C2\n").unwrap();
    let output = run([
        OsStr::new("manifest"),
        OsStr::new("verify"),
        sfv.as_os_str(),
    ]);
    assert_code(&output, 0);
}

#[test]
fn verify_refuses_paths_outside_the_root() {
    let temp = tempfile::tempdir().unwrap();
    let inner = temp.path().join("inner");
    fs::create_dir(&inner).unwrap();
    fs::write(temp.path().join("secret.txt"), b"abc").unwrap();
    let manifest = inner.join("evil.sha256");
    fs::write(
        &manifest,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  ../secret.txt\n",
    )
    .unwrap();
    let output = run([
        OsStr::new("manifest"),
        OsStr::new("verify"),
        manifest.as_os_str(),
    ]);
    assert_code(&output, 3);
    assert_eq!(stdout_json(&output)["refused"], 1);
}

#[test]
fn sfv_format_needs_crc32() {
    let temp = tempfile::tempdir().unwrap();
    let output = run([
        OsStr::new("manifest"),
        OsStr::new("create"),
        temp.path().as_os_str(),
        OsStr::new("--format"),
        OsStr::new("sfv"),
    ]);
    assert_code(&output, 2);
}
