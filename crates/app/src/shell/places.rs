//! The Places dialog: bookmarked folders, then recently scanned ones. Choosing a row scans that
//! folder. Up and Down move between rows; each row's buttons follow it in the Tab order.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{
    WindowExt,
    button::{Button, ButtonVariants},
    live_region::LiveRegion,
    tag::Tag,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Shell, menubar::OpenPlaces, widgets::*};

/// Which list a row belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Bookmarks,
    Recent,
}

impl Shell {
    /// Opens the dialog with the keyboard on its first row.
    pub(super) fn open_places(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PlacesDialog> {
        self.menu = None;
        let shell = cx.entity();
        let paths: Vec<PathBuf> = self
            .nav
            .bookmarks
            .iter()
            .chain(&self.nav.recent)
            .cloned()
            .collect();
        let view = cx.new(|cx| PlacesDialog::new(shell, paths, cx));
        let content = view.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title("Places").w(px(560.)).child(content.clone())
        });
        view.update(cx, |view, cx| view.focus_row(0, window, cx));
        view
    }
}

pub(super) struct PlacesDialog {
    shell: Entity<Shell>,
    /// One handle per row, bookmarks first, then recent folders.
    rows: Vec<FocusHandle>,
    /// Holds the keyboard while there are no rows, so Escape still reaches the dialog.
    body: FocusHandle,
    /// Folders that were not there when the dialog looked.
    missing: HashSet<PathBuf>,
    note: Option<String>,
    _check: Task<()>,
    _watch: Subscription,
}

impl PlacesDialog {
    fn new(shell: Entity<Shell>, paths: Vec<PathBuf>, cx: &mut Context<Self>) -> Self {
        let rows = paths.iter().map(|_| cx.focus_handle()).collect();
        // A folder on a sleeping or disconnected drive can take seconds to answer.
        let job = cx.background_executor().spawn(async move {
            paths
                .into_iter()
                .filter(|path| !path.is_dir())
                .collect::<HashSet<_>>()
        });
        Self {
            rows,
            body: cx.focus_handle(),
            missing: HashSet::new(),
            note: None,
            _check: cx.spawn(async move |this, cx| {
                let missing = job.await;
                let _ = this.update(cx, |view, cx| {
                    view.missing = missing;
                    cx.notify();
                });
            }),
            _watch: cx.observe(&shell, |_, _, cx| cx.notify()),
            shell,
        }
    }

    /// Focuses the row at `index`, the last one when there are fewer, or the dialog when empty.
    fn focus_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.rows
            .get(index)
            .or(self.rows.last())
            .unwrap_or(&self.body)
            .focus(window, cx);
    }

    fn row_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let last = self.rows.len().saturating_sub(1);
        let current = self.rows.iter().position(|row| row.is_focused(window));
        let next = match (key, current) {
            ("down", Some(at)) => (at + 1).min(last),
            ("up", Some(at)) => at.saturating_sub(1),
            ("down" | "home", _) => 0,
            ("up" | "end", _) => last,
            _ => return false,
        };
        self.focus_row(next, window, cx);
        true
    }

    /// Scans a folder and closes the dialog. A folder that is gone stays listed, marked so.
    fn choose(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !path.is_dir() {
            self.note = Some(format!("{} was not found.", path.display()));
            self.missing.insert(path);
            cx.notify();
            return;
        }
        window.close_dialog(cx);
        self.shell
            .update(cx, |shell, cx| shell.open_place(path, cx));
    }

    fn toggle_bookmark(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.rows.iter().position(|row| row.is_focused(window));
        let added = self
            .shell
            .update(cx, |shell, cx| shell.toggle_bookmark(path, cx));
        let name = place_name(path);
        self.note = Some(if added {
            format!("{name} bookmarked.")
        } else {
            format!("{name} removed from bookmarks.")
        });
        self.fit_rows(cx);
        // The list moved by one row; keep the keyboard on the row it was on.
        if let Some(at) = was {
            let at = if added { at + 1 } else { at.saturating_sub(1) };
            self.focus_row(at, window, cx);
        }
    }

    fn remove(&mut self, group: Group, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (removed, row) = self.shell.update(cx, |shell, cx| match group {
            Group::Bookmarks => (shell.remove_bookmark(index, cx), index),
            Group::Recent => (
                shell.remove_recent(index, cx),
                shell.nav.bookmarks.len() + index,
            ),
        });
        if let Some(path) = removed {
            let list = match group {
                Group::Bookmarks => "bookmarks",
                Group::Recent => "recent folders",
            };
            self.note = Some(format!("{} removed from {list}.", place_name(&path)));
        }
        self.fit_rows(cx);
        // The pressed button is gone, so move to the row that took its place.
        self.focus_row(row, window, cx);
    }

    /// Keeps one focus handle per row after the lists changed.
    fn fit_rows(&mut self, cx: &mut Context<Self>) {
        let nav = &self.shell.read(cx).nav;
        let wanted = nav.bookmarks.len() + nav.recent.len();
        self.rows.resize_with(wanted, || cx.focus_handle());
        cx.notify();
    }

    fn group(
        &self,
        group: Group,
        paths: &[PathBuf],
        bookmarks: &[PathBuf],
        busy: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (id, title, empty, offset) = match group {
            Group::Bookmarks => (
                "places-bookmarks",
                "Bookmarks",
                "No bookmarks yet. Use the bookmark button on a recent folder, or right-click a folder in the tree.",
                0,
            ),
            Group::Recent => (
                "places-recent",
                "Recent",
                "Folders you scan are listed here.",
                bookmarks.len(),
            ),
        };
        let mut list = div()
            .id(id)
            .role(Role::Group)
            .aria_label(title)
            .v_flex()
            .gap_1()
            .child(section_heading(title, p));
        if paths.is_empty() {
            return list.child(
                div()
                    .py_1()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(empty),
            );
        }
        for (index, path) in paths.iter().enumerate() {
            let focus = self.rows.get(offset + index);
            let marked = group == Group::Bookmarks || bookmarks.contains(path);
            list = list.child(self.row(group, index, path, focus, marked, busy, p, cx));
        }
        list
    }

    #[allow(clippy::too_many_arguments, reason = "one row, drawn in one place")]
    fn row(
        &self,
        group: Group,
        index: usize,
        path: &Path,
        focus: Option<&FocusHandle>,
        marked: bool,
        busy: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (open_id, mark_id, remove_id) = match group {
            Group::Bookmarks => ("place-bookmark", "", "place-bookmark-remove"),
            Group::Recent => ("place-recent", "place-recent-mark", "place-recent-remove"),
        };
        let name = place_name(path);
        let full = path.display().to_string();
        let missing = self.missing.contains(path);
        let is_drive = path.parent().is_none();
        let target = path.to_path_buf();
        let mut open = Button::new((open_id, index))
            .ghost()
            .h_auto()
            .flex_1()
            .min_w_0()
            .px_2()
            .py_1()
            .disabled(busy)
            .accessibility_label(spoken(&name, &full, missing))
            .child(
                div()
                    .h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(if is_drive {
                            Glyph::HardDrive
                        } else {
                            Glyph::Folder
                        })
                        .text_color(p.muted_foreground),
                    )
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(name.clone()))
                            .when(!is_drive, |text| {
                                text.child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .truncate()
                                        .child(full.clone()),
                                )
                            }),
                    )
                    .when(missing, |row| {
                        row.child(Tag::secondary().small().child("Not found"))
                    }),
            )
            .on_click(cx.listener(move |view, _, window, cx| {
                view.choose(target.clone(), window, cx);
            }));
        if let Some(focus) = focus {
            open = open.track_focus(focus);
        }
        let mut row = div().h_flex().items_center().gap_1().child(open);
        if group == Group::Recent {
            let target = path.to_path_buf();
            row = row.child(
                Button::new((mark_id, index))
                    .ghost()
                    .small()
                    .icon(if marked {
                        Glyph::BookmarkCheck
                    } else {
                        Glyph::Bookmark
                    })
                    .toggled(marked)
                    .accessibility_label(format!("Bookmark {name}"))
                    .tooltip(if marked {
                        "Remove from bookmarks"
                    } else {
                        "Add to bookmarks"
                    })
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.toggle_bookmark(&target, window, cx);
                    })),
            );
        }
        row.child(
            Button::new((remove_id, index))
                .ghost()
                .small()
                .icon(Glyph::Close)
                .accessibility_label(format!("Remove {name}"))
                .tooltip("Remove from this list")
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.remove(group, index, window, cx);
                })),
        )
    }
}

impl Render for PlacesDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::from_app(cx);
        let shell = self.shell.read(cx);
        let busy = shell.is_busy();
        let bookmarks = shell.nav.bookmarks.clone();
        let recent = shell.nav.recent.clone();
        let mut body = div()
            .v_flex()
            .gap_4()
            .key_context(super::keymap::DIALOG_CONTEXT)
            .track_focus(&self.body)
            // The key that opens Places also closes it.
            .on_action(|_: &OpenPlaces, window, cx| window.close_dialog(cx))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if view.row_key(&event.keystroke.key, window, cx) {
                    cx.stop_propagation();
                }
            }));
        if busy {
            body =
                body.child(div().text_sm().text_color(p.warning).child(
                    "A scan or file operation is running. You can scan a place when it ends.",
                ));
        }
        body.child(self.group(Group::Bookmarks, &bookmarks, &bookmarks, busy, p, cx))
            .child(self.group(Group::Recent, &recent, &bookmarks, busy, p, cx))
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .gap_3()
                    .pt_2()
                    .border_t_1()
                    .border_color(p.border)
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child("↑↓ move  ·  Enter scan  ·  Esc close")
                    .child(LiveRegion::new(
                        "places-note",
                        self.note.clone().unwrap_or_default(),
                    )),
            )
    }
}

/// The folder's own name, or the whole path for a drive root.
fn place_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// What a screen reader says for a row.
fn spoken(name: &str, full: &str, missing: bool) -> String {
    let mut text = format!("Scan {name}");
    if name != full {
        text.push_str(&format!(", {full}"));
    }
    if missing {
        text.push_str(", not found");
    }
    text
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
