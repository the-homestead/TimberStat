use timberstat_archive::parse::{
    Link, ParsedEntry, parse_7z, parse_stream_listing, parse_tar_verbose, parse_unzip,
    parse_xz_robot,
};

fn find<'a>(entries: &'a [ParsedEntry], name: &str) -> &'a ParsedEntry {
    entries
        .iter()
        .find(|entry| entry.path == name)
        .unwrap_or_else(|| panic!("no entry {name:?} in {entries:?}"))
}

// Captured from GNU tar 1.35 (`tar -tvf`), ISO-style date column.
const GNU_TAR: &str = "\
drwxr-xr-x Dabz/197121       0 2026-11-27 10:31 ./
-rw-r--r-- Dabz/197121       2 2026-11-27 10:31 ./b.txt
-rw-r--r-- Dabz/197121       6 2026-11-27 10:31 ./my file.txt
";

// Captured from bsdtar (`tar.exe -tvf`), month-name date column.
const BSD_TAR: &str = "\
drwxr-xr-x  0 Dabz   197121      0 Nov 27 10:31 ./
-rw-r--r--  0 Dabz   197121      2 Nov 27 10:31 ./b.txt
-rw-r--r--  0 Dabz   197121      6 Nov 27 10:31 ./my file.txt
";

#[test]
fn gnu_tar_keeps_names_with_spaces() {
    let listing = parse_tar_verbose(GNU_TAR);
    assert_eq!(listing.entries.len(), 3);
    assert!(listing.entries[0].directory);
    let file = find(&listing.entries, "./my file.txt");
    assert_eq!(file.size, Some(6));
    assert!(!file.directory);
    assert_eq!(find(&listing.entries, "./b.txt").size, Some(2));
    assert_eq!(listing.total_original, Some(8));
}

#[test]
fn bsd_tar_keeps_names_with_spaces() {
    let listing = parse_tar_verbose(BSD_TAR);
    assert_eq!(listing.entries.len(), 3);
    assert_eq!(find(&listing.entries, "./my file.txt").size, Some(6));
    assert_eq!(find(&listing.entries, "./b.txt").size, Some(2));
}

#[test]
fn tar_symlink_name_drops_the_target() {
    let listing =
        parse_tar_verbose("lrwxrwxrwx root/root 0 2026-01-01 00:00 link -> target/file.txt\n");
    assert_eq!(listing.entries[0].path, "link");
    assert_eq!(
        listing.entries[0].link,
        Some(Link::Symbolic("target/file.txt".into()))
    );
    assert!(!listing.entries[0].directory);
}

#[test]
fn tar_listing_skips_lines_too_short_to_hold_a_row() {
    let listing = parse_tar_verbose("\n  \ntotal 4\n");
    assert!(listing.entries.is_empty());
    assert_eq!(listing.total_original, None);
}

// Captured from `unzip -l` on a two-entry archive.
const UNZIP: &str = "\
Archive:  a.zip
  Length      Date    Time    Name
---------  ---------- -----   ----
        2  2026-11-27 10:31   b.txt
        0  2026-11-27 10:31   dir/
---------                     -------
        2                     2 files
";

#[test]
fn unzip_marks_directory_entries() {
    let listing = parse_unzip(UNZIP);
    assert_eq!(listing.entries.len(), 2);
    assert!(!find(&listing.entries, "b.txt").directory);
    assert!(find(&listing.entries, "dir/").directory);
    assert_eq!(listing.total_original, Some(2));
}

// Captured from `7z l -slt` on a gzip stream.
const SEVEN_Z_GZIP: &str = "\
Listing archive: b.txt.gz
--
Path = b.txt.gz
Type = gzip
Headers Size = 16
----------
Path = b.txt
Size = 2
Packed Size = 28
Modified = 2026-11-27 10:31:59
Host OS = Unix
CRC = 46EA081F
";

#[test]
fn seven_zip_slt_reads_sizes_and_skips_archive_header() {
    let listing = parse_7z(SEVEN_Z_GZIP);
    assert_eq!(listing.entries.len(), 1);
    let entry = &listing.entries[0];
    assert_eq!(entry.path, "b.txt");
    assert_eq!(entry.size, Some(2));
    assert_eq!(entry.packed, Some(28));
    assert_eq!(listing.total_compressed, Some(28));
}

#[test]
fn seven_zip_slt_flags_encrypted_entries() {
    let text = "\
----------
Path = secret.txt
Size = 9
Packed Size = 32
Attributes = A
Encrypted = +
";
    let listing = parse_7z(text);
    assert!(listing.entries[0].encrypted);
    assert_eq!(listing.warnings, ["encrypted entry: secret.txt"]);
}

#[test]
fn seven_zip_slt_marks_folders() {
    let text = "\
----------
Path = dir
Attributes = D.... .
Size = 0
";
    let listing = parse_7z(text);
    assert!(listing.entries[0].directory);
}

// Captured from `xz --robot -l` (tab separated).
const XZ_ROBOT: &str =
    "name\tb.xz\r\nfile\t1\t1\t68\t2\t---\tCRC64\t0\r\ntotals\t1\t1\t68\t2\t---\tCRC64\t0\t1\r\n";

#[test]
fn xz_robot_listing_reads_compressed_and_uncompressed_bytes() {
    let listing = parse_xz_robot(XZ_ROBOT);
    assert_eq!(listing.entries.len(), 1);
    let entry = &listing.entries[0];
    assert_eq!(entry.path, "b");
    assert_eq!(entry.size, Some(2));
    assert_eq!(entry.packed, Some(68));
    assert_eq!(listing.total_original, Some(2));
    assert_eq!(listing.total_compressed, Some(68));
}

#[test]
fn xz_robot_listing_ignores_human_units() {
    // `xz -l` (without --robot) prints "68 B"; that must not produce entries.
    let human = "Strms  Blocks   Compressed Uncompressed  Ratio  Check   Filename\n    1       1         68 B          2 B    ---  CRC64   b.xz\n";
    assert!(parse_xz_robot(human).entries.is_empty());
}

// Captured from `gzip -l`.
#[test]
fn gzip_listing_reads_compressed_then_uncompressed() {
    let text = "         compressed        uncompressed  ratio uncompressed_name\n                 28                   2 -100.0% b.txt\n";
    let listing = parse_stream_listing(text);
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].path, "b.txt");
    assert_eq!(listing.entries[0].packed, Some(28));
    assert_eq!(listing.entries[0].size, Some(2));
}

#[test]
fn tar_hard_link_name_drops_the_target() {
    let listing =
        parse_tar_verbose("hrw-r--r-- 0/0 0 2026-01-01 00:00 my copy link to dir/file.txt\n");
    assert_eq!(listing.entries[0].path, "my copy");
    assert_eq!(
        listing.entries[0].link,
        Some(Link::Hard("dir/file.txt".into()))
    );
}

#[test]
fn seven_zip_slt_reads_link_targets() {
    let text = "\
----------
Path = soft
Symbolic Link = ../out
Hard Link = 
Path = hard
Symbolic Link = 
Hard Link = f.txt
Path = f.txt
Symbolic Link = 
Hard Link = 
";
    let listing = parse_7z(text);
    assert_eq!(
        find(&listing.entries, "soft").link,
        Some(Link::Symbolic("../out".into()))
    );
    assert_eq!(
        find(&listing.entries, "hard").link,
        Some(Link::Hard("f.txt".into()))
    );
    assert_eq!(find(&listing.entries, "f.txt").link, None);
}
