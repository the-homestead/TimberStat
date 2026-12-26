//! The Changelog dialog (Help → Changelog…): the release notes of this build and the ones
//! before it, one card per release with its changes under Added, Fixed and so on. Up, Down, Page Up, Page Down, Home and End scroll; Escape closes.
//!
//! The text is `CHANGELOG.md`, built into the program. cargo-release writes that file before the
//! release commit (see `crates/app/Cargo.toml`), so a release carries its own notes and they can
//! be read offline. Builds between releases show the notes up to the last release.

use gpui_kit::component::{WindowExt, tag::Tag, *};
use gpui_kit::*;

use super::{Shell, widgets::*};

const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// How far Up and Down move.
const LINE: Pixels = px(48.);

/// One release: a `## [version] - date` heading and what is under it.
#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    date: Option<String>,
    groups: Vec<Group>,
}

/// A `### name` heading, such as Added or Fixed, and its changes.
#[derive(Debug, PartialEq)]
struct Group {
    name: String,
    changes: Vec<Change>,
}

#[derive(Debug, PartialEq)]
struct Change {
    scope: Option<String>,
    breaking: bool,
    text: String,
}

/// Reads the layout `cliff.toml` writes. Anything else, such as the file's own title, is skipped.
fn releases(changelog: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    for line in changelog.lines() {
        if let Some(heading) = line.strip_prefix("## [") {
            let (version, rest) = heading.split_once(']').unwrap_or((heading, ""));
            releases.push(Release {
                version: version.to_owned(),
                date: rest.strip_prefix(" - ").map(str::to_owned),
                groups: Vec::new(),
            });
        } else if let Some(name) = line.strip_prefix("### ") {
            if let Some(release) = releases.last_mut() {
                release.groups.push(Group {
                    name: name.to_owned(),
                    changes: Vec::new(),
                });
            }
        } else if let Some(entry) = line.strip_prefix("- ")
            && let Some(group) = releases.last_mut().and_then(|r| r.groups.last_mut())
        {
            group.changes.push(change(entry));
        }
    }
    releases
}

/// One `- **scope:** [**breaking**] Text (1234abc)` line. The commit id is left out.
fn change(entry: &str) -> Change {
    let (scope, rest) = entry
        .strip_prefix("**")
        .and_then(|rest| rest.split_once(":** "))
        .map_or((None, entry), |(scope, rest)| {
            (Some(scope.to_owned()), rest)
        });
    let (breaking, rest) = rest
        .strip_prefix("[**breaking**] ")
        .map_or((false, rest), |rest| (true, rest));
    let text = rest
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .filter(|(_, id)| id.len() == 7 && id.chars().all(|c| c.is_ascii_hexdigit()))
        .map_or(rest, |(text, _)| text);
    Change {
        scope,
        breaking,
        text: text.to_owned(),
    }
}

/// A change as one wrapping line, with "Breaking" and the scope in bold.
fn change_line(change: &Change) -> StyledText {
    let mut line = String::new();
    if change.breaking {
        line.push_str("Breaking: ");
    }
    if let Some(scope) = &change.scope {
        line.push_str(scope);
        line.push_str(": ");
    }
    let bold = 0..line.len();
    line.push_str(&change.text);
    // An empty range is left out: a change without a scope has nothing to make bold.
    let bold = (!bold.is_empty()).then(|| (bold, FontWeight::SEMIBOLD.into()));
    StyledText::new(line).with_highlights(bold)
}

fn release_card(index: usize, release: &Release, p: Palette) -> Div {
    let title = if release.date.is_some() {
        format!("Version {}", release.version)
    } else {
        release.version.clone()
    };
    let header = div()
        .id(("changelog-release", index))
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title.clone())
        .h_flex()
        .justify_between()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .bg(p.border.opacity(0.4))
        .border_b_1()
        .border_color(p.border)
        .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
        .children(
            release
                .date
                .clone()
                .map(|date| div().text_sm().text_color(p.muted_foreground).child(date)),
        );
    let mut body = div().v_flex().gap_3().p_3();
    for group in &release.groups {
        let tag = match group.name.as_str() {
            "Added" => Tag::success(),
            "Fixed" => Tag::info(),
            _ => Tag::secondary(),
        };
        let mut list = div()
            .v_flex()
            .gap_1()
            .child(div().h_flex().child(tag.child(group.name.clone())));
        for change in &group.changes {
            list = list.child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_2()
                    .child(div().text_color(p.muted_foreground).child("•"))
                    .child(div().flex_1().min_w_0().child(change_line(change))),
            );
        }
        body = body.child(list);
    }
    div()
        .v_flex()
        .border_1()
        .border_color(p.border)
        .rounded(p.radius)
        .overflow_hidden()
        .child(header)
        .child(body)
}

impl Shell {
    /// Opens the dialog with the keyboard on the notes.
    pub(super) fn open_changelog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ChangelogDialog> {
        self.menu = None;
        let view = cx.new(|cx| ChangelogDialog {
            releases: releases(CHANGELOG),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
        });
        let content = view.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title("Changelog").w(px(640.)).child(content.clone())
        });
        view.read(cx).focus.clone().focus(window, cx);
        view
    }
}

pub(super) struct ChangelogDialog {
    releases: Vec<Release>,
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl ChangelogDialog {
    /// Scrolls for a navigation key. Returns whether `key` was one.
    fn scroll_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let page = self.scroll.bounds().size.height * 0.9;
        let end = self.scroll.max_offset().y;
        let offset = self.scroll.offset();
        // The offset is negative: it is how far the content moved up.
        let y = match key {
            "up" => offset.y + LINE,
            "down" => offset.y - LINE,
            "pageup" => offset.y + page,
            "pagedown" => offset.y - page,
            "home" => px(0.),
            "end" => -end,
            _ => return false,
        };
        self.scroll
            .set_offset(point(offset.x, y.min(px(0.)).max(-end)));
        cx.notify();
        true
    }
}

impl Render for ChangelogDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::from_app(cx);
        let cards = self
            .releases
            .iter()
            .enumerate()
            .map(|(index, release)| release_card(index, release, p));
        // Short enough that the dialog itself never has to scroll in a small window.
        let height = (window.viewport_size().height * 0.55).min(px(480.));
        div()
            .v_flex()
            .gap_2()
            .child(
                div()
                    .id("changelog-notes")
                    .role(Role::Group)
                    .aria_label("Release notes")
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                        if view.scroll_key(&event.keystroke.key, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .h(height)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pr_2()
                    .text_sm()
                    // The column is inside the scrolling box so the cards keep their height.
                    .child(div().v_flex().gap_4().children(cards)),
            )
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(p.border)
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child("↑↓ PgUp PgDn scroll  ·  Esc close"),
            )
    }
}

#[cfg(test)]
#[path = "changelog_tests.rs"]
mod tests;
