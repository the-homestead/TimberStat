//! Empty states in the shadcn style, built on gpui-component's `Empty`: an icon in a muted
//! square, a title, one line of description, and real actions where there is one to take.

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{
    button::Button,
    empty::{
        Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant,
        EmptyTitle,
    },
    *,
};
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;

use super::{Phase, Shell};

/// The header every empty state shares: icon, title, description.
pub(super) fn empty(icon: Glyph, title: &str, description: &str) -> Empty {
    Empty::new().header(
        EmptyHeader::new()
            .media(
                EmptyMedia::new()
                    .with_variant(EmptyMediaVariant::Icon)
                    .child(Icon::new(icon)),
            )
            .title(EmptyTitle::new().child(title.to_string()))
            .description(EmptyDescription::new().child(description.to_string())),
    )
}

/// Centers an empty state in the widget body.
pub(super) fn centerd(empty: Empty) -> Div {
    div().size_full().flex().child(empty)
}

impl Shell {
    /// True while a walk or a Fast read is running.
    pub(super) fn is_scanning(&self) -> bool {
        matches!(self.phase, Phase::Walking { .. } | Phase::Elevated { .. })
    }
}

/// Summary before the first scan: one button per drive, each starting a scan.
pub(super) fn no_scan(shell: &Shell, handle: Entity<Shell>) -> Div {
    let description = if shell.fast_mode {
        "Fast NTFS read is on: Windows asks for administrator permission, then the file table is read."
    } else {
        "Pick a drive. Walk mode reads every folder and needs no administrator rights."
    };
    let mut drives = div().h_flex().flex_wrap().justify_center().gap_2();
    for (index, drive) in shell.volumes.iter().enumerate() {
        let target = drive.clone();
        let handle = handle.clone();
        drives = drives.child(
            Button::new(format!("empty-volume-{index}"))
                .outline()
                .label(format!("Scan {}", drive.display()))
                .on_click(move |_, _, cx| {
                    handle.update(cx, |shell, cx| shell.choose_volume(target.clone(), cx));
                }),
        );
    }
    let content = if shell.volumes.is_empty() {
        EmptyContent::new().child("No drives were found.")
    } else {
        EmptyContent::new().child(drives)
    };
    centerd(empty(Glyph::HardDrive, "No scan yet", description).content(content))
}

/// A widget that needs the folder tree, before there is one.
pub(super) fn no_tree(kind: WidgetKind, scanning: bool) -> Div {
    let (icon, title) = match kind {
        WidgetKind::Tree => (Glyph::FolderTree, "No folder tree yet"),
        WidgetKind::Summary => (Glyph::HardDrive, "No scan yet"),
        WidgetKind::Extensions => (Glyph::Layers, "No file types yet"),
        WidgetKind::Treemap => (Glyph::LayoutGrid, "No treemap yet"),
        WidgetKind::Sunburst => (Glyph::Disc, "No sunburst yet"),
        WidgetKind::Pie => (Glyph::ChartPie, "No pie chart yet"),
        WidgetKind::Duplicates => (Glyph::Copy, "No duplicate search yet"),
        WidgetKind::Compare => (Glyph::Layers, "No scan comparison yet"),
        WidgetKind::Archive => (Glyph::Layers, "No archive open"),
        WidgetKind::DevStorage => (Glyph::Package, "No developer storage yet"),
        WidgetKind::SliceDice => (Glyph::LayoutGrid, "No slice and dice yet"),
        WidgetKind::BinaryTreemap => (Glyph::LayoutGrid, "No binary treemap yet"),
        WidgetKind::Icicle => (Glyph::LayoutDashboard, "No icicle yet"),
        WidgetKind::CirclePacking => (Glyph::Disc, "No circle packing yet"),
        WidgetKind::Heatmap => (Glyph::LayoutGrid, "No heatmap yet"),
        WidgetKind::Timeline => (Glyph::Layers, "No timeline yet"),
        WidgetKind::LargestFiles => (Glyph::File, "No files yet"),
        WidgetKind::Composition => (Glyph::ChartPie, "No composition yet"),
    };
    let description = if scanning {
        "Scanning. This fills in when the scan finishes."
    } else {
        "Scan a drive to fill this in. Pick one in the toolbar or in Summary."
    };
    centerd(empty(icon, title, description))
}

/// The folder tree before the first scan. It is the tallest panel of the start screen, so it also
/// offers the one tool that needs no scan.
pub(super) fn no_folders(shell: &Shell, handle: Entity<Shell>) -> Div {
    if shell.is_scanning() || !crate::platform::UNINSTALL_AVAILABLE {
        return no_tree(WidgetKind::Tree, shell.is_scanning());
    }
    let uninstall = Button::new("empty-uninstall")
        .outline()
        .icon(Glyph::PackageX)
        .label("Uninstall programs")
        .disabled(shell.is_busy())
        .on_click(move |_, _, cx| handle.update(cx, |shell, cx| shell.open_uninstall(cx)));
    centerd(
        empty(
            Glyph::FolderTree,
            "No folder tree yet",
            "Scan a drive to fill this in. To free up space without a scan, uninstall programs you no longer use.",
        )
        .content(EmptyContent::new().child(uninstall)),
    )
}

/// The workspace with every widget closed.
pub(super) fn no_widgets(handle: Entity<Shell>) -> Div {
    let reset = Button::new("empty-reset-layout")
        .outline()
        .label("Reset layout")
        .on_click(move |_, _, cx| {
            handle.update(cx, |shell, cx| shell.reset_layout(cx));
        });
    centerd(
        empty(
            Glyph::LayoutDashboard,
            "No widgets shown",
            "Add one from the View > Widgets menu, or reset to the default layout.",
        )
        .content(EmptyContent::new().child(reset)),
    )
}
