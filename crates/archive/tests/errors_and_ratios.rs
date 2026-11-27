use std::path::PathBuf;

use timberstat_archive::ArchiveError;
use timberstat_archive::ProcessOutcome;
use timberstat_archive::parse::ParsedEntry;
use timberstat_archive::{compression_ratio, format_ratio};

fn outcome(status: Option<i32>, stdout: &str, stderr: &str) -> ProcessOutcome {
    ProcessOutcome {
        program: PathBuf::from("7z"),
        status,
        stdout: stdout.to_owned(),
        stdout_bytes: stdout.as_bytes().to_vec(),
        stderr: stderr.to_owned(),
        ..ProcessOutcome::default()
    }
}

#[test]
fn wrong_password_on_stderr_maps_to_password_required() {
    let run = outcome(
        Some(2),
        "",
        "ERROR: Data Error in encrypted file. Wrong password? : b.txt",
    );
    let error = ArchiveError::from_outcome("7-Zip", &run);
    assert!(error.is_password_failure(), "{error:?}");
}

#[test]
fn password_prompt_on_stdout_maps_to_password_required() {
    let run = outcome(
        Some(255),
        "Listing archive: enc.7z\nEnter password (will not be echoed):\n",
        "",
    );
    assert!(ArchiveError::from_outcome("7-Zip", &run).is_password_failure());
}

#[test]
fn timeout_is_reported_as_timeout_not_as_exit_code() {
    let mut run = outcome(None, "", "");
    run.timed_out = true;
    assert!(matches!(
        ArchiveError::from_outcome("tar", &run),
        ArchiveError::Timeout(name) if name == "tar"
    ));
}

#[test]
fn cancellation_is_reported_as_cancelled() {
    let mut run = outcome(None, "", "");
    run.cancelled = true;
    assert!(matches!(
        ArchiveError::from_outcome("tar", &run),
        ArchiveError::Cancelled
    ));
}

#[test]
fn ordinary_failure_keeps_exit_code_and_stderr() {
    let run = outcome(Some(2), "", "tar: Cannot update compressed archives\n");
    match ArchiveError::from_outcome("tar", &run) {
        ArchiveError::HandlerFailed {
            handler,
            code,
            stderr,
        } => {
            assert_eq!(handler, "tar");
            assert_eq!(code, Some(2));
            assert_eq!(stderr, "tar: Cannot update compressed archives");
        }
        other => panic!("expected HandlerFailed, got {other:?}"),
    }
}

#[test]
fn failure_with_only_stdout_reports_its_last_lines() {
    let run = outcome(Some(2), "one\n\ntwo\nthree\n", "");
    match ArchiveError::from_outcome("7-Zip", &run) {
        ArchiveError::HandlerFailed { stderr, .. } => assert_eq!(stderr, "one\ntwo\nthree"),
        other => panic!("expected HandlerFailed, got {other:?}"),
    }
}

#[test]
fn ratio_is_packed_over_original_and_none_when_unknown() {
    assert_eq!(compression_ratio(Some(25), Some(100)), Some(0.25));
    assert_eq!(compression_ratio(Some(28), Some(2)), Some(14.0));
    assert_eq!(compression_ratio(None, Some(100)), None);
    assert_eq!(compression_ratio(Some(1), None), None);
    assert_eq!(compression_ratio(Some(1), Some(0)), None);
}

#[test]
fn ratio_text_for_the_column() {
    assert_eq!(format_ratio(Some(0.25)), "25.0%");
    assert_eq!(format_ratio(Some(1.0 / 3.0)), "33.3%");
    assert_eq!(format_ratio(None), "-");
}

#[test]
fn entry_ratio_uses_its_own_sizes() {
    let entry = ParsedEntry {
        path: "a".into(),
        size: Some(200),
        packed: Some(50),
        directory: false,
        encrypted: false,
    };
    assert_eq!(entry.ratio(), Some(0.25));
    let folder = ParsedEntry {
        path: "d".into(),
        size: None,
        packed: None,
        directory: true,
        encrypted: false,
    };
    assert_eq!(folder.ratio(), None);
}
