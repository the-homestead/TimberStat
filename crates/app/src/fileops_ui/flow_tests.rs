//! The copy, move, rename, create and delete dialogs driven step by step over a scanned
//! temp folder, drawing the window after every step. Every path is inside the test's own
//! temp folder.

use std::path::PathBuf;

use gpui_kit::{Entity, TestAppContext};

use crate::shell::Shell;
use crate::shell::render_tests::{load, new_shell, node, open, settle, with_window};

/// The scanned root of the fixture, as the shell resolves it.
pub(super) fn root_of(shell: &Entity<Shell>, cx: &mut TestAppContext) -> PathBuf {
    cx.read(|cx| shell.read(cx).scan_root.clone().expect("scan root"))
}

#[gpui_kit::test]
fn copy_move_rename_and_delete_run_through_their_dialogs(cx: &mut TestAppContext) {
    use super::transfer::TransferKindUi;
    use timberstat_fileops::{Collision, DeleteMode};

    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    settle(cx, window);
    let root = root_of(&shell, cx);
    let a = node(&shell, cx, "docs/a.txt");

    // Copy: no destination, a relative one, then a real folder.
    with_window(cx, window, &shell, |s, _, cx| {
        s.begin_transfer(a, TransferKindUi::Copy, cx)
    });
    with_window(cx, window, &shell, |s, _, cx| s.preview_transfer(cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.transfer.dest_text = "relative".into();
        s.preview_transfer(cx);
    });
    let media = root.join("media").display().to_string();
    with_window(cx, window, &shell, |s, _, cx| {
        s.transfer.dest_text = media.clone();
        s.preview_transfer(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| s.back_to_transfer_edit(cx));
    with_window(cx, window, &shell, |s, _, cx| s.preview_transfer(cx));
    with_window(cx, window, &shell, |s, _, cx| s.run_transfer(cx));
    assert!(root.join("media/a.txt").is_file(), "the copy landed");
    with_window(cx, window, &shell, |s, _, cx| s.close_transfer(cx));

    // Copy again onto the taken name: replace asks first, rename uses the typed name.
    for policy in [Collision::Overwrite, Collision::Rename, Collision::KeepBoth] {
        with_window(cx, window, &shell, |s, _, cx| {
            s.begin_transfer(a, TransferKindUi::Copy, cx)
        });
        with_window(cx, window, &shell, |s, _, cx| {
            s.transfer.dest_text = media.clone();
            s.transfer.name_text = "typed.txt".into();
            s.set_transfer_collision(policy, cx);
            s.preview_transfer(cx);
        });
        with_window(cx, window, &shell, |s, _, cx| s.run_transfer(cx));
        with_window(cx, window, &shell, |s, _, cx| s.close_transfer(cx));
    }
    assert!(root.join("media/typed.txt").is_file());
    assert!(root.join("media/a (2).txt").is_file());

    // A destination that is not there ends in the error step.
    with_window(cx, window, &shell, |s, _, cx| {
        s.begin_transfer(a, TransferKindUi::Move, cx)
    });
    let missing = root.join("no-such-folder").display().to_string();
    with_window(cx, window, &shell, |s, _, cx| {
        s.transfer.dest_text = missing.clone();
        s.preview_transfer(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| s.close_transfer(cx));

    // Move a file into another folder.
    let song = node(&shell, cx, "media/song.mp3");
    let docs_path = root.join("docs").display().to_string();
    with_window(cx, window, &shell, |s, _, cx| {
        s.begin_transfer(song, TransferKindUi::Move, cx)
    });
    with_window(cx, window, &shell, |s, _, cx| {
        s.transfer.dest_text = docs_path.clone();
        s.preview_transfer(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| s.run_transfer(cx));
    with_window(cx, window, &shell, |s, _, cx| s.close_transfer(cx));
    assert!(root.join("docs/song.mp3").is_file());

    // Rename: an invalid name, a free name, then a taken one replaced.
    let notes = node(&shell, cx, "docs/notes.md");
    with_window(cx, window, &shell, |s, _, cx| s.begin_rename(notes, cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.rename.name_text = "bad/name".into();
        s.submit_rename(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| {
        s.rename.name_text = "renamed.md".into();
        s.submit_rename(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| s.close_rename(cx));
    assert!(root.join("docs/renamed.md").is_file());
    let renamed = node(&shell, cx, "docs/renamed.md");
    with_window(cx, window, &shell, |s, _, cx| s.begin_rename(renamed, cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.rename.name_text = "a.txt".into();
        s.submit_rename(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| s.back_to_rename_edit(cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.set_rename_collision(Collision::Overwrite, cx);
        s.submit_rename(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| s.replace_rename(cx));
    with_window(cx, window, &shell, |s, _, cx| s.close_rename(cx));

    // New folder and file, duplicate, cut and paste.
    let docs = node(&shell, cx, "docs");
    let code = node(&shell, cx, "code");
    with_window(cx, window, &shell, |s, _, cx| s.new_entry(docs, true, cx));
    with_window(cx, window, &shell, |s, _, cx| s.new_entry(docs, false, cx));
    let report = node(&shell, cx, "docs/report.pdf");
    with_window(cx, window, &shell, |s, _, cx| s.duplicate_node(report, cx));
    with_window(cx, window, &shell, |s, _, cx| s.cut_node(report, cx));
    with_window(cx, window, &shell, |s, _, cx| s.paste_into(code, cx));
    with_window(cx, window, &shell, |s, _, cx| s.preview_transfer(cx));
    with_window(cx, window, &shell, |s, _, cx| s.run_transfer(cx));
    with_window(cx, window, &shell, |s, _, cx| s.close_transfer(cx));
    assert!(root.join("code/report.pdf").is_file());

    // Permanent delete: the preview, the typed step, a wrong phrase, then the right one.
    let photo = node(&shell, cx, "media/photo.jpg");
    with_window(cx, window, &shell, |s, _, cx| {
        s.begin_delete(photo, DeleteMode::Permanent, cx)
    });
    with_window(cx, window, &shell, |s, _, cx| s.review_delete(cx));
    with_window(cx, window, &shell, |s, _, cx| s.back_to_delete_preview(cx));
    with_window(cx, window, &shell, |s, _, cx| s.review_delete(cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.delete.type_confirmation("wrong");
        s.confirm_delete(cx);
    });
    with_window(cx, window, &shell, |s, _, cx| {
        s.delete.type_confirmation("photo.jpg");
        s.confirm_delete(cx);
    });
    assert!(!root.join("media/photo.jpg").exists());
    // The result sits in a corner card: nothing is blocked, and it opens into the full report.
    cx.read(|cx| {
        let s = shell.read(cx);
        assert!(!s.delete.is_closed() && !s.delete.is_modal() && !s.is_busy());
    });
    for corner in timberstat_core::config::CardCorner::ALL {
        with_window(cx, window, &shell, |s, _, cx| {
            s.delete_card_corner = corner;
            cx.notify();
        });
    }
    with_window(cx, window, &shell, |s, _, cx| s.show_delete_details(cx));
    cx.read(|cx| assert!(shell.read(cx).delete.is_modal() && shell.read(cx).is_busy()));
    with_window(cx, window, &shell, |s, _, cx| s.close_delete(cx));
    // A cancelled delete preview leaves everything.
    let clip = node(&shell, cx, "media/clip.mp4");
    with_window(cx, window, &shell, |s, _, cx| {
        s.begin_delete(clip, DeleteMode::Permanent, cx)
    });
    with_window(cx, window, &shell, |s, _, cx| s.cancel_delete(cx));
    with_window(cx, window, &shell, |s, _, cx| s.close_delete(cx));
    assert!(root.join("media/clip.mp4").exists());
}
