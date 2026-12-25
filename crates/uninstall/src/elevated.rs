//! Removals that need administrator rights: registry keys under HKLM, and files or folders under
//! Program Files that the normal user cannot delete.
//!
//! The app starts a copy of itself elevated through the Windows consent prompt (`runas`), with
//! one `--registry-helper` argument per item. The elevated copy performs each removal with the
//! same checks and backups as the normal path, then writes one JSON result file. Nothing else runs
//! elevated. Arguments are hex-encoded so no quoting can break the command line.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use timberstat_diskprobe::helper_folder::HelperFolder;

use crate::app::Hive;
use crate::remove::{RegError, check_registry_key, delete_registry};
use crate::safety::{Roots, check_deletable};

/// One removal to run elevated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    Registry {
        hive: Hive,
        key: String,
        value: Option<String>,
    },
    File(PathBuf),
}

/// The helper's answer for one item, in the order they were sent.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
struct HelperResult {
    ok: bool,
    error: String,
}

/// Argument for the helper flag that starts the elevated run.
pub const HELPER_FLAG: &str = "--registry-helper";

/// Longest time the app waits for the elevated run before it reports failure.
const WAIT_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Runs the given removals through one elevated run. Returns one result per item, with its label.
/// Nothing runs when Windows refuses the prompt.
pub fn delete_elevated(
    items: &[(String, Work)],
    backup: &Path,
) -> Vec<(String, Result<(), String>)> {
    let fail_all = |reason: String| {
        items
            .iter()
            .map(|(label, _)| (label.clone(), Err(reason.clone())))
            .collect()
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return fail_all(format!("could not find TimberStat: {error}")),
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if std::fs::create_dir_all(backup).is_err() {
        return fail_all("could not create the backup folder".to_string());
    }
    let result_file = backup.join(format!("elevated-{stamp}.json"));
    let mut arguments = format!(
        "{HELPER_FLAG} \"{}\" \"{}\"",
        result_file.display(),
        backup.display()
    );
    for (_, work) in items {
        arguments.push(' ');
        arguments.push_str(&encode(&item_text(work)));
    }

    let elevated = match timberstat_diskprobe::elevate::launch(&exe, &arguments) {
        Ok(elevated) => elevated,
        Err(timberstat_diskprobe::elevate::LaunchError::Declined) => {
            return fail_all(
                "Administrator permission was declined, so this item was kept.".to_string(),
            );
        }
        Err(timberstat_diskprobe::elevate::LaunchError::Failed(code)) => {
            return fail_all(format!(
                "could not start with administrator rights (error {code})"
            ));
        }
    };
    let started = Instant::now();
    while !elevated.has_exited() {
        if started.elapsed() > WAIT_LIMIT {
            return fail_all("the administrator run did not finish in time".to_string());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    drop(elevated);

    let answers: Vec<HelperResult> = std::fs::read_to_string(&result_file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let _ = std::fs::remove_file(&result_file);
    items
        .iter()
        .enumerate()
        .map(|(index, (label, _))| {
            let result = match answers.get(index) {
                Some(answer) if answer.ok => Ok(()),
                Some(answer) => Err(answer.error.clone()),
                None => Err("the administrator run gave no result for this item".to_string()),
            };
            (label.clone(), result)
        })
        .collect()
}

/// The elevated copy's entry point: `--registry-helper <result.json> <backup dir> <item>...`.
/// Performs each removal with the same checks and backups as the normal path, then writes the
/// results. The backup folder belongs to the normal user, so it is held open and the result is a
/// new file directly inside it. Returns the process exit code.
pub fn helper_main(args: &[String]) -> i32 {
    let [result_file, backup, items @ ..] = args else {
        return 2;
    };
    let result_file = PathBuf::from(result_file);
    let Some(result_name) = result_file
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.starts_with("elevated-") && name.ends_with(".json"))
    else {
        return 2;
    };
    if result_file.parent() != Some(Path::new(backup)) {
        return 2;
    }
    // Nothing is deleted unless the answer can be left where the app looks for it.
    let Ok(folder) = HelperFolder::open(Path::new(backup)) else {
        return 1;
    };
    let Ok(mut answer_file) = folder.create(result_name) else {
        return 1;
    };
    let roots = Roots::from_env();

    let answers: Vec<HelperResult> = items
        .iter()
        .map(|encoded| {
            let outcome = decode(encoded)
                .ok_or_else(|| "the argument was not valid".to_string())
                .and_then(|text| parse_work(&text))
                .and_then(|work| run_work(&work, &roots, folder.path()));
            match outcome {
                Ok(()) => HelperResult {
                    ok: true,
                    error: String::new(),
                },
                Err(error) => HelperResult { ok: false, error },
            }
        })
        .collect();

    match serde_json::to_string(&answers) {
        Ok(json) => match answer_file.write_all(json.as_bytes()) {
            Ok(()) => 0,
            Err(_) => 1,
        },
        Err(_) => 1,
    }
}

fn run_work(work: &Work, roots: &Roots, backup: &Path) -> Result<(), String> {
    match work {
        Work::Registry { hive, key, value } => {
            let checked = check_registry_key(key, value.as_deref()).map_err(RegError::Other);
            checked
                .and_then(|()| delete_registry(*hive, key, value.as_deref(), backup))
                .map_err(|error| match error {
                    RegError::Denied => {
                        "Windows refused, even with administrator rights.".to_string()
                    }
                    RegError::Other(text) => text,
                })
        }
        Work::File(path) => check_deletable(path, roots)
            .and_then(|()| trash::delete(path).map_err(|error| error.to_string())),
    }
}

/// `R|HKLM|key|value` or `F|path`. The value and path keep any `|` that follows.
fn item_text(work: &Work) -> String {
    match work {
        Work::Registry { hive, key, value } => {
            let code = match hive {
                Hive::LocalMachine => "HKLM",
                Hive::CurrentUser => "HKCU",
            };
            format!("R|{code}|{key}|{}", value.as_deref().unwrap_or(""))
        }
        Work::File(path) => format!("F|{}", path.display()),
    }
}

fn parse_work(text: &str) -> Result<Work, String> {
    let invalid = || "the argument was not valid".to_string();
    let (kind, rest) = text.split_once('|').ok_or_else(invalid)?;
    match kind {
        "F" => Ok(Work::File(PathBuf::from(rest))),
        "R" => {
            let parts: Vec<&str> = rest.splitn(3, '|').collect();
            let [hive_code, key, value] = parts.as_slice() else {
                return Err(invalid());
            };
            let hive = match *hive_code {
                "HKLM" => Hive::LocalMachine,
                "HKCU" => Hive::CurrentUser,
                _ => return Err("unknown registry hive".to_string()),
            };
            Ok(Work::Registry {
                hive,
                key: (*key).to_string(),
                value: (!value.is_empty()).then(|| (*value).to_string()),
            })
        }
        _ => Err(invalid()),
    }
}

/// Lowercase hex of the UTF-8 bytes. Only `[0-9a-f]` reaches the command line.
fn encode(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn decode(hex: &str) -> Option<String> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_text() {
        let text = r"R|HKLM|SOFTWARE\Acme Corp\Widget|Run value";
        assert_eq!(decode(&encode(text)).as_deref(), Some(text));
    }

    #[test]
    fn hex_rejects_odd_or_non_hex_input() {
        assert!(decode("abc").is_none());
        assert!(decode("zz").is_none());
    }

    #[test]
    fn work_round_trips_through_its_text_form() {
        let registry = Work::Registry {
            hive: Hive::LocalMachine,
            key: r"SOFTWARE\Acme\Widget".to_string(),
            value: Some("Run|value".to_string()),
        };
        assert_eq!(parse_work(&item_text(&registry)), Ok(registry));
        let file = Work::File(PathBuf::from(r"C:\Program Files\AutoClaw"));
        assert_eq!(parse_work(&item_text(&file)), Ok(file));
    }

    #[test]
    fn helper_refuses_a_result_file_that_is_not_json() {
        assert_eq!(helper_main(&["x.txt".into(), "b".into()]), 2);
        assert_eq!(helper_main(&[]), 2);
    }

    #[test]
    fn helper_reports_bad_items_and_protected_paths_without_deleting() {
        let dir = tempfile::tempdir().unwrap();
        let result = dir.path().join("elevated-1.json");
        let code = helper_main(&[
            result.display().to_string(),
            dir.path().display().to_string(),
            encode("R|HKXX|SOFTWARE\\Acme\\Widget|"),
            encode("R|HKLM|SOFTWARE|"),
            encode(r"F|C:\Windows"),
            "zz".into(),
        ]);
        assert_eq!(code, 0);
        let answers: Vec<HelperResult> =
            serde_json::from_str(&std::fs::read_to_string(&result).unwrap()).unwrap();
        assert_eq!(answers.len(), 4);
        assert!(answers.iter().all(|a| !a.ok));
    }

    #[test]
    fn malformed_item_text_is_refused() {
        assert!(parse_work("no separator").is_err());
        assert!(parse_work("X|anything").is_err());
        assert!(
            parse_work(r"R|HKLM|SOFTWARE\Acme").is_err(),
            "value part missing"
        );
        assert_eq!(
            parse_work(r"R|HKZZ|SOFTWARE\Acme|"),
            Err("unknown registry hive".to_string())
        );
        assert_eq!(
            parse_work(r"R|HKCU|SOFTWARE\Acme|"),
            Ok(Work::Registry {
                hive: Hive::CurrentUser,
                key: r"SOFTWARE\Acme".to_string(),
                value: None,
            })
        );
    }

    #[test]
    fn helper_deletes_nothing_when_it_cannot_write_its_results() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("timberstat-test-kept.txt");
        std::fs::write(&file, "x").unwrap();
        let item = encode(&item_text(&Work::File(file.clone())));
        let run = |result: &Path, backup: &Path| {
            helper_main(&[
                result.display().to_string(),
                backup.display().to_string(),
                item.clone(),
            ])
        };
        let missing = dir.path().join("missing");
        assert_eq!(run(&missing.join("elevated-1.json"), &missing), 1);
        // The result must sit directly in the backup folder.
        assert_eq!(run(&missing.join("elevated-1.json"), dir.path()), 2);
        // A file that is already there is not opened.
        let planted = dir.path().join("elevated-1.json");
        std::fs::write(&planted, "planted").unwrap();
        assert_eq!(run(&planted, dir.path()), 1);
        assert_eq!(std::fs::read_to_string(&planted).unwrap(), "planted");
        assert!(file.exists());
    }

    #[test]
    fn nothing_is_launched_when_the_backup_folder_cannot_be_made() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a-file");
        std::fs::write(&file, "").unwrap();
        let items = vec![("Widget".to_string(), Work::File(dir.path().join("Widget")))];
        let results = delete_elevated(&items, &file.join("backups"));
        assert_eq!(
            results,
            vec![(
                "Widget".to_string(),
                Err("could not create the backup folder".to_string())
            )]
        );
    }

    #[test]
    fn helper_removes_files_it_may_delete() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("timberstat-test-elevated.txt");
        std::fs::write(&file, "x").unwrap();
        let result = dir.path().join("elevated-1.json");
        let code = helper_main(&[
            result.display().to_string(),
            dir.path().display().to_string(),
            encode(&item_text(&Work::File(file.clone()))),
        ]);
        assert_eq!(code, 0);
        let answers: Vec<HelperResult> =
            serde_json::from_str(&std::fs::read_to_string(&result).unwrap()).unwrap();
        assert_eq!(
            answers,
            vec![HelperResult {
                ok: true,
                error: String::new()
            }]
        );
        assert!(!file.exists());
    }

    #[cfg(windows)]
    #[test]
    fn helper_removes_registry_keys_with_a_backup() {
        use crate::test_registry::{KeyGuard, key_exists, unique};
        let key = KeyGuard::create(&format!(r"SOFTWARE\{}\Widget", unique("Elevated")));
        let _parent = KeyGuard::create(key.path.rsplit_once('\\').unwrap().0);
        let dir = tempfile::tempdir().unwrap();
        let result = dir.path().join("elevated-1.json");
        let work = Work::Registry {
            hive: Hive::CurrentUser,
            key: key.path.clone(),
            value: None,
        };
        let code = helper_main(&[
            result.display().to_string(),
            dir.path().display().to_string(),
            encode(&item_text(&work)),
        ]);
        assert_eq!(code, 0);
        let answers: Vec<HelperResult> =
            serde_json::from_str(&std::fs::read_to_string(&result).unwrap()).unwrap();
        assert!(answers[0].ok, "{answers:?}");
        assert!(!key_exists(&key.path));
    }
}
