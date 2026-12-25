use std::path::{Path, PathBuf};

use timberstat_archive::handler::{HandlerFamily, HandlerKind, HandlerSpec};
use timberstat_archive::ops::{Op, build, validate_selection};
use timberstat_archive::{ArchiveError, ArchiveFormat};

fn spec(family: HandlerFamily, name: &str) -> HandlerSpec {
    HandlerSpec {
        family,
        kind: HandlerKind::Console,
        program: PathBuf::from(format!("{}-bin", family.id())),
        name: name.to_owned(),
        banner: None,
    }
}

fn files(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

fn selection(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn seven_zip_list_argv() {
    let handler = spec(HandlerFamily::SevenZip, "7-Zip");
    let cmd = build(
        &handler,
        ArchiveFormat::SevenZip,
        Op::List,
        Path::new("in.7z"),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(cmd.args, ["l", "-slt", "in.7z"]);
}

#[test]
fn seven_zip_extract_puts_selection_after_archive() {
    let handler = spec(HandlerFamily::SevenZip, "7-Zip");
    let sel = selection(&["dir/a b.txt", "c.txt"]);
    let cmd = build(
        &handler,
        ArchiveFormat::Zip,
        Op::Extract,
        Path::new("in.zip"),
        Some(Path::new("out")),
        Some(&sel),
        None,
    )
    .unwrap();
    assert_eq!(
        cmd.args,
        ["x", "-y", "-oout", "in.zip", "dir/a b.txt", "c.txt"]
    );
}

#[test]
fn tar_extract_puts_selection_after_destination() {
    let handler = spec(HandlerFamily::Tar, "tar");
    let sel = selection(&["./b.txt"]);
    let cmd = build(
        &handler,
        ArchiveFormat::TarGz,
        Op::Extract,
        Path::new("in.tar.gz"),
        Some(Path::new("out")),
        Some(&sel),
        None,
    )
    .unwrap();
    assert_eq!(cmd.args, ["-xf", "in.tar.gz", "-C", "out", "./b.txt"]);
}

#[test]
fn extract_without_destination_is_an_error() {
    let handler = spec(HandlerFamily::SevenZip, "7-Zip");
    let result = build(
        &handler,
        ArchiveFormat::Zip,
        Op::Extract,
        Path::new("in.zip"),
        None,
        None,
        None,
    );
    assert!(matches!(result, Err(ArchiveError::Unsupported(_))));
}

#[test]
fn selection_that_reads_as_a_switch_is_rejected_for_every_handler() {
    let seven = spec(HandlerFamily::SevenZip, "7-Zip");
    let tar = spec(HandlerFamily::Tar, "tar");
    let unzip = spec(HandlerFamily::Unzip, "unzip");
    for bad in [vec!["-rf"], vec!["--help"], vec![""], vec!["a\nb"]] {
        let sel: Vec<String> = bad.iter().map(|s| (*s).to_owned()).collect();
        for handler in [&seven, &tar, &unzip] {
            let result = build(
                handler,
                ArchiveFormat::Zip,
                Op::Extract,
                Path::new("in.zip"),
                Some(Path::new("out")),
                Some(&sel),
                None,
            );
            assert!(
                matches!(result, Err(ArchiveError::UnsafeEntry(_))),
                "{handler:?} accepted {sel:?}"
            );
        }
    }
}

#[test]
fn validate_selection_accepts_names_with_spaces_and_dashes_inside() {
    assert!(validate_selection(&selection(&["my file.txt", "a/b-c.txt", "x-"])).is_ok());
}

#[test]
fn tar_add_to_uncompressed_tar_appends() {
    let handler = spec(HandlerFamily::Tar, "tar");
    let add = files(&["f1.txt"]);
    let cmd = build(
        &handler,
        ArchiveFormat::Tar,
        Op::Add,
        Path::new("x.tar"),
        None,
        None,
        Some(&add),
    )
    .unwrap();
    assert_eq!(cmd.args, ["-rf", "x.tar", "f1.txt"]);
}

#[test]
fn tar_add_to_compressed_tar_is_refused_with_a_clear_reason() {
    let handler = spec(HandlerFamily::Tar, "tar");
    let add = files(&["f1.txt"]);
    for format in [
        ArchiveFormat::TarGz,
        ArchiveFormat::TarXz,
        ArchiveFormat::TarZst,
    ] {
        let result = build(
            &handler,
            format,
            Op::Add,
            Path::new("x.tar.gz"),
            None,
            None,
            Some(&add),
        );
        match result {
            Err(ArchiveError::Unsupported(reason)) => {
                assert!(reason.contains("compressed"), "reason: {reason}");
            }
            other => panic!("expected Unsupported, got {other:?}"),
        }
    }
}

#[test]
fn tar_create_compressed_uses_auto_compress_flag() {
    let handler = spec(HandlerFamily::Tar, "tar");
    let add = files(&["f1.txt"]);
    let cmd = build(
        &handler,
        ArchiveFormat::TarGz,
        Op::Create,
        Path::new("x.tar.gz"),
        None,
        None,
        Some(&add),
    )
    .unwrap();
    assert_eq!(cmd.args, ["-a", "-cf", "x.tar.gz", "f1.txt"]);
}

#[test]
fn seven_zip_cannot_create_compressed_tar_so_tar_must_be_used() {
    let handler = spec(HandlerFamily::SevenZip, "7-Zip");
    let add = files(&["f1.txt"]);
    let result = build(
        &handler,
        ArchiveFormat::TarGz,
        Op::Create,
        Path::new("x.tar.gz"),
        None,
        None,
        Some(&add),
    );
    assert!(matches!(result, Err(ArchiveError::Unsupported(_))));
}

#[test]
fn xz_listing_uses_machine_readable_mode() {
    let handler = spec(HandlerFamily::Xz, "xz");
    let cmd = build(
        &handler,
        ArchiveFormat::Xz,
        Op::List,
        Path::new("b.xz"),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(cmd.args, ["--robot", "-l", "b.xz"]);
}

#[test]
fn single_stream_extract_streams_to_stdout_and_create_is_refused() {
    let gzip = spec(HandlerFamily::Gzip, "gzip");
    let cmd = build(
        &gzip,
        ArchiveFormat::Gzip,
        Op::Extract,
        Path::new("b.gz"),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(cmd.args, ["-d", "-c", "b.gz"]);

    let add = files(&["f1.txt"]);
    let create = build(
        &gzip,
        ArchiveFormat::Gzip,
        Op::Create,
        Path::new("b.gz"),
        None,
        None,
        Some(&add),
    );
    assert!(matches!(create, Err(ArchiveError::Unsupported(_))));
    let add_result = build(
        &gzip,
        ArchiveFormat::Gzip,
        Op::Add,
        Path::new("b.gz"),
        None,
        None,
        Some(&add),
    );
    assert!(matches!(add_result, Err(ArchiveError::Unsupported(_))));
}

#[test]
fn unzip_and_unrar_refuse_operations_they_cannot_do() {
    let add = files(&["f1.txt"]);
    let unzip = spec(HandlerFamily::Unzip, "unzip");
    assert!(matches!(
        build(
            &unzip,
            ArchiveFormat::Zip,
            Op::Add,
            Path::new("a.zip"),
            None,
            None,
            Some(&add)
        ),
        Err(ArchiveError::Unsupported(_))
    ));
    let unrar = spec(HandlerFamily::UnRar, "unrar");
    assert!(matches!(
        build(
            &unrar,
            ArchiveFormat::Rar,
            Op::List,
            Path::new("a.rar"),
            None,
            None,
            None
        ),
        Err(ArchiveError::Unsupported(_))
    ));
}

#[test]
fn names_that_look_like_switches_or_list_files_are_passed_as_paths() {
    for (family, format) in [
        (HandlerFamily::SevenZip, ArchiveFormat::Zip),
        (HandlerFamily::Tar, ArchiveFormat::Tar),
        (HandlerFamily::Zip, ArchiveFormat::Zip),
    ] {
        let handler = spec(family, "handler");
        let add = files(&["-rf", "@list", "plain-name", "dir/-x"]);
        let cmd = build(
            &handler,
            format,
            Op::Create,
            Path::new("-out"),
            None,
            None,
            Some(&add),
        )
        .unwrap();
        assert!(
            cmd.args.ends_with(&selection(&[
                "./-out",
                "./-rf",
                "./@list",
                "plain-name",
                "dir/-x"
            ])),
            "{:?}",
            cmd.args
        );
    }
}

#[test]
fn seven_zip_takes_a_selected_at_name_as_a_name() {
    let handler = spec(HandlerFamily::SevenZip, "7-Zip");
    let sel = selection(&["@types/a.ts"]);
    let cmd = build(
        &handler,
        ArchiveFormat::Zip,
        Op::Extract,
        Path::new("in.zip"),
        Some(Path::new("out")),
        Some(&sel),
        None,
    )
    .unwrap();
    assert_eq!(cmd.args.last().unwrap(), "-i!@types/a.ts");
}
