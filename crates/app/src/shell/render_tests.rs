//! Draws the whole window over a real scanned folder, in every view and dialog. Every test
//! shell keeps its settings, saved scans and logs in one temp folder for the test process
//! (see [`isolate_user_files`]), and the release check is switched off.

use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, Window, WindowBounds,
    WindowOptions, point, px, size,
};
use timberstat_core::config::{AppConfig, ColorMode, LegendPosition};
use timberstat_core::workspace::WidgetKind;
use timberstat_filesystem::{EntryKind, FileTree, NodeId};
use timberstat_scanner::{CancelToken, FileSystemScanner, GenericScanner, ScanOptions};

use super::{ChartConfig, ScanSettings, Shell, ShellStart};
use crate::explore::Basis;
use crate::history;
use timberstat_scan_history::ScanMethod as HistoryMethod;

/// Points every per-user file of this test process at one temp folder, before any shell
/// reads a path, so no test reads or writes the user's real config, workspaces or scans.
pub(super) fn isolate_user_files() {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| tempfile::tempdir().unwrap().keep());
    assert!(timberstat_core::paths::override_data_root(root.clone()));
}

/// A folder with documents, media, a duplicate pair, a deep chain and developer caches.
pub(super) fn fixture(root: &Path) {
    let files: &[(&str, usize)] = &[
        ("docs/a.txt", 1_000),
        ("docs/copy-of-a.txt", 1_000),
        ("docs/notes.md", 300),
        ("docs/report.pdf", 7_000),
        ("media/photo.jpg", 5_000),
        ("media/clip.mp4", 20_000),
        ("media/song.mp3", 9_000),
        ("code/app/src/main.rs", 400),
        ("code/app/Cargo.toml", 120),
        ("code/app/target/debug/app.exe", 30_000),
        ("code/web/package.json", 80),
        ("code/web/node_modules/left-pad/index.js", 200),
        ("deep/l1/l2/l3/l4/l5/bottom.bin", 2_000),
        ("empty.dat", 0),
        ("README", 50),
    ];
    for (rel, len) in files {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // The duplicate pair shares bytes; everything else differs.
        let byte = if rel.contains("a.txt") {
            b'a'
        } else {
            rel.len() as u8
        };
        fs::write(&path, vec![byte; *len]).unwrap();
    }
    fs::create_dir_all(root.join("empty-folder")).unwrap();
}

pub(super) fn scan(root: &Path) -> FileTree {
    GenericScanner
        .scan(
            root,
            &ScanOptions::default(),
            &CancelToken::new(),
            &mut |_| {},
        )
        .expect("scan fixture")
        .tree
}

pub(super) fn new_shell(cx: &mut TestAppContext) -> Entity<Shell> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.bind_keys(super::keymap::bindings(&Default::default(), cx));
    });
    cx.new(|cx| {
        let config = AppConfig::default();
        let mut shell = Shell::new(
            Vec::new(),
            PathBuf::new(),
            config.workspace.clone().unwrap_or_default(),
            config.ui_scale,
            config.drive_modes.clone(),
            ChartConfig {
                sunburst_rings: config.sunburst_rings,
                treemap_depth: config.treemap_depth,
                relayout: config.relayout,
            },
            ShellStart {
                treemap_colors: Default::default(),
                scan: ScanSettings::default(),
                key_focus: cx.focus_handle(),
                saved_searches: Vec::new(),
                search_history: vec!["ext:txt".into()],
                bookmarks: Vec::new(),
                recent_locations: Vec::new(),
                reduced_motion: config.reduced_motion,
                debug_logging: config.debug_logging,
                color_mode: config.color_mode,
                treemap_legend: config.treemap_legend,
                delete_card_corner: config.delete_card_corner,
                shortcuts: config.shortcuts.clone(),
                tree_column_widths: config.tree_column_widths.clone(),
                tree_column_visibility: config.tree_column_visibility.clone(),
                keep_last_scan: false,
            },
        );
        shell.update.skip_check();
        shell
    })
}

/// A window drawing `shell`, the size the app opens at.
pub(super) fn open(cx: &mut TestAppContext, shell: &Entity<Shell>) -> AnyWindowHandle {
    let shell = shell.clone();
    cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(0.0), px(0.0)),
                    size: size(px(1400.0), px(900.0)),
                })),
                ..Default::default()
            },
            cx,
            move |_, _| shell,
        )
        .expect("open test window")
        .0
    })
}

/// Draws one frame, lets background work finish, and draws again.
pub(super) fn settle(cx: &mut TestAppContext, window: AnyWindowHandle) {
    draw(cx, window);
    cx.run_until_parked();
    draw(cx, window);
}

pub(super) fn draw(cx: &mut TestAppContext, window: AnyWindowHandle) {
    cx.update_window(window, |_, window: &mut Window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .unwrap();
}

/// Scans a fresh fixture into `shell` as a reopened scan. Returns the temp folder.
pub(super) fn load(cx: &mut TestAppContext, shell: &Entity<Shell>) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fixture(&root);
    let tree = scan(&root);
    let provenance = history::new_provenance(HistoryMethod::GenericTraversal, &root);
    shell.update(cx, |shell, cx| {
        let summary = history::summary_for_tree(&tree, &provenance);
        shell.clear_tree();
        shell.install_tree(tree, root.clone(), provenance, cx);
        shell.phase = super::Phase::Walked(summary);
    });
    tmp
}

pub(super) fn node(shell: &Entity<Shell>, cx: &mut TestAppContext, rel: &str) -> NodeId {
    cx.read(|cx| {
        let files = shell.read(cx).tree.clone().expect("tree");
        files
            .attached_ids()
            .find(|id| files.path_of(*id).is_some_and(|path| path.ends_with(rel)))
            .unwrap_or_else(|| panic!("no node {rel}"))
    })
}

/// Shows every widget at once, in memory only.
pub(super) fn show_everything(shell: &Entity<Shell>, cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        for kind in WidgetKind::ALL {
            shell.layout.show(kind);
        }
        cx.notify();
    });
}

#[gpui_kit::test]
fn an_empty_window_draws(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    show_everything(&shell, cx);
    settle(cx, window);
}

#[gpui_kit::test]
fn every_widget_draws_over_a_scan(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    show_everything(&shell, cx);
    settle(cx, window);

    for basis in [Basis::Allocated, Basis::Logical] {
        for mode in [ColorMode::Age, ColorMode::Folder, ColorMode::Kind] {
            shell.update(cx, |shell, cx| {
                shell.set_basis(basis, cx);
                shell.color_mode = mode;
                cx.notify();
            });
            settle(cx, window);
        }
    }
    for position in LegendPosition::ALL {
        shell.update(cx, |shell, cx| {
            shell.treemap_legend = position;
            cx.notify();
        });
        settle(cx, window);
    }
    for step in [3, -3, 0] {
        shell.update(cx, |shell, cx| {
            shell.reset_zoom(cx);
            shell.zoom_by(step, cx);
        });
        settle(cx, window);
    }

    let docs = node(&shell, cx, "docs");
    let file = node(&shell, cx, "docs/a.txt");
    shell.update(cx, |shell, cx| {
        shell.tree_select(docs, cx);
        shell.tree_select(file, cx);
        shell.click_node(docs, 2, cx);
    });
    settle(cx, window);
    shell.update(cx, |shell, cx| {
        shell.focus_up(cx);
        shell.open_menu(file, point(px(300.0), px(300.0)), cx);
    });
    settle(cx, window);
    shell.update(cx, |shell, cx| shell.close_menu(cx));

    for text in [
        "ext:txt",
        "size:>1kb",
        "path:media",
        "nothing-matches-this",
        "",
    ] {
        shell.update(cx, |shell, cx| {
            shell.query = shell.requery(text);
            shell.refresh_tree_state(cx);
            cx.notify();
        });
        settle(cx, window);
    }
    shell.update(cx, |shell, cx| shell.refresh_view(cx));
    settle(cx, window);
    let kinds = cx.read(|cx| {
        let files = shell.read(cx).tree.clone().unwrap();
        files
            .attached_ids()
            .filter_map(|id| files.node(id).map(|n| n.kind()))
            .filter(|kind| *kind == EntryKind::File)
            .count()
    });
    assert!(kinds >= 10);
}

/// Runs `f` with the window, then draws until background work is done.
pub(super) fn with_window(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    f: impl FnOnce(&mut Shell, &mut Window, &mut gpui_kit::Context<Shell>),
) {
    let shell = shell.clone();
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| f(shell, window, cx));
    })
    .unwrap();
    settle(cx, window);
}

/// Presses and releases one key in the window, then draws.
pub(super) fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &'static str) {
    let keystroke = gpui_kit::Keystroke::parse(key).unwrap();
    cx.update_window(window, |_, window, cx| {
        window.dispatch_keystroke(keystroke.clone(), cx);
        window.dispatch_event(
            gpui_kit::PlatformInput::KeyUp(gpui_kit::KeyUpEvent { keystroke }),
            cx,
        );
    })
    .unwrap();
    settle(cx, window);
}

pub(super) fn close_dialogs(cx: &mut TestAppContext, window: AnyWindowHandle) {
    #[allow(
        unused_imports,
        reason = "brings the dialog methods on Window into scope"
    )]
    use gpui_kit::component::*;
    for _ in 0..3 {
        cx.update_window(window, |_, window, cx| window.close_dialog(cx))
            .unwrap();
    }
    settle(cx, window);
}

#[gpui_kit::test]
fn dialogs_and_overlays_draw(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    settle(cx, window);
    let file = node(&shell, cx, "docs/a.txt");
    let docs = node(&shell, cx, "docs");

    with_window(cx, window, &shell, |s, w, cx| s.open_command_palette(w, cx));
    close_dialogs(cx, window);
    with_window(cx, window, &shell, |s, w, cx| {
        s.open_places(w, cx);
    });
    close_dialogs(cx, window);
    with_window(cx, window, &shell, |s, _, cx| s.toggle_searches_menu(cx));
    with_window(cx, window, &shell, |s, _, cx| s.toggle_searches_menu(cx));
    use super::settings::{
        PAGE_APPEARANCE, PAGE_CHARTS, PAGE_DIAGNOSTICS, PAGE_FILTERS, PAGE_SHORTCUTS, PAGE_THEMES,
        PAGE_TREEMAP_COLORS,
    };
    for page in [
        PAGE_APPEARANCE,
        PAGE_THEMES,
        PAGE_TREEMAP_COLORS,
        PAGE_CHARTS,
        PAGE_FILTERS,
        PAGE_SHORTCUTS,
        PAGE_DIAGNOSTICS,
    ] {
        with_window(cx, window, &shell, |s, w, cx| {
            s.open_settings_at(page, w, cx)
        });
        close_dialogs(cx, window);
    }
    with_window(cx, window, &shell, |s, w, cx| s.open_shortcuts(w, cx));
    close_dialogs(cx, window);
    with_window(cx, window, &shell, |s, w, cx| s.open_import_dialog(w, cx));
    close_dialogs(cx, window);
    with_window(cx, window, &shell, |s, w, cx| {
        s.open_manage_workspaces(w, cx)
    });
    close_dialogs(cx, window);
    with_window(cx, window, &shell, |s, w, cx| s.open_scan_history(w, cx));
    close_dialogs(cx, window);

    with_window(cx, window, &shell, |s, _, cx| s.toggle_mark(file, cx));
    with_window(cx, window, &shell, |s, _, cx| s.toggle_mark(file, cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.begin_delete(docs, timberstat_fileops::DeleteMode::RecycleBin, cx)
    });
    with_window(cx, window, &shell, |s, _, _| s.delete = Default::default());
    with_window(cx, window, &shell, |s, _, cx| s.begin_rename(file, cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.rename = Default::default();
        cx.notify()
    });
    with_window(cx, window, &shell, |s, _, cx| {
        s.begin_transfer(file, super::fileops_ui::TransferKindUi::Copy, cx)
    });
    with_window(cx, window, &shell, |s, _, cx| {
        s.transfer = Default::default();
        cx.notify()
    });
    with_window(cx, window, &shell, |s, _, cx| s.open_properties(file, cx));
    with_window(cx, window, &shell, |s, _, cx| s.compute_props_checksums(cx));
    with_window(cx, window, &shell, |s, _, _| s.tools = Default::default());
    with_window(cx, window, &shell, |s, _, cx| s.start_duplicates(cx));
    show_everything(&shell, cx);
    settle(cx, window);
}

/// Lets the walk's worker and its polling timers run until `done` says the shell is ready.
fn run_until(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    done: impl Fn(&Shell) -> bool,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        if cx.read(|cx| done(shell.read(cx))) {
            settle(cx, window);
            return;
        }
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        draw(cx, window);
    }
    panic!("the shell never reached the expected state");
}

fn walk_finished(shell: &Shell) -> bool {
    shell.tree.is_some() && !shell.is_busy()
}

#[gpui_kit::test]
fn walking_saving_comparing_and_reopening(cx: &mut TestAppContext) {
    use timberstat_export::ExportFormat;

    let shell = new_shell(cx);
    let window = open(cx, &shell);
    show_everything(&shell, cx);
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fixture(&root);

    // A walk, cancelled at once, then one that finishes.
    with_window(cx, window, &shell, |s, _, cx| {
        s.start_walk(root.clone(), cx)
    });
    with_window(cx, window, &shell, |s, _, cx| s.cancel_walk(cx));
    run_until(cx, window, &shell, |s| !s.is_busy());
    with_window(cx, window, &shell, |s, _, cx| {
        s.start_walk(root.clone(), cx)
    });
    run_until(cx, window, &shell, walk_finished);

    // Saved scan, snapshot, exports.
    with_window(cx, window, &shell, |s, _, cx| s.save_scan(cx));
    run_until(cx, window, &shell, |s| !s.is_busy());
    with_window(cx, window, &shell, |s, _, cx| s.save_snapshot(cx));
    run_until(cx, window, &shell, |s| s.compare.busy.is_none());
    for format in [ExportFormat::Json, ExportFormat::Csv] {
        with_window(cx, window, &shell, |s, _, cx| s.export_scan(format, cx));
        run_until(cx, window, &shell, |s| !s.is_busy());
    }

    // The folder changes; a second walk and snapshot give the comparison something to show.
    fs::write(root.join("docs/new.bin"), vec![7u8; 50_000]).unwrap();
    fs::remove_file(root.join("media/song.mp3")).unwrap();
    with_window(cx, window, &shell, |s, _, cx| {
        s.start_walk(root.clone(), cx)
    });
    run_until(cx, window, &shell, walk_finished);
    with_window(cx, window, &shell, |s, _, cx| s.save_snapshot(cx));
    run_until(cx, window, &shell, |s| s.compare.busy.is_none());
    with_window(cx, window, &shell, |s, _, cx| s.run_compare(cx));
    run_until(cx, window, &shell, |s| s.compare.busy.is_none());
    let older = cx.read(|cx| {
        shell
            .read(cx)
            .compare
            .snapshots
            .last()
            .map(|row| row.id.clone())
    });
    if let Some(id) = older {
        with_window(cx, window, &shell, |s, _, cx| s.pick_before(id, cx));
        run_until(cx, window, &shell, |s| s.compare.busy.is_none());
    }

    // Import the JSON export, then reopen the saved scan from history.
    let exported = crate::shell::scan_io::export_folder()
        .and_then(|dir| fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "json"));
    if let Some(path) = exported {
        with_window(cx, window, &shell, |s, _, cx| s.import_scan_file(path, cx));
        run_until(cx, window, &shell, |s| !s.is_busy());
    }
    let saved = history::list_scans(&history::store_dir().unwrap()).unwrap();
    assert!(
        !saved.is_empty(),
        "the scan was saved under the test folder"
    );
    let id = saved[0].id.clone();
    with_window(cx, window, &shell, |s, w, cx| s.open_scan_history(w, cx));
    close_dialogs(cx, window);
    with_window(cx, window, &shell, |s, _, cx| s.reopen_scan(id, cx));
    run_until(cx, window, &shell, walk_finished);

    // Navigation over the reopened tree, a folder rescan, and exclusions.
    let docs = node(&shell, cx, "docs");
    with_window(cx, window, &shell, |s, _, cx| s.focus_on(docs, cx));
    with_window(cx, window, &shell, |s, _, cx| s.go_back(cx));
    with_window(cx, window, &shell, |s, _, cx| s.go_forward(cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.open_place(root.clone(), cx)
    });
    run_until(cx, window, &shell, walk_finished);
    let docs = node(&shell, cx, "docs");
    with_window(cx, window, &shell, |s, _, cx| s.rescan_folder(docs, cx));
    run_until(cx, window, &shell, walk_finished);
    with_window(cx, window, &shell, |s, _, cx| {
        s.set_exclusions(vec![".bin".into()], vec![root.join("deep")], cx)
    });

    // Duplicates over the tree, a click into the result, then a cancelled second run.
    with_window(cx, window, &shell, |s, _, cx| s.start_duplicates(cx));
    run_until(cx, window, &shell, |s| !s.dup.is_running());
    let a = node(&shell, cx, "docs/a.txt");
    with_window(cx, window, &shell, |s, _, cx| s.duplicate_click(a, 2, cx));
    with_window(cx, window, &shell, |s, _, cx| {
        s.start_duplicates(cx);
        s.cancel_duplicates(cx);
    });
    run_until(cx, window, &shell, |s| !s.dup.is_running());
}

/// Lets background work and polling timers run for a while, drawing as it goes.
fn run_for(cx: &mut TestAppContext, window: AnyWindowHandle, steps: usize) {
    for _ in 0..steps {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        draw(cx, window);
    }
    settle(cx, window);
}

#[gpui_kit::test]
fn archive_checksum_properties_restore_and_uninstall_tools(cx: &mut TestAppContext) {
    use timberstat_archive::OverwritePolicy;
    use timberstat_hashing::Algorithm;

    let shell = new_shell(cx);
    let window = open(cx, &shell);
    show_everything(&shell, cx);
    let _tmp = load(cx, &shell);
    settle(cx, window);
    let root = cx.read(|cx| shell.read(cx).scan_root.clone().unwrap());
    let docs = node(&shell, cx, "docs");

    // Pack docs into a new zip, picked through the save dialog.
    let zip = root.join("docs.zip");
    with_window(cx, window, &shell, |s, _, cx| {
        s.add_to_new_archive(docs, cx)
    });
    let target = zip.clone();
    cx.simulate_new_path_selection(move |_| Some(target));
    run_until(cx, window, &shell, |_| zip.is_file());
    run_for(cx, window, 10);
    with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));

    // Rescan so the zip is in the tree, browse it, and extract it twice: once into a new
    // folder, once onto itself, answering the overwrite question.
    with_window(cx, window, &shell, |s, _, cx| {
        s.start_walk(root.clone(), cx)
    });
    run_until(cx, window, &shell, walk_finished);
    let zip_node = node(&shell, cx, "docs.zip");
    assert!(cx.read(|cx| shell.read(cx).node_is_archive(zip_node)));
    with_window(cx, window, &shell, |s, _, cx| {
        s.browse_archive_node(zip_node, cx)
    });
    run_for(cx, window, 10);
    for here in [false, true, true] {
        with_window(cx, window, &shell, |s, _, cx| {
            s.extract_node(zip_node, here, cx)
        });
        run_for(cx, window, 10);
        with_window(cx, window, &shell, |s, _, cx| {
            s.answer_overwrite(OverwritePolicy::Skip, cx)
        });
        run_for(cx, window, 10);
        with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));
    }

    // A checksum manifest for docs, saved and then verified.
    let manifest = root.join("docs.sha256");
    with_window(cx, window, &shell, |s, _, cx| {
        s.create_manifest(docs, Algorithm::Sha256, cx)
    });
    let target = manifest.clone();
    cx.simulate_new_path_selection(move |_| Some(target));
    run_until(cx, window, &shell, |_| manifest.is_file());
    run_for(cx, window, 10);
    with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));
    with_window(cx, window, &shell, |s, _, cx| s.verify_manifest_prompt(cx));
    let picked = manifest.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![picked]));
    run_for(cx, window, 20);
    with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));

    // Properties with every checksum, then stopped.
    let a = node(&shell, cx, "docs/a.txt");
    with_window(cx, window, &shell, |s, _, cx| s.open_properties(a, cx));
    with_window(cx, window, &shell, |s, _, cx| s.compute_props_checksums(cx));
    run_for(cx, window, 10);
    with_window(cx, window, &shell, |s, _, cx| s.stop_props_checksums(cx));
    with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));

    // Restore only lists the Recycle Bin; nothing is restored.
    with_window(cx, window, &shell, |s, _, cx| s.open_restore(cx));
    run_for(cx, window, 10);
    with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));

    // Uninstall lists the installed programs and selects one. Nothing is run or removed.
    with_window(cx, window, &shell, |s, _, cx| s.open_uninstall(cx));
    run_for(cx, window, 30);
    with_window(cx, window, &shell, |s, _, cx| {
        s.select_uninstall_app(0, cx);
        s.set_uninstall_mode(super::tools::UninstallMode::Force, cx);
    });
    run_for(cx, window, 5);
    with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));
}

/// Every operation on custom layouts works from the dialog, and the keyboard stays in it.
#[gpui_kit::test]
fn the_workspaces_dialog_saves_renames_restores_and_deletes_a_custom_layout(
    cx: &mut TestAppContext,
) {
    use super::workspace_manager::Naming;
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    settle(cx, window);
    let active =
        |cx: &TestAppContext| cx.read(|cx| shell.read(cx).workspaces.document().active.clone());
    let type_name = |cx: &mut TestAppContext, name: &'static str| {
        with_window(cx, window, &shell, |s, w, cx| {
            let input = s.workspaces.name_input().unwrap().clone();
            input.update(cx, |input, cx| input.set_value(name, w, cx));
        });
        press(cx, window, "enter");
    };
    let dialog_has_keyboard = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            let open = gpui_kit::component::WindowExt::has_active_dialog(window, cx);
            let body = shell.read(cx).workspaces.body().unwrap().clone();
            open && body.contains_focused(window, cx)
        })
        .unwrap()
    };

    with_window(cx, window, &shell, |s, w, cx| {
        s.open_manage_workspaces(w, cx);
        s.toggle_widget(WidgetKind::Pie, cx);
        s.start_naming(Naming::New, w, cx);
    });
    // A name that is taken keeps the field open.
    type_name(cx, "Disk overview");
    cx.read(|cx| {
        let workspaces = &shell.read(cx).workspaces;
        assert!(workspaces.error().is_some());
        assert!(workspaces.naming().is_some());
    });
    type_name(cx, "Mine");
    assert_eq!(active(cx), "Mine");
    assert!(cx.read(|cx| shell.read(cx).workspaces.naming().is_none()));
    assert!(dialog_has_keyboard(cx));

    with_window(cx, window, &shell, |s, w, cx| {
        s.start_naming(Naming::Rename("Mine".into()), w, cx);
    });
    type_name(cx, "Renamed");
    assert_eq!(active(cx), "Renamed");
    assert!(dialog_has_keyboard(cx));

    with_window(cx, window, &shell, |s, _, cx| {
        s.toggle_widget(WidgetKind::Tree, cx)
    });
    with_window(cx, window, &shell, |s, _, cx| s.restore_workspace(cx));
    cx.read(|cx| {
        let layout = &shell.read(cx).layout;
        assert!(layout.is_shown(WidgetKind::Tree));
        assert!(layout.is_shown(WidgetKind::Pie));
    });
    with_window(cx, window, &shell, |s, _, cx| {
        s.delete_workspace("Renamed", cx)
    });
    assert_eq!(active(cx), "Disk overview");
    close_dialogs(cx, window);
}

/// The Largest files list is reached and used from the keyboard, and follows the search.
#[gpui_kit::test]
fn the_largest_files_list_moves_sorts_and_opens_a_folder(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    with_window(cx, window, &shell, |s, _, cx| {
        s.switch_workspace("Largest files", cx)
    });
    settle(cx, window);
    let sizes: Vec<u64> = cx.read(|cx| {
        shell
            .read(cx)
            .largest_files()
            .iter()
            .map(|file| file.bytes)
            .collect()
    });
    assert!(sizes.len() > 1);
    assert!(sizes.is_sorted_by(|a, b| a >= b));

    let selected = |cx: &TestAppContext| cx.read(|cx| shell.read(cx).selected);
    let at = |cx: &TestAppContext, index: usize| {
        cx.read(|cx| Some(shell.read(cx).largest_files()[index].node))
    };
    shell.update(cx, |s, cx| assert!(s.largest_key("down", cx)));
    assert_eq!(selected(cx), at(cx, 0));
    shell.update(cx, |s, cx| assert!(s.largest_key("end", cx)));
    assert_eq!(selected(cx), at(cx, sizes.len() - 1));
    shell.update(cx, |s, cx| assert!(!s.largest_key("a", cx)));

    let parent = cx.read(|cx| {
        let shell = shell.read(cx);
        let files = shell.tree.as_deref().unwrap();
        files.node(shell.selected.unwrap()).unwrap().parent()
    });
    shell.update(cx, |s, cx| assert!(s.largest_key("enter", cx)));
    assert_eq!(cx.read(|cx| Some(shell.read(cx).focus)), parent);

    // Old files starts with the oldest; the other workspaces go back to the largest.
    with_window(cx, window, &shell, |s, _, cx| {
        s.switch_workspace("Old files", cx)
    });
    assert!(cx.read(|cx| shell.read(cx).largest.oldest_first));
    settle(cx, window);
    with_window(cx, window, &shell, |s, _, cx| {
        s.switch_workspace("Largest files", cx)
    });
    assert!(!cx.read(|cx| shell.read(cx).largest.oldest_first));
}

/// Every built-in workspace draws, empty and over a scan.
#[gpui_kit::test]
fn every_built_in_workspace_draws(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let all = timberstat_core::workspace::saved::WORKSPACE_PRESETS;
    for preset in all {
        with_window(cx, window, &shell, |s, _, cx| {
            s.switch_workspace(preset.name(), cx)
        });
        settle(cx, window);
    }
    let _tmp = load(cx, &shell);
    for preset in all {
        with_window(cx, window, &shell, |s, _, cx| {
            s.switch_workspace(preset.name(), cx)
        });
        settle(cx, window);
        assert!(cx.read(|cx| shell.read(cx).workspaces.error().is_none()));
    }
}

/// Developer storage opens what it lists: a folder itself, a file inside its folder.
#[gpui_kit::test]
fn a_listed_item_opens_in_the_charts(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    let (file, folder) = cx.read(|cx| {
        let files = shell.read(cx).tree.clone().unwrap();
        files
            .attached_ids()
            .find_map(|id| {
                let entry = files.node(id)?;
                let parent = entry.parent()?;
                (entry.kind() == timberstat_filesystem::EntryKind::File && parent != NodeId::ROOT)
                    .then_some((id, parent))
            })
            .unwrap()
    });
    shell.update(cx, |s, cx| s.show_in_charts(file, cx));
    cx.read(|cx| {
        assert_eq!(shell.read(cx).focus, folder);
        assert_eq!(shell.read(cx).selected, Some(file));
    });
    shell.update(cx, |s, cx| s.show_in_charts(folder, cx));
    cx.read(|cx| {
        assert_eq!(shell.read(cx).focus, folder);
        assert_eq!(shell.read(cx).selected, None);
    });
    settle(cx, window);
}

/// A file type highlights its files, a second click shows everything again, and neither fills
/// the recent searches.
#[gpui_kit::test]
fn a_file_type_highlights_its_files_and_lets_go(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    let recent = cx.read(|cx| shell.read(cx).searches.history.clone());
    let file = node(&shell, cx, "docs/a.txt");
    with_window(cx, window, &shell, |s, w, cx| {
        s.toggle_highlight("ext:txt", w, cx)
    });
    cx.read(|cx| {
        let shell = shell.read(cx);
        assert_eq!(shell.query.text(), "ext:txt");
        assert!(shell.query.shows(file));
    });
    with_window(cx, window, &shell, |s, w, cx| {
        s.toggle_highlight("ext:txt", w, cx)
    });
    cx.read(|cx| {
        assert!(!shell.read(cx).query.is_active());
        assert_eq!(shell.read(cx).searches.history, recent);
    });
}

#[gpui_kit::test]
fn the_color_key_is_attached_to_the_map_and_fits_the_widget(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    let kind = WidgetKind::Treemap;
    shell.update(cx, |shell, cx| {
        for other in WidgetKind::ALL {
            shell.layout.hide(other);
        }
        shell.layout.show(kind);
        cx.notify();
    });

    // The header is made of buttons and text, so it grows with the UI scale.
    for (scale, position) in [1.0, 1.5].into_iter().flat_map(|scale| {
        [
            (scale, LegendPosition::Footer),
            (scale, LegendPosition::Header),
        ]
    }) {
        shell.update(cx, |shell, cx| {
            shell.ui_scale = scale;
            shell.treemap_legend = position;
            cx.notify();
        });
        // Twice: the first draw measures the key, the second sizes the map around it.
        settle(cx, window);
        settle(cx, window);

        let mut view = gpui_kit::VisualTestContext::from_window(window, cx);
        let board = view.debug_bounds("treemap-board").expect("map");
        let key = view.debug_bounds("treemap-key").expect("color key");
        let (upper, lower) = match position {
            LegendPosition::Header => (key, board),
            _ => (board, key),
        };
        assert_eq!(upper.bottom(), lower.top(), "{position:?}: no gap");
        assert_eq!(board.size.width, key.size.width, "{position:?}: same width");
        // The box the widget clips its content to, as painted.
        let content = view.debug_bounds("widget-content").expect("widget content");
        let last = upper.bottom().max(lower.bottom());
        assert!(
            last <= content.bottom() && content.bottom() - last < px(1.0),
            "{position:?}: ends at {last:?}, not at the widget's {:?} at scale {scale}",
            content.bottom()
        );
    }
}

#[gpui_kit::test]
fn export_csv_asks_where_to_save_and_reports_in_the_status_bar(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let tmp = load(cx, &shell);
    settle(cx, window);
    let note = |cx: &mut TestAppContext| cx.read(|cx| shell.read(cx).export_note.clone());

    // Cancelling the dialog writes nothing and says nothing.
    shell.update(cx, |shell, cx| shell.export_view(WidgetKind::Treemap, cx));
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert_eq!(note(cx), None);

    let chosen = tmp.path().join("picked.csv");
    shell.update(cx, |shell, cx| shell.export_view(WidgetKind::Treemap, cx));
    let answer = chosen.clone();
    cx.simulate_new_path_selection(move |_| Some(answer));
    cx.run_until_parked();

    let written = fs::read_to_string(&chosen).expect("the chosen file");
    assert!(written.starts_with("depth,kind,bytes,share_percent,path\n"));
    let told = note(cx).expect("a status bar note");
    assert!(told.contains("picked.csv"), "{told}");
    assert_eq!(cx.read(|cx| shell.read(cx).view_note.clone()), None);
}
