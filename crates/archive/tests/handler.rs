use std::path::{Path, PathBuf};

use timberstat_archive::handler::{HandlerCatalog, HandlerFamily, HandlerKind, HandlerSpec};
use timberstat_archive::{ArchiveError, ArchiveFormat, ArchiveManager, HandlerFamily as Family};

fn handler(family: HandlerFamily) -> HandlerSpec {
    HandlerSpec {
        family,
        kind: HandlerKind::Console,
        program: PathBuf::from(format!("{}-bin", family.id())),
        name: family.label().to_owned(),
        banner: None,
    }
}

fn catalog(families: &[HandlerFamily]) -> HandlerCatalog {
    HandlerCatalog::from_parts(families.iter().map(|f| handler(*f)).collect(), Vec::new())
}

#[test]
fn family_ids_round_trip_and_ignore_case() {
    for family in HandlerFamily::ALL {
        assert_eq!(HandlerFamily::from_id(family.id()), Some(family));
    }
    assert_eq!(Family::from_id("SevenZip"), Some(HandlerFamily::SevenZip));
    assert_eq!(Family::from_id("  tar "), Some(HandlerFamily::Tar));
    assert_eq!(Family::from_id("winzip"), None);
}

#[test]
fn compressed_tar_is_read_by_tar_even_when_seven_zip_is_present() {
    // 7-Zip lists a .tar.gz as its inner .tar only, so tar must win.
    let cat = catalog(&[HandlerFamily::SevenZip, HandlerFamily::Tar]);
    for format in [
        ArchiveFormat::Tar,
        ArchiveFormat::TarGz,
        ArchiveFormat::TarXz,
        ArchiveFormat::TarZst,
    ] {
        let read = cat.read_handler(format).expect("handler");
        assert_eq!(read.family, HandlerFamily::Tar, "{format:?}");
    }
    assert_eq!(
        cat.read_handler(ArchiveFormat::Zip).unwrap().family,
        HandlerFamily::SevenZip
    );
}

#[test]
fn creating_compressed_tar_never_picks_seven_zip() {
    // Regression: create used the read table, so 7-Zip (which can read
    // .tar.gz) was picked and then could not create it.
    let cat = catalog(&[HandlerFamily::SevenZip, HandlerFamily::Tar]);
    assert_eq!(
        cat.create_handler(ArchiveFormat::TarGz).unwrap().family,
        HandlerFamily::Tar
    );
    assert_eq!(
        cat.create_handler(ArchiveFormat::SevenZip).unwrap().family,
        HandlerFamily::SevenZip
    );
    assert!(cat.create_handler(ArchiveFormat::Rar).is_none());
}

#[test]
fn unzip_only_host_can_read_zip_but_not_create_it() {
    let cat = catalog(&[HandlerFamily::Unzip]);
    assert_eq!(
        cat.read_handler(ArchiveFormat::Zip).unwrap().family,
        HandlerFamily::Unzip
    );
    assert!(cat.create_handler(ArchiveFormat::Zip).is_none());
}

#[test]
fn preferred_handler_is_used_when_it_serves_the_format() {
    let cat =
        catalog(&[HandlerFamily::SevenZip, HandlerFamily::Unzip]).with_preferred(Some("unzip"));
    assert_eq!(
        cat.read_handler(ArchiveFormat::Zip).unwrap().family,
        HandlerFamily::Unzip
    );
    assert!(!cat.preferred_is_missing(ArchiveFormat::Zip, false));
}

#[test]
fn preferred_handler_is_strict_and_never_falls_back() {
    let cat = catalog(&[HandlerFamily::SevenZip]).with_preferred(Some("unzip"));
    assert!(cat.read_handler(ArchiveFormat::Zip).is_none());
    assert!(cat.preferred_is_missing(ArchiveFormat::Zip, false));
}

#[test]
fn preferred_tar_cannot_create_zip() {
    let cat = catalog(&[HandlerFamily::Tar, HandlerFamily::Zip]).with_preferred(Some("tar"));
    assert!(cat.create_handler(ArchiveFormat::Zip).is_none());
    assert!(cat.preferred_is_missing(ArchiveFormat::Zip, true));
    assert!(!cat.preferred_is_missing(ArchiveFormat::TarGz, true));
}

#[test]
fn missing_formats_lists_what_no_usable_handler_covers() {
    let cat = catalog(&[HandlerFamily::Tar]);
    let missing = cat.missing_formats();
    assert!(missing.contains(&ArchiveFormat::Zip));
    assert!(missing.contains(&ArchiveFormat::Gzip));
    assert!(!missing.contains(&ArchiveFormat::TarGz));
    assert!(cat.missing_summary().unwrap().starts_with("no handler: "));
}

#[test]
fn gui_only_programs_are_never_selected() {
    let mut gui = handler(HandlerFamily::SevenZip);
    gui.kind = HandlerKind::GuiOnly;
    let cat = HandlerCatalog::from_parts(vec![gui], Vec::new());
    assert!(cat.read_handler(ArchiveFormat::Zip).is_none());
    assert!(cat.handlers()[0].program.as_path() == Path::new("sevenzip-bin"));
}

#[test]
fn manager_rejects_unknown_preferred_id() {
    let manager = ArchiveManager::with_catalog(catalog(&[HandlerFamily::Tar]));
    match manager.with_preferred(Some("winzip")) {
        Err(ArchiveError::UnknownHandler(id)) => assert_eq!(id, "winzip"),
        other => panic!("expected UnknownHandler, got {:?}", other.err()),
    }
}

#[test]
fn manager_reports_preferred_missing_before_touching_the_file() {
    let manager = ArchiveManager::with_catalog(catalog(&[HandlerFamily::SevenZip]))
        .with_preferred(Some("unzip"))
        .unwrap();
    match manager.list(Path::new("does-not-exist.zip")) {
        Err(ArchiveError::PreferredHandlerMissing(id)) => assert_eq!(id, "unzip"),
        other => panic!("expected PreferredHandlerMissing, got {other:?}"),
    }
}
