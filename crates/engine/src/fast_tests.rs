//! Unit tests for the Fast scan request paths and the one-file result format in `fast.rs`.

use super::*;

#[test]
fn drive_paths_become_raw_volume_names() {
    assert_eq!(
        raw_volume_name(Path::new("C:\\")).as_deref(),
        Some("//./C:")
    );
    assert_eq!(raw_volume_name(Path::new("w:/")).as_deref(), Some("//./W:"));
    assert_eq!(raw_volume_name(Path::new("/mnt")), None);
}

#[test]
fn only_drive_volumes_are_accepted_by_the_helper() {
    assert!(valid_volume("//./C:"));
    assert!(valid_volume("//./w:"));
    assert!(!valid_volume("//./C:\\Windows"));
    assert!(!valid_volume("C:"));
    assert!(!valid_volume("//./1:"));
}

#[test]
fn result_files_sit_beside_the_output() {
    let paths = FastPaths::for_this_run();
    assert_eq!(paths.started.with_extension("txt"), paths.output);
}

/// Paths for a test, in a new folder named like a real run folder.
fn test_paths() -> (PathBuf, FastPaths) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "{}-{nanos}{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let base = dir.join("result-1");
    let paths = FastPaths {
        id: 1,
        output: base.with_extension("txt"),
        started: base.with_extension("started"),
        progress: base.with_extension("progress"),
    };
    (dir, paths)
}

fn test_summary() -> VolumeSummary {
    VolumeSummary {
        volume: "//./Z:".to_string(),
        files: 2,
        directories: 1,
        logical: 10,
        physical: 16,
        complete: true,
        orphans: 0,
        bad_records: 0,
        read_secs: 0.5,
        total_secs: 0.75,
    }
}

#[test]
fn checkpoint_lines_survive_the_result_file() {
    let (dir, paths) = test_paths();
    let root = timberstat_filesystem::NewEntry::directory(
        std::ffi::OsString::from("root"),
        timberstat_filesystem::Metadata::default(),
    );
    let tree = FileTree::with_root(root);
    let mut file = std::fs::File::create(&paths.output).unwrap();
    save_result(&mut file, &test_summary(), &tree, Some((99, 123_456))).unwrap();
    let (summary, _, checkpoint) = read_result(&paths).unwrap();
    assert_eq!(summary.volume, "//./Z:");
    assert_eq!(checkpoint, Some((99, 123_456)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_result_file_round_trips_summary_and_tree() {
    let (dir, paths) = test_paths();
    let root = timberstat_filesystem::NewEntry::directory(
        std::ffi::OsString::from("root"),
        timberstat_filesystem::Metadata::default(),
    );
    let tree = FileTree::with_root(root);
    let mut file = std::fs::File::create(&paths.output).unwrap();
    save_result(&mut file, &test_summary(), &tree, None).unwrap();

    let (summary, read, checkpoint) = read_result(&paths).unwrap();
    assert_eq!(checkpoint, None);
    assert_eq!(summary.volume, "//./Z:");
    assert_eq!(summary.files, 2);
    assert!(summary.complete);
    let names: Vec<String> = read
        .attached_ids()
        .map(|id| {
            read.name(id)
                .unwrap_or(std::ffi::OsStr::new(""))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, vec!["root".to_string()]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn helper_error_line_is_returned_as_the_failure() {
    let (dir, paths) = test_paths();
    std::fs::write(&paths.output, "error=access denied on //./Z:\n").unwrap();
    assert_eq!(read_result(&paths).unwrap_err(), "access denied on //./Z:");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn answer_without_tree_marker_is_reported_incomplete() {
    let (dir, paths) = test_paths();
    std::fs::write(&paths.output, test_summary().to_text()).unwrap();
    assert_eq!(
        read_result(&paths).unwrap_err(),
        "the helper result was incomplete"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clear_removes_every_result_file() {
    let (dir, paths) = test_paths();
    for path in [&paths.output, &paths.started, &paths.progress] {
        std::fs::write(path, "x").unwrap();
    }
    paths.clear();
    assert!(!paths.output.exists());
    assert!(!paths.started.exists());
    assert!(!paths.progress.exists());
    // Clearing again, with nothing there, is not an error.
    paths.clear();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_answer_file_is_a_read_error() {
    let (dir, paths) = test_paths();
    let error = read_result(&paths).unwrap_err();
    assert!(
        error.starts_with("could not read the helper answer"),
        "{error}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn summary_that_does_not_parse_is_reported() {
    let (dir, paths) = test_paths();
    std::fs::write(&paths.output, format!("not a summary\n{TREE_MARKER}")).unwrap();
    assert_eq!(
        read_result(&paths).unwrap_err(),
        "the helper summary was incomplete"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tree_that_does_not_parse_is_reported() {
    let (dir, paths) = test_paths();
    let text = format!(
        "{}{TREE_MARKER}this is not a tree\n",
        test_summary().to_text()
    );
    std::fs::write(&paths.output, text).unwrap();
    let error = read_result(&paths).unwrap_err();
    assert!(
        error.starts_with("could not read the folder tree"),
        "{error}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn waiting_without_a_helper_fails_at_once() {
    let (dir, paths) = test_paths();
    assert_eq!(
        wait_for_output(&paths).unwrap_err(),
        "the elevated helper stopped before it answered"
    );
    std::fs::write(&paths.output, "").unwrap();
    assert!(wait_for_output(&paths).is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_helper_counts_as_exited() {
    assert!(helper_exited());
}

#[test]
fn stage_lines_round_trip_through_the_progress_file() {
    let (dir, paths) = test_paths();
    assert!(read_stage(&paths.progress).is_none(), "no file yet");

    std::fs::write(
        &paths.progress,
        stage_line(SummaryProgress::Reading { done: 3, total: 9 }),
    )
    .unwrap();
    assert!(matches!(
        read_stage(&paths.progress),
        Some(SummaryProgress::Reading { done: 3, total: 9 })
    ));

    std::fs::write(&paths.progress, stage_line(SummaryProgress::Building)).unwrap();
    assert!(matches!(
        read_stage(&paths.progress),
        Some(SummaryProgress::Building)
    ));

    for bad in ["", "7", "x 9", "7 y"] {
        std::fs::write(&paths.progress, bad).unwrap();
        assert!(read_stage(&paths.progress).is_none(), "{bad:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn requests_are_taken_once_and_need_two_lines() {
    let (dir, _paths) = test_paths();
    assert!(take_request(&dir).is_none(), "no request file");

    std::fs::write(dir.join("request"), "//./C:\n").unwrap();
    assert!(take_request(&dir).is_none(), "no output line");
    assert!(!dir.join("request").exists(), "the request is removed");

    std::fs::write(dir.join("request"), " //./C: \n 7 \n").unwrap();
    assert_eq!(take_request(&dir), Some(("//./C:".to_string(), 7, None)));
    std::fs::write(dir.join("request"), "//./C:\n7\nC:/cache/C.tscan\n").unwrap();
    assert_eq!(
        take_request(&dir),
        Some((
            "//./C:".to_string(),
            7,
            Some(PathBuf::from("C:/cache/C.tscan"))
        ))
    );
    assert!(take_request(&dir).is_none(), "taken only once");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn heartbeat_age_follows_the_alive_file() {
    let (dir, _paths) = test_paths();
    assert!(heartbeat_age(&dir).is_none());
    std::fs::write(dir.join("alive"), "").unwrap();
    assert!(heartbeat_age(&dir).unwrap() < Duration::from_secs(60));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn volume_letter_is_the_character_before_the_colon() {
    assert_eq!(volume_letter("//./C:"), 'C');
    assert_eq!(volume_letter(r"\\.\d:"), 'd');
    assert_eq!(volume_letter(":"), '?');
}

#[test]
fn service_without_a_folder_argument_exits_with_usage_code() {
    assert_eq!(service_main(&[]), 2);
}

#[test]
fn service_answers_an_invalid_request_and_stops_without_a_heartbeat() {
    let (dir, _paths) = test_paths();
    std::fs::write(dir.join("request"), "C:\\Windows\n7\n").unwrap();
    assert_eq!(service_main(&[dir.display().to_string()]), 0);
    assert!(!dir.exists(), "the helper removes its folder when it stops");
}

#[test]
fn a_request_cannot_name_the_file_the_helper_writes() {
    let (dir, _paths) = test_paths();
    let outside = std::env::temp_dir().join(format!(
        "timberstat-fast-test-{}-outside.txt",
        std::process::id()
    ));
    std::fs::write(
        dir.join("request"),
        format!("C:\\Windows\n{}\n", outside.display()),
    )
    .unwrap();
    assert_eq!(service_main(&[dir.display().to_string()]), 0);
    assert!(!outside.exists(), "nothing is written outside the folder");
}

#[test]
fn service_refuses_folders_that_are_not_run_folders_and_leaves_them_alone() {
    let (dir, _paths) = test_paths();
    // Not named like a run folder.
    let other = dir.join("Program");
    std::fs::create_dir(&other).unwrap();
    assert_eq!(service_main(&[other.display().to_string()]), 2);
    assert!(other.is_dir());
    // Named like one, but holding someone else's file.
    let used = dir.join("12-34");
    std::fs::create_dir(&used).unwrap();
    std::fs::write(used.join("important.cfg"), "keep").unwrap();
    assert_eq!(service_main(&[used.display().to_string()]), 2);
    assert_eq!(
        std::fs::read_to_string(used.join("important.cfg")).unwrap(),
        "keep"
    );
    assert_eq!(std::fs::read_dir(&used).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn service_refuses_a_junction_and_does_not_write_through_it() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let (dir, _paths) = test_paths();
    let (target, link) = (dir.join("1-1"), dir.join("2-2"));
    std::fs::create_dir(&target).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    assert_eq!(service_main(&[link.display().to_string()]), 2);
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    std::fs::remove_dir(&link).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_answer_never_opens_a_file_that_is_already_there() {
    let (dir, paths) = test_paths();
    std::fs::write(dir.join("result-1.writing"), "planted").unwrap();
    let folder = open_run_folder(&dir).unwrap();
    assert_eq!(answer_request(&folder, "not-a-volume", 1, None), 3);
    assert!(!paths.output.exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("result-1.writing")).unwrap(),
        "planted"
    );
    drop(folder);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn service_writes_the_invalid_request_error_while_the_window_is_alive() {
    let (dir, _paths) = test_paths();
    let output = dir.join("result-8.txt");
    let watcher_dir = dir.clone();
    let watcher_output = output.clone();
    // Keep the heartbeat fresh until the answer appears, then let it go stale.
    let watcher = std::thread::spawn(move || {
        let started = Instant::now();
        let mut answer = None;
        while started.elapsed() < Duration::from_secs(20) {
            let _ = std::fs::write(watcher_dir.join("alive"), "");
            if let Ok(text) = std::fs::read_to_string(&watcher_output) {
                answer = Some(text);
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_file(watcher_dir.join("alive"));
        answer
    });
    std::fs::write(dir.join("alive"), "").unwrap();
    std::fs::write(dir.join("request"), "not-a-volume\n8\n").unwrap();
    assert_eq!(service_main(&[dir.display().to_string()]), 0);
    assert_eq!(
        watcher.join().unwrap().as_deref(),
        Some("error=the request was not valid\n")
    );
}

#[test]
fn helper_writes_an_error_answer_when_the_volume_cannot_be_read() {
    // A drive letter with no drive behind it.
    let Some(letter) = ('D'..='Z').find(|l| !Path::new(&format!("{l}:\\")).exists()) else {
        return;
    };
    let (dir, paths) = test_paths();
    let folder = open_run_folder(&dir).unwrap();
    let code = answer_request(&folder, &format!("//./{letter}:"), 1, None);
    assert_eq!(code, 0, "an error answer is still an answer");
    assert!(paths.started.exists(), "started is written first");
    let answer = std::fs::read_to_string(&paths.output).unwrap();
    assert!(answer.starts_with("error="), "{answer}");
    assert_eq!(answer.lines().count(), 1, "one line, newlines flattened");
    drop(folder);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_save_becomes_the_answer() {
    let (dir, paths) = test_paths();
    let folder = open_run_folder(&dir).unwrap();
    let code = save_answer(&folder, 1, |file| {
        file.write_all(b"half an answer that must not stay")?;
        Err(std::io::Error::other("disk full"))
    });
    assert_eq!(code, 0);
    assert_eq!(
        read_result(&paths).unwrap_err(),
        "could not save the result: disk full"
    );
    drop(folder);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn drive_journal_reports_errors_for_an_unknown_drive() {
    use timberstat_ntfs::ChangeJournal;
    let mut journal = DriveJournal {
        letter: '?',
        ignore: 0,
    };
    assert!(journal.position().is_err());
    let from = timberstat_ntfs::JournalPosition {
        journal_id: 0,
        next_usn: 0,
    };
    assert!(journal.count_changes(from).is_err());
}
