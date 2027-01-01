//! Starting the app on a folder named on the command line.

use gpui_kit::TestAppContext;

use super::Phase;
use super::render_tests::{fixture, new_shell};

#[gpui_kit::test]
fn a_folder_given_at_start_is_scanned(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let tmp = tempfile::tempdir().unwrap();
    fixture(tmp.path());
    let root = tmp.path().to_path_buf();

    shell.update(cx, |shell, cx| shell.open_start_folder(root.clone(), cx));
    cx.run_until_parked();

    cx.read(|cx| {
        let shell = shell.read(cx);
        assert_eq!(shell.scan_root.as_deref(), Some(root.as_path()));
        assert!(shell.tree.is_some(), "the folder was walked");
    });
}

#[gpui_kit::test]
fn a_path_that_is_not_a_folder_is_reported(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("gone");

    shell.update(cx, |shell, cx| shell.open_start_folder(missing.clone(), cx));

    cx.read(|cx| {
        let shell = shell.read(cx);
        assert!(shell.tree.is_none());
        let Phase::Failed { drive, message } = &shell.phase else {
            panic!("expected a failure notice");
        };
        assert_eq!(drive, &missing.display().to_string());
        assert!(message.contains("not a folder"), "{message}");
    });
}
